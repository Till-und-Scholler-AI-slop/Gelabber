//! "Vorschaubild zeigen" (GEL-222): while the own Live runs and the switch is
//! on, the server gets a still picture of it at the start, after each change
//! of its source and every minute. One task sends everything, one request
//! after another, so a picture on its way never lands behind its removal.

use std::future::Future;
use std::sync::{Arc, Weak};
use std::time::Duration;

use gelabber_client::ApiError;
use image::RgbImage;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::{self, FilterType};
use parking_lot::Mutex;
use tokio::sync::{oneshot, watch};
use tokio::time::{Instant, sleep_until};
use uuid::Uuid;

use crate::{Frame, Inner, VideoRequest};

const EVERY: Duration = Duration::from_secs(60);
/// The server refuses a picture until it has heard of the Live.
const REFUSED_RETRY: Duration = Duration::from_secs(1);
const REFUSED_RETRIES: u32 = 5;
const REMOVE_RETRY: Duration = Duration::from_secs(5);
/// When a rate limit names no time: the server takes one this often.
const LIMITED_RETRY: f64 = 10.0;
/// A minimised window may deliver no frame at all.
const FRAME_WAIT: Duration = Duration::from_secs(10);

/// The server's limits (`servers/live_preview.rs`).
const MAX_EDGE: u32 = 640;
const MAX_BYTES: usize = 100 * 1024;

/// The own Live as the sender follows it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Own {
    /// The channel the server knows it in.
    live: Option<Uuid>,
    /// Another one for every time it was announced: a server that lost the
    /// Live lost the picture too.
    turn: u64,
    /// Another one for every source it shows.
    source: u64,
    /// The switch.
    on: bool,
    /// A v0.25 server takes no pictures (remove in v0.27).
    offered: bool,
}

pub(crate) struct LivePreview {
    own: watch::Sender<Own>,
    still: Mutex<Option<Still>>,
}

impl Default for LivePreview {
    fn default() -> Self {
        Self {
            own: watch::Sender::new(Own::default()),
            still: Mutex::default(),
        }
    }
}

/// A frame of one source of the own Live that the sender waits for.
struct Still {
    source: u64,
    to: oneshot::Sender<Frame>,
}

impl LivePreview {
    pub fn announced(&self, inner: &Arc<Inner>, channel: Uuid) {
        if self.own.receiver_count() == 0 {
            let server = Server(Arc::downgrade(inner));
            inner.runtime().spawn(run(self.own.subscribe(), server));
        }
        self.announce(channel);
    }

    /// Heard again while it runs, it is no other Live.
    fn announce(&self, channel: Uuid) {
        self.change(|own| {
            if own.live.replace(channel).is_none() {
                own.turn += 1;
            }
        });
    }

    /// The Live ended, or the server lost it: the picture went with it.
    pub fn ended(&self) {
        self.change(|own| own.live = None);
    }

    /// The Live shows another source from now on; the frames of that one
    /// carry the number returned here.
    pub fn new_source(&self) -> u64 {
        self.change(|own| own.source += 1);
        self.own.borrow().source
    }

    pub fn follow(&self, on: bool, offered: bool) {
        self.change(|own| {
            own.on = on;
            own.offered = offered;
        });
    }

    fn change(&self, change: impl FnOnce(&mut Own)) {
        self.own.send_if_modified(|own| {
            let before = *own;
            change(own);
            *own != before
        });
    }

    /// `request`, at least as large as the preview picture while a frame is
    /// waited for.
    pub fn with_still(&self, request: VideoRequest) -> VideoRequest {
        if self.still.lock().is_none() {
            return request;
        }
        let edge = |asked: u32| if asked == 0 { 0 } else { asked.max(MAX_EDGE) };
        VideoRequest {
            width: edge(request.width),
            height: edge(request.height),
            ..request
        }
    }

    /// Whether a frame of `source`, scaled from `full` to `size`, is the one
    /// waited for.
    pub fn wants(&self, source: u64, size: (u32, u32), full: (u32, u32)) -> bool {
        // The core's scaler rounds down to even sizes.
        let (width, height) = fit(full);
        let large = size.0 + 2 > width && size.1 + 2 > height;
        large
            && self
                .still
                .lock()
                .as_ref()
                .is_some_and(|s| s.source == source)
    }

    pub fn give(&self, source: u64, frame: Frame) {
        let still = self.still.lock().take_if(|s| s.source == source);
        if let Some(still) = still {
            let _ = still.to.send(frame);
        }
    }
}

/// What the sender needs of the client and the capture.
trait Transfer: Send + 'static {
    /// What `source` shows now, as the server takes it.
    fn picture(&self, source: u64) -> impl Future<Output = Option<Vec<u8>>> + Send;
    fn put(
        &self,
        channel: Uuid,
        jpeg: Vec<u8>,
    ) -> impl Future<Output = Result<(), ApiError>> + Send;
    fn delete(&self, channel: Uuid) -> impl Future<Output = Result<(), ApiError>> + Send;
}

async fn run(mut own: watch::Receiver<Own>, server: impl Transfer) {
    let mut sender = Sender::default();
    loop {
        let next = sender.step(&mut own, &server).await;
        let due = async {
            match next {
                Some(at) => sleep_until(at).await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            changed = own.changed() => if changed.is_err() { return },
            () = due => {}
        }
    }
}

#[derive(Default)]
struct Sender {
    /// The source whose picture the server may show.
    shown: Option<u64>,
    /// The announcement and source `next` and `refusals` are for.
    of: Option<(u64, u64)>,
    next: Option<Instant>,
    refusals: u32,
}

impl Sender {
    /// Sends what is due. Returns when there is more to do, unless the Live
    /// changes before.
    async fn step(
        &mut self,
        own: &mut watch::Receiver<Own>,
        server: &impl Transfer,
    ) -> Option<Instant> {
        let now = *own.borrow_and_update();
        let Some(channel) = now.live.filter(|_| now.offered) else {
            *self = Self::default();
            return None;
        };
        if !now.on {
            self.of = None;
            let gone = self.shown.is_none() || self.remove(server, channel).await;
            return (!gone).then(|| Instant::now() + REMOVE_RETRY);
        }
        let of = Some((now.turn, now.source));
        if self.of != of {
            self.of = of;
            self.next = None;
            self.refusals = 0;
        }
        if self.next.is_some_and(|next| Instant::now() < next) {
            return self.next;
        }
        self.next = Some(Instant::now() + EVERY);
        let jpeg = tokio::select! {
            biased;
            changed = own.changed() => {
                if changed.is_ok() {
                    own.mark_changed();
                }
                self.of = None;
                return None;
            }
            jpeg = server.picture(now.source) => jpeg,
        };
        let sent = match jpeg {
            Some(jpeg) => server.put(channel, jpeg).await.map_err(Some),
            None => Err(None),
        };
        match sent {
            Ok(()) => self.shown = Some(now.source),
            Err(error) => self.failed(server, channel, now.source, error).await,
        }
        self.next
    }

    /// The next picture of `source` goes out as soon as it may; until then
    /// no other source's picture stays. Without `error` there was no frame.
    async fn failed(
        &mut self,
        server: &impl Transfer,
        channel: Uuid,
        source: u64,
        error: Option<ApiError>,
    ) {
        let soon = |wait| Some(Instant::now() + wait);
        let foreign = self.shown.is_some_and(|shown| shown != source);
        if foreign && !self.remove(server, channel).await {
            self.next = soon(REMOVE_RETRY);
        }
        let Some(error) = error else {
            tracing::debug!("the own Live gave no frame for its preview picture");
            return;
        };
        tracing::debug!(%error, "sending the own Live's preview picture");
        match error.status() {
            Some(429) => {
                let wait = error
                    .retry_after()
                    .unwrap_or(LIMITED_RETRY)
                    .clamp(1.0, 60.0);
                self.next = soon(Duration::from_secs_f64(wait));
            }
            Some(403) if self.refusals < REFUSED_RETRIES => {
                self.refusals += 1;
                self.next = soon(REFUSED_RETRY);
            }
            Some(_) => {}
            // Without an answer it may have arrived all the same.
            None => self.shown = self.shown.or(Some(source)),
        }
    }

    /// Whether the server shows no picture any more.
    async fn remove(&mut self, server: &impl Transfer, channel: Uuid) -> bool {
        if let Err(error) = server.delete(channel).await
            && !matches!(error.status(), Some(403 | 404))
        {
            tracing::debug!(%error, "removing the own Live's preview picture");
            return false;
        }
        self.shown = None;
        true
    }
}

struct Server(Weak<Inner>);

impl Server {
    /// Forgets the call's hold on `inner` before anything is awaited.
    fn http(&self) -> Option<gelabber_client::Http> {
        let inner = self.0.upgrade()?;
        let http = inner.client().http().clone();
        crate::release_elsewhere(inner);
        Some(http)
    }
}

/// The app closed.
fn closed() -> ApiError {
    ApiError::Decode("closed".into())
}

impl Transfer for Server {
    async fn picture(&self, source: u64) -> Option<Vec<u8>> {
        let (to, frame) = oneshot::channel();
        let waiting = Waiting::start(&self.0, Still { source, to });
        let frame = tokio::time::timeout(FRAME_WAIT, frame).await;
        drop(waiting);
        let frame = frame.ok()?.ok()?;
        tokio::task::spawn_blocking(move || jpeg(&frame))
            .await
            .ok()?
    }

    async fn put(&self, channel: Uuid, jpeg: Vec<u8>) -> Result<(), ApiError> {
        let http = self.http().ok_or_else(closed)?;
        http.put_live_preview(channel, jpeg).await
    }

    async fn delete(&self, channel: Uuid) -> Result<(), ApiError> {
        let http = self.http().ok_or_else(closed)?;
        http.delete_live_preview(channel).await
    }
}

#[cfg(all(test, feature = "media"))]
impl LivePreview {
    /// The picture that would go out of `source` now.
    pub async fn picture_of(inner: &Arc<Inner>, source: u64) -> Option<Vec<u8>> {
        Server(Arc::downgrade(inner)).picture(source).await
    }

    pub fn is_announced(&self) -> bool {
        self.own.borrow().live.is_some()
    }
}

/// The capture hands out frames large enough for the picture while this
/// lives.
struct Waiting(Weak<Inner>);

impl Waiting {
    fn start(inner: &Weak<Inner>, still: Still) -> Self {
        let waiting = Self(inner.clone());
        waiting.set(Some(still));
        waiting
    }

    fn set(&self, still: Option<Still>) {
        let Some(inner) = self.0.upgrade() else {
            return;
        };
        *inner.live_preview.still.lock() = still;
        #[cfg(feature = "media")]
        crate::media::follow_still(&inner);
        crate::release_elsewhere(inner);
    }
}

impl Drop for Waiting {
    fn drop(&mut self) {
        self.set(None);
    }
}

/// `size` shrunk to fit the picture, never grown.
fn fit((width, height): (u32, u32)) -> (u32, u32) {
    let edge = width.max(height).max(1);
    if edge <= MAX_EDGE {
        return (width, height);
    }
    let shrink = |side: u32| (side * MAX_EDGE / edge).max(1);
    (shrink(width), shrink(height))
}

fn jpeg(frame: &Frame) -> Option<Vec<u8>> {
    let picture = rgb(frame)?;
    let (width, height) = fit(picture.dimensions());
    let mut picture = match picture.dimensions() == (width, height) {
        true => picture,
        false => imageops::resize(&picture, width, height, FilterType::Triangle),
    };
    loop {
        for quality in [80, 60, 40] {
            let mut bytes = Vec::new();
            JpegEncoder::new_with_quality(&mut bytes, quality)
                .encode_image(&picture)
                .ok()?;
            if bytes.len() <= MAX_BYTES {
                return Some(bytes);
            }
        }
        let (width, height) = picture.dimensions();
        picture = imageops::resize(
            &picture,
            (width * 3 / 4).max(1),
            (height * 3 / 4).max(1),
            FilterType::Triangle,
        );
    }
}

/// The frame upright and in RGB. The captures' I420 is BT.601 in the limited
/// range (libyuv's `ARGBToI420`).
fn rgb(frame: &Frame) -> Option<RgbImage> {
    let (width, height) = (frame.width as usize, frame.height as usize);
    let mut pixels = Vec::with_capacity(width * height * 3);
    for row in 0..height {
        let luma = frame.y.get(row * frame.stride_y as usize..)?.get(..width)?;
        let half = |plane: &'_ [u8], stride: u32| -> Option<Vec<u8>> {
            let line = plane.get(row / 2 * stride as usize..)?;
            Some(line.get(..width.div_ceil(2))?.to_vec())
        };
        let u = half(&frame.u, frame.stride_u)?;
        let v = half(&frame.v, frame.stride_v)?;
        for (x, luma) in luma.iter().enumerate() {
            let y = 298 * (i32::from(*luma) - 16);
            let u = i32::from(u[x / 2]) - 128;
            let v = i32::from(v[x / 2]) - 128;
            let byte = |value: i32| ((value + 128) >> 8).clamp(0, 255) as u8;
            pixels.push(byte(y + 409 * v));
            pixels.push(byte(y - 100 * u - 208 * v));
            pixels.push(byte(y + 516 * u));
        }
    }
    let picture = RgbImage::from_raw(frame.width, frame.height, pixels)?;
    Some(match frame.rotation {
        90 => imageops::rotate90(&picture),
        180 => imageops::rotate180(&picture),
        270 => imageops::rotate270(&picture),
        _ => picture,
    })
}

#[cfg(test)]
mod tests;
