//! Images from the server (avatars, banners, attachments, the Living Room
//! artwork): fetched through the client's session, decoded on a worker
//! thread, scaled down there to what the device takes and the place shows,
//! and uploaded as textures. Decoded pictures share a byte budget: what was
//! not drawn lately makes room, least recently drawn first, and is fetched
//! again when it is drawn again; so is what was not drawn for some minutes
//! ([`Images::drop_unseen`]). A picture that failed is asked for again
//! after a while. Animated GIFs and WebPs keep every frame with its delay,
//! up to a cap; text attachments are fetched here too.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock, mpsc};
use std::time::{Duration, Instant};

use egui::{ColorImage, TextureHandle, TextureOptions, Vec2, ViewportId};
use gelabber_client::Client;
use parking_lot::Mutex;

/// What [`Images::get`] knows about a URL right now.
#[derive(Clone)]
pub enum ImageState {
    Loading,
    Ready(TextureHandle),
    /// Not found, not an image, or no connection: show the fallback
    /// (initials, a plain tile), never a broken-image icon.
    Failed,
}

impl ImageState {
    pub fn texture(&self) -> Option<&TextureHandle> {
        match self {
            Self::Ready(texture) => Some(texture),
            _ => None,
        }
    }
}

/// A text attachment's preview (`AttachmentText`).
#[derive(Clone, Debug, PartialEq)]
pub enum TextState {
    Loading,
    Ready(Arc<str>),
    Failed,
}

/// The frames of an animated picture and how long each stays, in seconds.
pub struct Animation {
    pub frames: Vec<(TextureHandle, f64)>,
}

impl Animation {
    /// The frame shown `time` seconds in, looping, and how long it still
    /// stays.
    pub fn at(&self, time: f64) -> (&TextureHandle, f64) {
        let total: f64 = self.frames.iter().map(|(_, d)| d).sum();
        let mut t = if total > 0.0 { time % total } else { 0.0 };
        for (texture, delay) in &self.frames {
            if t < *delay {
                return (texture, delay - t);
            }
            t -= delay;
        }
        let (texture, delay) = &self.frames[0];
        (texture, *delay)
    }
}

/// How large a picture is kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Fit {
    /// Up to what covers the monitor (the lightbox, artwork, a large avatar).
    Full,
    /// An avatar in a row ([`Fit::of_avatar`]): up to what covers a square of
    /// [`ROW_SIDE`] pixels.
    Row,
    /// Up to what covers [`AVATAR`]: an avatar that plays, wherever it does.
    Avatar,
    /// Inside the chat: up to what covers [`INLINE`] at the screen's scale.
    Inline,
    /// What stands in a spoiler's place: its colours, and nothing one could
    /// read or recognise.
    Blurred,
}

/// The widest place, in points, that shows an avatar at [`Fit::Row`].
const ROW: f32 = 64.0;
/// The side of a [`Fit::Row`] in pixels. The renderer has no mipmaps: from
/// 64 pixels a row's 36 points look softer than from the whole picture.
const ROW_SIDE: u32 = 128;

impl Fit {
    /// For an uploaded avatar `width` points wide at the screen's `scale`.
    pub fn of_avatar(width: f32, scale: f32) -> Self {
        if width <= ROW && ROW * scale <= ROW_SIDE as f32 {
            Self::Row
        } else {
            Self::Full
        }
    }
}

/// `image` for a [`Fit::Row`], scaled so that its detail stays sharp.
fn row_sized(image: ColorImage) -> ColorImage {
    let [w, h] = image.resolution();
    let limit = Limit {
        max_side: usize::MAX,
        cover: Some([ROW_SIDE; 2]),
    };
    let [to_w, to_h] = fitted(w as u32, h as u32, &limit);
    if [to_w as usize, to_h as usize] == [w, h] {
        return image;
    }
    let whole = image::RgbaImage::from_fn(w as u32, h as u32, |x, y| {
        image::Rgba(image[(x as usize, y as usize)].to_array())
    });
    let filter = image::imageops::FilterType::Lanczos3;
    let mut small = image::imageops::resize(&whole, to_w, to_h, filter);
    // The filter overshoots; a premultiplied colour stays within its alpha.
    for image::Rgba([r, g, b, a]) in small.pixels_mut() {
        for colour in [r, g, b] {
            *colour = (*colour).min(*a);
        }
    }
    ColorImage::from_rgba_premultiplied([to_w as usize, to_h as usize], small.as_raw())
}

/// A blurred picture's size in pixels, and how far each of them spreads.
const BLURRED: [f32; 2] = [32.0, 32.0];
const SPREAD: f32 = 4.0;

/// `image` out of focus.
fn blurred(image: &ColorImage) -> ColorImage {
    let [w, h] = image.resolution();
    let sharp = image::RgbaImage::from_fn(w as u32, h as u32, |x, y| {
        image::Rgba(image[(x as usize, y as usize)].to_array())
    });
    let soft = image::imageops::blur(&sharp, SPREAD);
    ColorImage::from_rgba_premultiplied([w, h], soft.as_raw())
}

/// The largest box the chat shows a picture in: a link preview's image is
/// up to 432 wide, a picture up to 240 high.
pub const INLINE: [f32; 2] = [432.0, 240.0];

/// The size of an uploaded avatar's still, in pixels at every scale: the
/// 200 frames of up to 512×512 the server takes then hold 50 MiB, inside
/// [`ANIMATION_MAX`], where they would hold 200 MiB at their own size.
const AVATAR: [f32; 2] = [256.0, 256.0];

/// Decoded pictures and frames kept at once, in bytes of RGBA.
const BUDGET: usize = 256 * 1024 * 1024;
/// How long a picture stays that is no longer on screen, long enough for a
/// look elsewhere or a short call: coming back then loads nothing.
const UNSEEN: Duration = Duration::from_secs(10 * 60);
/// The same while the window is minimised or in the tray.
const UNSEEN_AWAY: Duration = Duration::from_secs(5 * 60);
/// What is no larger stays: avatars, emoji and icons of up to 128×128 are
/// little together, and missing they would show all over a page.
const SMALL: usize = 128 * 128 * 4;
/// How often [`Images::drop_unseen`] looks at all pictures at most.
const LOOK_EVERY: Duration = Duration::from_secs(30);
/// What one animation may hold; a larger one shows its first frame,
/// marked as [`Images::capped`].
const ANIMATION_MAX: usize = 64 * 1024 * 1024;
/// Full-size frames one animation may make the decoder produce before it
/// shows its first frame instead: a tiny file with a huge canvas and many
/// frames must not keep a worker busy for minutes.
const ANIMATION_WORK: usize = 1024 * 1024 * 1024;
/// Larger pictures are not decoded at all (a 48 MP photo still is).
pub const MAX_PIXELS: u64 = 50_000_000;
/// The first wait before a failed picture is asked for again; it doubles
/// with each failure up to [`RETRY_MAX`].
const RETRY_FIRST: Duration = Duration::from_secs(30);
const RETRY_MAX: Duration = Duration::from_secs(15 * 60);
/// Pictures under way at once while those an outage left out are asked for
/// again, as many as a browser asks one server for.
const AFTER_OUTAGE: usize = 6;

enum Kind {
    Loading,
    Ready {
        texture: TextureHandle,
        animation: Option<Arc<Animation>>,
        /// An animation shown as its first frame because it is too large.
        capped: bool,
        bytes: usize,
    },
    /// Dropped for the budget or unseen for long; fetched again when it is drawn.
    Evicted,
    Failed {
        at: Instant,
        failures: u32,
        /// Why the bytes can never show: not fetched again by itself, only
        /// by [`Images::retry`].
        never: Option<Undecodable>,
        /// When it was asked for, if no server answered: the next connection
        /// is worth another try before the wait is over.
        unanswered: Option<Instant>,
    },
}

/// Why a picture's bytes can never show, however often they are fetched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Undecodable {
    /// More pixels than [`MAX_PIXELS`], or more bytes than a download takes.
    TooLarge,
    /// No picture this app decodes, or a decoder gave up on it.
    Unreadable,
}

struct Entry {
    kind: Kind,
    /// Where and in which pass it was last drawn, and when.
    used: (ViewportId, u64, Instant),
    /// The texture's size, kept after eviction so a box does not jump.
    size: Option<Vec2>,
}

struct Cache {
    entries: HashMap<(String, Fit), Entry>,
    bytes: usize,
    budget: usize,
    /// The pass that last evicted.
    evicted: (ViewportId, u64),
    /// When [`Images::drop_unseen`] last looked.
    looked: Instant,
    /// Since when the gateway is open.
    connected: Option<Instant>,
}

impl Default for Cache {
    fn default() -> Self {
        Self {
            entries: HashMap::new(),
            bytes: 0,
            budget: BUDGET,
            evicted: (ViewportId::ROOT, u64::MAX),
            looked: Instant::now(),
            connected: None,
        }
    }
}

#[derive(Clone)]
pub struct Images {
    client: Client,
    cache: Arc<Mutex<Cache>>,
    texts: Arc<Mutex<HashMap<String, TextState>>>,
    loading: Arc<AtomicUsize>,
}

/// Linear filtering with mipmaps: photos are shown smaller than they are,
/// and the browser scales them smoothly too.
pub const PHOTO: TextureOptions = TextureOptions {
    magnification: egui::TextureFilter::Linear,
    minification: egui::TextureFilter::Linear,
    wrap_mode: egui::TextureWrapMode::ClampToEdge,
    mipmap_mode: Some(egui::TextureFilter::Linear),
};

fn used_now(ctx: &egui::Context) -> (ViewportId, u64, Instant) {
    let viewport = ctx.viewport_id();
    (
        viewport,
        ctx.cumulative_pass_nr_for(viewport),
        Instant::now(),
    )
}

fn retry_after(failures: u32) -> Duration {
    RETRY_FIRST
        .saturating_mul(1 << failures.saturating_sub(1).min(10))
        .min(RETRY_MAX)
}

impl Images {
    pub fn new(client: Client) -> Self {
        Self {
            client,
            cache: Arc::default(),
            texts: Arc::default(),
            loading: Arc::default(),
        }
    }

    pub fn client(&self) -> &Client {
        &self.client
    }

    /// Every pass: since when the gateway is open. The pictures asked for
    /// before that got no answer are asked for again as they are drawn.
    pub fn connected(&self, since: Option<Instant>) {
        self.cache.lock().connected = since;
    }

    /// The image behind `url` (a server path like `/api/avatars/…` or an
    /// absolute URL); starts loading it the first time. An animation is
    /// its first frame here; [`Self::frame`] plays it.
    pub fn get(&self, ctx: &egui::Context, url: &str) -> ImageState {
        self.shown(ctx, url, Fit::Full)
    }

    /// [`Self::get`] for a picture drawn at `fit`.
    pub fn shown(&self, ctx: &egui::Context, url: &str, fit: Fit) -> ImageState {
        self.look(ctx, url, fit, true).0
    }

    /// The size of the picture at `fit` for laying out its box, without
    /// counting as drawn; starts loading it the first time.
    pub fn natural(&self, ctx: &egui::Context, url: &str, fit: Fit) -> Option<Vec2> {
        self.look(ctx, url, fit, false).1
    }

    /// Whether the picture at `fit` failed, without counting as drawn.
    pub fn failed(&self, ctx: &egui::Context, url: &str, fit: Fit) -> bool {
        matches!(self.look(ctx, url, fit, false).0, ImageState::Failed)
    }

    /// The state and size of an entry; `drawn` marks it used and brings
    /// an evicted one back.
    fn look(
        &self,
        ctx: &egui::Context,
        url: &str,
        fit: Fit,
        drawn: bool,
    ) -> (ImageState, Option<Vec2>) {
        let key = (url.to_owned(), fit);
        // Evicted textures are freed after the lock is released.
        let mut _evicted = Vec::new();
        let failures = {
            let mut cache = self.cache.lock();
            // Over budget, what left the screen goes, once per pass.
            let pass = used_now(ctx);
            if cache.bytes > cache.budget && cache.evicted != (pass.0, pass.1) {
                cache.evicted = (pass.0, pass.1);
                _evicted = evict(ctx, &mut cache, &key);
            }
            let connected = cache.connected;
            let entry = cache.entries.entry(key).or_insert_with(|| Entry {
                kind: Kind::Evicted,
                used: used_now(ctx),
                size: None,
            });
            if drawn {
                entry.used = used_now(ctx);
            }
            let failures = match &entry.kind {
                Kind::Ready { texture, .. } => {
                    return (
                        ImageState::Ready(texture.clone()),
                        Some(texture.resolution_vec2()),
                    );
                }
                Kind::Loading => return (ImageState::Loading, entry.size),
                Kind::Failed {
                    at,
                    failures,
                    never,
                    unanswered,
                } => {
                    let left = retry_after(*failures).saturating_sub(at.elapsed());
                    // At the limit this waits for one under way, whose end
                    // draws the next frame.
                    let back = unanswered.is_some_and(|asked| Some(asked) < connected)
                        && self.loading.load(Ordering::Acquire) < AFTER_OUTAGE;
                    if never.is_some() || !(back || left.is_zero()) {
                        if never.is_none() {
                            ctx.request_repaint_after(left);
                        }
                        return (ImageState::Failed, entry.size);
                    }
                    *failures
                }
                // Never loaded (size unknown) or evicted: only a draw
                // brings an evicted picture back, a layout keeps its size.
                Kind::Evicted if entry.size.is_some() && !drawn => {
                    return (ImageState::Loading, entry.size);
                }
                Kind::Evicted => 0,
            };
            entry.kind = Kind::Loading;
            failures
        };
        self.load(ctx, url, fit, failures);
        (
            ImageState::Loading,
            self.cache
                .lock()
                .entries
                .get(&(url.to_owned(), fit))
                .and_then(|e| e.size),
        )
    }

    /// Fetches and decodes an entry [`Self::look`] set to loading.
    fn load(&self, ctx: &egui::Context, url: &str, fit: Fit, failures: u32) {
        self.loading.fetch_add(1, Ordering::AcqRel);
        let scale = ctx.pixels_per_point().max(1.0);
        let cover = match fit {
            Fit::Full => ctx.input(|i| i.viewport().monitor_size).map(|m| m * scale),
            Fit::Row | Fit::Avatar => Some(Vec2::from(AVATAR)),
            Fit::Inline => Some(Vec2::from(INLINE) * scale),
            Fit::Blurred => Some(Vec2::from(BLURRED)),
        };
        let limit = Limit {
            // What the GPU device takes, as eframe reports it.
            max_side: ctx.input(|i| i.max_texture_side),
            cover: cover.map(|c| [c.x.ceil() as u32, c.y.ceil() as u32]),
        };
        let this = self.clone();
        let ctx = ctx.clone();
        let url = url.to_owned();
        let http = self.client.http().clone();
        let asked = Instant::now();
        self.client.spawn(async move {
            let bytes = http.bytes(&url, gelabber_client::Download::Image).await;
            // Also what a proxy says for a server that is away.
            let unanswered = matches!(&bytes, Err(e) if e.fault().is_some()
                || matches!(e.status(), Some(502..=504)));
            // Decoding a large PNG takes tens of milliseconds: not on the
            // UI thread and not on the two runtime workers.
            decode_off_thread(Box::new(move || {
                let decoded = match bytes {
                    // A download over its cap is the only `Decode` error of `bytes`.
                    Err(gelabber_client::ApiError::Decode(_)) => Err(Some(Undecodable::TooLarge)),
                    // No connection, a server error: worth asking again later.
                    Err(_) => Err(None),
                    // A decoder that panics on a crafted file fails the picture, not the worker.
                    Ok(b) => std::panic::catch_unwind(|| decode_checked(&b, &limit))
                        .unwrap_or(Err(Undecodable::Unreadable))
                        .map_err(Some),
                };
                let (frames, capped, never) = match decoded {
                    Ok(Decoded { frames, capped }) => (frames, capped, None),
                    Err(never) => (Vec::new(), false, never),
                };
                let frames = match (fit, frames.first()) {
                    (Fit::Blurred, Some((first, _))) => vec![(blurred(first), 0.0)],
                    (Fit::Row, Some(_)) => frames
                        .into_iter()
                        .take(1)
                        .map(|(first, delay)| (row_sized(first), delay))
                        .collect(),
                    _ => frames,
                };
                let bytes: usize = frames.iter().map(|(i, _)| i.pixels().len() * 4).sum();
                let name = match fit {
                    Fit::Full => url.clone(),
                    Fit::Row => format!("{url}@row"),
                    Fit::Avatar => format!("{url}@avatar"),
                    Fit::Inline => format!("{url}@inline"),
                    Fit::Blurred => format!("{url}@blurred"),
                };
                let kind = match frames.len() {
                    0 => Kind::Failed {
                        at: Instant::now(),
                        failures: failures + 1,
                        never,
                        unanswered: unanswered.then_some(asked),
                    },
                    1 => {
                        let (image, _) = frames.into_iter().next().expect("one frame");
                        Kind::Ready {
                            texture: ctx.load_texture(name, image, PHOTO),
                            animation: None,
                            capped,
                            bytes,
                        }
                    }
                    _ => {
                        let frames: Vec<(TextureHandle, f64)> = frames
                            .into_iter()
                            .enumerate()
                            .map(|(i, (image, delay))| {
                                (ctx.load_texture(format!("{name}#{i}"), image, PHOTO), delay)
                            })
                            .collect();
                        Kind::Ready {
                            texture: frames[0].0.clone(),
                            animation: Some(Arc::new(Animation { frames })),
                            capped: false,
                            bytes,
                        }
                    }
                };
                let dropped = this.settle(&ctx, (url, fit), kind);
                drop(dropped);
                this.loading.fetch_sub(1, Ordering::AcqRel);
                ctx.request_repaint();
            }));
        });
    }

    /// Stores a finished load and makes room for it; returns what was
    /// evicted, to be dropped outside the lock.
    fn settle(&self, ctx: &egui::Context, key: (String, Fit), kind: Kind) -> Vec<Kind> {
        let mut cache = self.cache.lock();
        let added = match &kind {
            Kind::Ready { bytes, .. } => *bytes,
            _ => 0,
        };
        let size = match &kind {
            Kind::Ready { texture, .. } => Some(texture.resolution_vec2()),
            _ => None,
        };
        let entry = cache.entries.entry(key.clone()).or_insert_with(|| Entry {
            kind: Kind::Evicted,
            used: used_now(ctx),
            size: None,
        });
        let old = std::mem::replace(&mut entry.kind, kind);
        entry.size = size.or(entry.size);
        let freed = match &old {
            Kind::Ready { bytes, .. } => *bytes,
            _ => 0,
        };
        cache.bytes = cache.bytes - freed + added;
        let mut dropped = vec![old];
        dropped.extend(evict(ctx, &mut cache, &key));
        dropped
    }

    /// Drops the pictures not drawn for [`UNSEEN`], or for [`UNSEEN_AWAY`]
    /// while the window is `away`, and returns the textures that nothing
    /// uses any more. What each window drew last stays, so a window comes
    /// back as it was left.
    pub fn drop_unseen(
        &self,
        ctx: &egui::Context,
        away: bool,
        now: Instant,
    ) -> Vec<egui::TextureId> {
        let limit = if away { UNSEEN_AWAY } else { UNSEEN };
        // Freed after the lock is released.
        let mut dropped = Vec::new();
        {
            let mut cache = self.cache.lock();
            if now.saturating_duration_since(cache.looked) < LOOK_EVERY {
                return Vec::new();
            }
            cache.looked = now;
            let mut freed = 0;
            for entry in cache.entries.values_mut() {
                let (viewport, pass, at) = entry.used;
                if let Kind::Ready { bytes, .. } = &entry.kind
                    && *bytes > SMALL
                    && now.saturating_duration_since(at) > limit
                    && !(pass..=pass + 1).contains(&ctx.cumulative_pass_nr_for(viewport))
                {
                    freed += bytes;
                    dropped.push(std::mem::replace(&mut entry.kind, Kind::Evicted));
                }
            }
            cache.bytes -= freed;
        }
        let mut textures = Vec::new();
        for kind in &dropped {
            match kind {
                Kind::Ready {
                    animation: Some(animation),
                    ..
                } => textures.extend(animation.frames.iter().map(|(frame, _)| frame.id())),
                Kind::Ready { texture, .. } => textures.push(texture.id()),
                _ => {}
            }
        }
        drop(dropped);
        let held = ctx.tex_manager();
        let held = held.read();
        textures.retain(|id| held.meta(*id).is_none());
        textures
    }

    /// The picture as it is now: an animation's current frame while
    /// `play` (the browser animates; reduced motion stops it), else
    /// [`Self::shown`]. Repaints when the next frame is due.
    pub fn frame(&self, ctx: &egui::Context, url: &str, play: bool, fit: Fit) -> ImageState {
        let state = self.shown(ctx, url, fit);
        if !play {
            return state;
        }
        let animation = match self.cache.lock().entries.get(&(url.to_owned(), fit)) {
            Some(Entry {
                kind:
                    Kind::Ready {
                        animation: Some(animation),
                        ..
                    },
                ..
            }) => animation.clone(),
            _ => return state,
        };
        let (texture, left) = animation.at(ctx.input(|i| i.time));
        ctx.request_repaint_after(Duration::from_secs_f64(left.max(0.01)));
        ImageState::Ready(texture.clone())
    }

    /// The texture already decoded for `url` at `fit`, if any, without
    /// starting a load or counting as drawn: a stand-in while another
    /// version of the same picture loads.
    pub fn peek(&self, url: &str, fit: Fit) -> Option<TextureHandle> {
        match self.cache.lock().entries.get(&(url.to_owned(), fit)) {
            Some(Entry {
                kind: Kind::Ready { texture, .. },
                ..
            }) => Some(texture.clone()),
            _ => None,
        }
    }

    /// The avatar at `url` in its other size, if that is there, counted as
    /// drawn: it stands in while `fit` loads or when that failed.
    pub fn stand_in(&self, ctx: &egui::Context, url: &str, fit: Fit) -> Option<TextureHandle> {
        let other = match fit {
            Fit::Row => Fit::Full,
            Fit::Full => Fit::Row,
            _ => return None,
        };
        self.peek(url, other)
            .and_then(|_| self.shown(ctx, url, other).texture().cloned())
    }

    /// Whether the picture at `fit` failed for good because it is too
    /// large to show, without counting as drawn.
    pub fn too_large(&self, url: &str, fit: Fit) -> bool {
        matches!(
            self.cache.lock().entries.get(&(url.to_owned(), fit)),
            Some(Entry {
                kind: Kind::Failed {
                    never: Some(Undecodable::TooLarge),
                    ..
                },
                ..
            })
        )
    }

    /// Whether the picture at `fit` is an animation shown as its first
    /// frame because it is too large to play, without counting as drawn.
    pub fn capped(&self, url: &str, fit: Fit) -> bool {
        matches!(
            self.cache.lock().entries.get(&(url.to_owned(), fit)),
            Some(Entry {
                kind: Kind::Ready { capped: true, .. },
                ..
            })
        )
    }

    /// Asks for a picture that failed again ("Erneut laden").
    pub fn retry(&self, url: &str) {
        self.cache
            .lock()
            .entries
            .retain(|(at, _), entry| at != url || !matches!(entry.kind, Kind::Failed { .. }));
    }

    /// When the picture at `url` last failed to load, if it did.
    #[cfg(test)]
    pub(crate) fn failed_at(&self, url: &str) -> Option<Instant> {
        self.cache
            .lock()
            .entries
            .iter()
            .filter(|((u, _), _)| u == url)
            .filter_map(|(_, entry)| match entry.kind {
                Kind::Failed { at, .. } => Some(at),
                _ => None,
            })
            .max()
    }

    /// A picture of `size` at `url`, there without a server.
    #[cfg(test)]
    pub(crate) fn put(&self, ctx: &egui::Context, url: &str, size: [usize; 2]) {
        let image = egui::ColorImage::filled(size, egui::Color32::GOLD);
        let bytes = size[0] * size[1] * 4;
        let entry = Entry {
            kind: Kind::Ready {
                texture: ctx.load_texture(url, image, PHOTO),
                animation: None,
                capped: false,
                bytes,
            },
            used: used_now(ctx),
            size: None,
        };
        let key = (url.to_owned(), Fit::Full);
        let mut cache = self.cache.lock();
        if let std::collections::hash_map::Entry::Vacant(place) = cache.entries.entry(key) {
            place.insert(entry);
            cache.bytes += bytes;
        }
    }

    /// Bytes of decoded pictures held now.
    #[cfg(test)]
    fn held(&self) -> usize {
        self.cache.lock().bytes
    }

    /// The text attachment as far as it is known; unlike [`Self::text`]
    /// this fetches nothing.
    pub fn peek_text(&self, url: &str) -> Option<TextState> {
        self.texts.lock().get(url).cloned()
    }

    /// A text attachment as text (`decodeText`); starts fetching it the
    /// first time.
    pub fn text(&self, ctx: &egui::Context, url: &str) -> TextState {
        if let Some(state) = self.peek_text(url) {
            return state;
        }
        self.texts.lock().insert(url.to_owned(), TextState::Loading);
        self.loading.fetch_add(1, Ordering::AcqRel);
        let this = self.clone();
        let ctx = ctx.clone();
        let url = url.to_owned();
        let http = self.client.http().clone();
        self.client.spawn(async move {
            let state = match http.bytes(&url, gelabber_client::Download::Text).await {
                Ok(bytes) => TextState::Ready(decode_text(&bytes).into()),
                Err(_) => TextState::Failed,
            };
            this.texts.lock().insert(url, state);
            this.loading.fetch_sub(1, Ordering::AcqRel);
            ctx.request_repaint();
        });
        TextState::Loading
    }

    /// True while any image is still being fetched or decoded.
    pub fn busy(&self) -> bool {
        self.loading.load(Ordering::Acquire) > 0
    }
}

/// Drops pictures not drawn in their viewport's last pass, least recently
/// drawn first, until the cache fits [`BUDGET`]. What is on screen stays,
/// even over budget, so nothing flickers; `keep` just arrived.
fn evict(ctx: &egui::Context, cache: &mut Cache, keep: &(String, Fit)) -> Vec<Kind> {
    if cache.bytes <= cache.budget {
        return Vec::new();
    }
    let mut idle: Vec<((String, Fit), Instant)> = cache
        .entries
        .iter()
        .filter(|(key, entry)| {
            let (viewport, pass, at) = entry.used;
            *key != keep
                && matches!(entry.kind, Kind::Ready { .. })
                && (ctx.cumulative_pass_nr_for(viewport) > pass + 1
                    || at.elapsed() > Duration::from_secs(60))
        })
        .map(|(key, entry)| (key.clone(), entry.used.2))
        .collect();
    idle.sort_by_key(|(_, at)| *at);
    let mut dropped = Vec::new();
    for (key, _) in idle {
        if cache.bytes <= cache.budget {
            break;
        }
        if let Some(entry) = cache.entries.get_mut(&key) {
            let old = std::mem::replace(&mut entry.kind, Kind::Evicted);
            if let Kind::Ready { bytes, .. } = &old {
                cache.bytes -= bytes;
            }
            dropped.push(old);
        }
    }
    dropped
}

/// `decodeText`: UTF-16 by its byte order mark, then UTF-8, anything else
/// as Windows-1252 (Excel CSV on German systems; Latin-1 logs read right).
pub fn decode_text(bytes: &[u8]) -> String {
    let utf16 = |be: bool| {
        let units: Vec<u16> = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| {
                if be {
                    u16::from_be_bytes(*c)
                } else {
                    u16::from_le_bytes(*c)
                }
            })
            .collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xff, 0xfe, ..] => return utf16(false),
        [0xfe, 0xff, ..] => return utf16(true),
        _ => {}
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        // TextDecoder drops a UTF-8 byte order mark.
        return text.strip_prefix('\u{feff}').unwrap_or(text).to_owned();
    }
    bytes.iter().map(|b| windows_1252(*b)).collect()
}

fn windows_1252(b: u8) -> char {
    const HIGH: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž',
        '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}',
        'ž', 'Ÿ',
    ];
    match b {
        0x80..=0x9f => HIGH[(b - 0x80) as usize],
        _ => b as char,
    }
}

pub(crate) type Job = Box<dyn FnOnce() + Send>;

/// Worker threads shared by all decodes: a member list or a chat full of
/// avatars must not start one OS thread per image.
const DECODERS: usize = 2;

/// Runs `job` on an image worker, or here when there is none: true when it
/// ran here.
pub(crate) fn decode_off_thread(job: Job) -> bool {
    static QUEUE: OnceLock<Option<mpsc::Sender<Job>>> = OnceLock::new();
    let queue = QUEUE.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Job>();
        let rx = Arc::new(Mutex::new(rx));
        let started = (0..DECODERS)
            .filter(|_| {
                let rx = rx.clone();
                std::thread::Builder::new()
                    .name("gelabber-image".into())
                    .spawn(move || {
                        loop {
                            // The lock is held only to receive, not while decoding.
                            let next = rx.lock().recv();
                            match next {
                                Ok(job) => job(),
                                Err(_) => break,
                            }
                        }
                    })
                    .is_ok()
            })
            .count();
        (started > 0).then_some(tx)
    });
    // Without a worker the job runs here: slower, but the entry still settles.
    match queue {
        Some(tx) => match tx.send(job) {
            Ok(()) => false,
            Err(mpsc::SendError(job)) => {
                job();
                true
            }
        },
        None => {
            job();
            true
        }
    }
}

/// PNG, JPEG, WebP or GIF (first frame) as an egui image, at full size:
/// for the app's own bundled pictures.
pub fn decode(bytes: &[u8]) -> Option<ColorImage> {
    let image = image::load_from_memory(bytes).ok()?.to_rgba8();
    let size = [image.width() as usize, image.height() as usize];
    Some(ColorImage::from_rgba_unmultiplied(size, image.as_raw()))
}

/// How large a decoded picture may be.
#[derive(Clone, Copy, Debug)]
pub struct Limit {
    /// The device's largest texture side: no side gets longer.
    pub max_side: usize,
    /// A box in pixels: the picture shrinks until it just covers it.
    pub cover: Option<[u32; 2]>,
}

/// The size a `width`×`height` picture is kept at: never larger than it
/// is, covering `limit.cover`, both sides within `limit.max_side`.
pub fn fitted(width: u32, height: u32, limit: &Limit) -> [u32; 2] {
    let (w, h) = (f64::from(width.max(1)), f64::from(height.max(1)));
    let side = limit.max_side.clamp(1, u32::MAX as usize) as f64;
    let mut scale = (side / w).min(side / h).min(1.0);
    if let Some([bw, bh]) = limit.cover {
        scale = scale.min((f64::from(bw) / w).max(f64::from(bh) / h));
    }
    if scale >= 1.0 {
        return [width, height];
    }
    let fit = |n: f64| ((n * scale).round() as u32).clamp(1, side as u32);
    [fit(w), fit(h)]
}

/// The decoders' own limits: dimensions above [`MAX_PIXELS`] and buffers
/// beyond it fail instead of allocating.
fn limits() -> image::Limits {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(1 << 16);
    limits.max_image_height = Some(1 << 16);
    limits.max_alloc = Some(MAX_PIXELS * 4 + 16 * 1024 * 1024);
    limits
}

fn to_color(image: &image::RgbaImage) -> ColorImage {
    let size = [image.width() as usize, image.height() as usize];
    ColorImage::from_rgba_unmultiplied(size, image.as_raw())
}

/// The picture of `bytes` at its own size, upright; an animation's first
/// frame.
pub fn decode_original(bytes: &[u8]) -> Option<image::DynamicImage> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    reader.limits(limits());
    // The server keeps the EXIF orientation in the original and sends the
    // size as shown, so the picture is turned upright here (#574).
    let mut decoder = reader.into_decoder().ok()?;
    // `into_decoder` checks the edges only; `decode` would check this.
    if image::ImageDecoder::total_bytes(&decoder) > limits().max_alloc.unwrap_or(u64::MAX) {
        return None;
    }
    let orientation = image::ImageDecoder::orientation(&mut decoder).ok();
    let mut image = image::DynamicImage::from_decoder(decoder).ok()?;
    if let Some(orientation) = orientation {
        image.apply_orientation(orientation);
    }
    Some(image)
}

/// One picture of `bytes`, scaled to `limit`.
fn decode_still(bytes: &[u8], limit: &Limit) -> Option<ColorImage> {
    let image = decode_original(bytes)?;
    let [w, h] = fitted(image.width(), image.height(), limit);
    let image = if [w, h] == [image.width(), image.height()] {
        image
    } else {
        image.resize_exact(w, h, image::imageops::FilterType::Triangle)
    };
    Some(to_color(&image.to_rgba8()))
}

/// The middle square of the picture of `bytes`, `side` pixels at most and
/// never larger than it is: a chip's thumbnail (GEL-267). The dimensions
/// are read first; none for 0 or more than [`MAX_PIXELS`], or for what
/// cannot be decoded. An animation gives its first frame.
pub(crate) fn thumbnail(bytes: &[u8], side: u32) -> Option<ColorImage> {
    let (width, height) = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()?;
    if width == 0 || height == 0 || u64::from(width) * u64::from(height) > MAX_PIXELS {
        return None;
    }
    let image = decode_original(bytes)?;
    let short = image.width().min(image.height());
    let square = image.crop_imm(
        (image.width() - short) / 2,
        (image.height() - short) / 2,
        short,
        short,
    );
    let side = short.min(side);
    Some(to_color(&square.thumbnail_exact(side, side).to_rgba8()))
}

/// Browsers show a frame of 0 or 10ms or less for 100ms.
fn frame_delay(delay: image::Delay) -> f64 {
    let (numer, denom) = delay.numer_denom_ms();
    let ms = f64::from(numer) / f64::from(denom.max(1));
    if ms <= 10.0 { 0.1 } else { ms / 1000.0 }
}

/// What [`decode_animation`] made of a picture's frames.
enum Frames {
    /// Two frames or more, each with its delay.
    Played(Vec<(ColorImage, f64)>),
    /// No animation, or a broken one: shown as a still picture.
    Still,
    /// Holds more than [`ANIMATION_MAX`], or has the decoder produce more
    /// than its work cap of full-size frames: shown as its first frame.
    Capped,
}

/// The frames of an animation, each scaled as it is decoded; past
/// `work_max` bytes of full-size frames it is [`Frames::Capped`].
fn decode_animation(
    mut frames: image::Frames<'_>,
    width: u32,
    height: u32,
    limit: &Limit,
    work_max: usize,
) -> Frames {
    let [w, h] = fitted(width, height, limit);
    let mut out = Vec::new();
    let mut held = 0;
    let mut work = 0;
    while let Some(frame) = frames.next() {
        let Ok(frame) = frame else {
            return Frames::Still;
        };
        let delay = frame_delay(frame.delay());
        let buffer = frame.into_buffer();
        work += buffer.as_raw().len();
        if work > work_max {
            return over_cap(out.is_empty(), &mut frames);
        }
        let buffer = if [w, h] == [buffer.width(), buffer.height()] {
            buffer
        } else {
            image::imageops::resize(&buffer, w, h, image::imageops::FilterType::Triangle)
        };
        held += buffer.as_raw().len();
        if held > ANIMATION_MAX {
            return over_cap(out.is_empty(), &mut frames);
        }
        out.push((to_color(&buffer), delay));
    }
    if out.len() > 1 {
        Frames::Played(out)
    } else {
        Frames::Still
    }
}

/// What a picture over a cap is: a large still when it went over on its
/// `first` frame and no other follows, else a capped animation.
fn over_cap(first: bool, rest: &mut image::Frames<'_>) -> Frames {
    if first && !matches!(rest.next(), Some(Ok(_))) {
        Frames::Still
    } else {
        Frames::Capped
    }
}

/// A picture [`decode_checked`] decoded: one frame at least.
pub struct Decoded {
    /// Every frame with its delay in seconds; one (delay 0) for a still.
    pub frames: Vec<(ColorImage, f64)>,
    /// An animation too large to play, kept as its first frame.
    pub capped: bool,
}

/// Every frame of an animated GIF or WebP with its delay in seconds; one
/// frame (delay 0) for still pictures, none when it is no picture or too
/// large to decode. Every frame is scaled to `limit`, and the dimensions
/// are read before anything is decoded.
pub fn decode_fitted(bytes: &[u8], limit: &Limit) -> Vec<(ColorImage, f64)> {
    decode_checked(bytes, limit).map_or_else(|_| Vec::new(), |d| d.frames)
}

/// [`decode_fitted`], with why nothing came out and whether an animation
/// was too large to play.
pub fn decode_checked(bytes: &[u8], limit: &Limit) -> Result<Decoded, Undecodable> {
    use image::{AnimationDecoder, ImageDecoder};
    let dimensions = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()
        .and_then(|r| r.into_dimensions().ok());
    let Some((width, height)) = dimensions else {
        return Err(Undecodable::Unreadable);
    };
    if width == 0 || height == 0 {
        return Err(Undecodable::Unreadable);
    }
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(Undecodable::TooLarge);
    }
    let cursor = || std::io::Cursor::new(bytes);
    let frames = match image::guess_format(bytes) {
        Ok(image::ImageFormat::Gif) => image::codecs::gif::GifDecoder::new(cursor())
            .ok()
            .and_then(|mut d| d.set_limits(limits()).ok().map(|()| d))
            .map(|d| decode_animation(d.into_frames(), width, height, limit, ANIMATION_WORK)),
        Ok(image::ImageFormat::WebP) => image::codecs::webp::WebPDecoder::new(cursor())
            .ok()
            .filter(|d| d.has_animation())
            .and_then(|mut d| d.set_limits(limits()).ok().map(|()| d))
            .map(|d| decode_animation(d.into_frames(), width, height, limit, ANIMATION_WORK)),
        _ => None,
    };
    let capped = match frames {
        Some(Frames::Played(frames)) => {
            return Ok(Decoded {
                frames,
                capped: false,
            });
        }
        Some(Frames::Capped) => true,
        Some(Frames::Still) | None => false,
    };
    decode_still(bytes, limit)
        .map(|i| Decoded {
            frames: vec![(i, 0.0)],
            capped,
        })
        .ok_or(Undecodable::Unreadable)
}

/// A bundled image (assets/images), decoded once per context.
pub fn bundled(
    ctx: &egui::Context,
    name: &'static str,
    bytes: &'static [u8],
) -> Option<TextureHandle> {
    let id = egui::Id::unique(("gelabber-bundled", name));
    if let Some(texture) = ctx.data(|d| d.get_temp::<TextureHandle>(id)) {
        return Some(texture);
    }
    let texture = ctx.load_texture(name, decode(bytes)?, PHOTO);
    ctx.data_mut(|d| d.insert_temp(id, texture.clone()));
    Some(texture)
}

/// A bundled picture [`bundled_async`] decodes on the image worker.
#[derive(Clone)]
enum Bundled {
    Loading,
    Ready(TextureHandle),
    Failed,
}

/// The pictures of one context that [`bundled_async`] asked for.
type BundledDecodes = Arc<Mutex<HashMap<&'static str, Bundled>>>;

fn bundled_id() -> egui::Id {
    egui::Id::unique("gelabber-bundled-decodes")
}

/// A bundled image (assets/images) too large to decode in a frame (the
/// sign-in pages' artwork took about 30 ms in a release build, GEL-498):
/// decoded on the image worker the first time a context asks for it, then
/// kept for that context. `None` until it arrives, and for good when it
/// cannot be decoded; a repaint follows its arrival.
pub fn bundled_async(
    ctx: &egui::Context,
    name: &'static str,
    bytes: &'static [u8],
) -> Option<TextureHandle> {
    bundled_on(ctx, name, bytes, decode_off_thread)
}

/// [`bundled_async`] with the job handed to `run`, which says whether it
/// ran the job before it returned (tests hold the job back).
fn bundled_on(
    ctx: &egui::Context,
    name: &'static str,
    bytes: &'static [u8],
    run: impl FnOnce(Job) -> bool,
) -> Option<TextureHandle> {
    let decodes = ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<BundledDecodes>(bundled_id())
            .clone()
    });
    {
        let mut decodes = decodes.lock();
        match decodes.get(name) {
            Some(Bundled::Ready(texture)) => return Some(texture.clone()),
            Some(Bundled::Loading | Bundled::Failed) => return None,
            None => {
                decodes.insert(name, Bundled::Loading);
            }
        }
    }
    let job_ctx = ctx.clone();
    let job_decodes = decodes.clone();
    let ran_here = run(Box::new(move || {
        // A decoder or texture upload that panics fails the picture, not
        // the worker: the picture never stays `Loading`.
        let state = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            decode(bytes).map(|image| job_ctx.load_texture(name, image, PHOTO))
        }))
        .ok()
        .flatten()
        .map_or(Bundled::Failed, Bundled::Ready);
        job_decodes.lock().insert(name, state);
        job_ctx.request_repaint();
    }));
    // Without a worker the decode ran here. A worker that already finished
    // shows its picture next frame, like one that took longer.
    if !ran_here {
        return None;
    }
    match decodes.lock().get(name) {
        Some(Bundled::Ready(texture)) => Some(texture.clone()),
        _ => None,
    }
}

/// True while a [`bundled_async`] picture of `ctx` is still being decoded.
pub fn bundled_loading(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<BundledDecodes>(bundled_id()))
        .is_some_and(|decodes| {
            decodes
                .lock()
                .values()
                .any(|b| matches!(b, Bundled::Loading))
        })
}

/// The UV rect that makes an image of `image` size cover `target` like
/// CSS `background-size: cover; background-position: center`.
pub fn cover_uv(image: egui::Vec2, target: egui::Vec2) -> egui::Rect {
    let scale = (target.x / image.x).max(target.y / image.y);
    let shown = target / scale / image;
    let min = (egui::Vec2::splat(1.0) - shown) / 2.0;
    egui::Rect::from_min_size(min.to_pos2(), shown)
}

/// Paints an image over `rect`, covering it like [`cover_uv`].
pub fn paint_cover(
    painter: &egui::Painter,
    rect: egui::Rect,
    round: egui::CornerRadius,
    texture: &TextureHandle,
) {
    let uv = cover_uv(texture.resolution_vec2(), rect.size());
    let face = egui::epaint::RectShape::filled(rect, round, egui::Color32::WHITE);
    painter.add(face.with_texture(texture.id(), uv));
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Images of a server nobody answers for, for views that need some.
    pub(crate) fn none() -> &'static Images {
        static NONE: std::sync::OnceLock<Images> = std::sync::OnceLock::new();
        NONE.get_or_init(|| Images::new(Client::new("http://127.0.0.1:9").expect("client")))
    }

    const ANY: Limit = Limit {
        max_side: 16384,
        cover: None,
    };

    fn two_frame_gif() -> Vec<u8> {
        use image::{Delay, Frame, Rgba, RgbaImage};
        let mut out = Vec::new();
        {
            let mut encoder = image::codecs::gif::GifEncoder::new(&mut out);
            for (color, ms) in [([255, 0, 0, 255], 120), ([0, 0, 255, 255], 300)] {
                let buffer = RgbaImage::from_pixel(4, 3, Rgba(color));
                let frame = Frame::from_parts(buffer, 0, 0, Delay::from_numer_denom_ms(ms, 1));
                encoder.encode_frame(frame).expect("frame");
            }
        }
        out
    }

    /// A 4×2 JPEG whose EXIF says "turn 90° clockwise" (orientation 6), as
    /// a phone writes it.
    fn rotated_jpeg() -> Vec<u8> {
        let mut plain = Vec::new();
        image::RgbImage::from_pixel(4, 2, image::Rgb([200, 30, 30]))
            .write_to(
                &mut std::io::Cursor::new(&mut plain),
                image::ImageFormat::Jpeg,
            )
            .expect("jpeg");
        let tiff: &[u8] = &[
            b'M', b'M', 0, 42, 0, 0, 0, 8, // header, IFD at 8
            0, 1, // one entry
            0x01, 0x12, 0, 3, 0, 0, 0, 1, 0, 6, 0, 0, // orientation = 6
            0, 0, 0, 0, // no next IFD
        ];
        let mut app1 = b"Exif\0\0".to_vec();
        app1.extend_from_slice(tiff);
        let len = u16::try_from(app1.len() + 2).expect("short");
        let mut out = plain[..2].to_vec();
        out.extend_from_slice(&[0xFF, 0xE1]);
        out.extend_from_slice(&len.to_be_bytes());
        out.extend_from_slice(&app1);
        out.extend_from_slice(&plain[2..]);
        out
    }

    /// A PNG of `width`×`height` for the bundled-picture tests.
    fn bundled_png(width: u32, height: u32) -> &'static [u8] {
        let mut png = Vec::new();
        image::RgbaImage::from_pixel(width, height, image::Rgba([10, 20, 30, 255]))
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .expect("png");
        Box::leak(png.into_boxed_slice())
    }

    /// For a picture that must not be queued again.
    fn not_again(_: Job) -> bool {
        panic!("the picture was queued again")
    }

    /// A second sign-in page in the same window takes the artwork already
    /// decoded, and the frames that ask while the worker still decodes it
    /// queue nothing more: one decode, one texture (GEL-498).
    #[test]
    fn a_bundled_picture_is_decoded_once_per_context() {
        let png = bundled_png(2, 2);
        let ctx = egui::Context::default();
        // The worker holds the job until the frames below asked.
        let held: Mutex<Vec<Job>> = Mutex::default();
        let hold = |job| {
            held.lock().push(job);
            false
        };
        for frame in 0..3 {
            assert!(
                bundled_on(&ctx, "decoded-once", png, hold).is_none(),
                "frame {frame} showed a picture still decoding"
            );
            assert!(bundled_loading(&ctx));
        }
        // Each job that ran would upload a texture of its own (the last
        // one replaces the others, so the count below cannot tell).
        let jobs = std::mem::take(&mut *held.lock());
        assert_eq!(jobs.len(), 1, "the picture was queued again while decoding");
        for job in jobs {
            job();
        }
        assert!(!bundled_loading(&ctx));
        let first = bundled_on(&ctx, "decoded-once", png, not_again).expect("decoded");
        let again = bundled_on(&ctx, "decoded-once", png, not_again).expect("kept");
        assert_eq!(first.id(), again.id());
        let textures = ctx
            .tex_manager()
            .read()
            .allocated()
            .filter(|(_, meta)| meta.name == "decoded-once")
            .count();
        assert_eq!(textures, 1);
    }

    /// Only a decode on the asking thread (no worker) shows in the frame
    /// that asked: a worker that finished before the frame looked again
    /// shows on the next one, so the first frame never waits for a decode
    /// (GEL-498).
    #[test]
    fn only_a_decode_without_a_worker_shows_in_the_asking_frame() {
        let png = bundled_png(2, 2);
        let ctx = egui::Context::default();
        let quick_worker = |job: Job| {
            job();
            false
        };
        assert!(bundled_on(&ctx, "quick-worker", png, quick_worker).is_none());
        assert!(bundled_on(&ctx, "quick-worker", png, not_again).is_some());
        let no_worker = |job: Job| {
            job();
            true
        };
        assert!(bundled_on(&ctx, "no-worker", png, no_worker).is_some());
    }

    /// A picture whose texture upload panics fails: it does not stay
    /// loading, which kept the app busy and the page without artwork for
    /// good, and the job does not take the worker down (GEL-498).
    #[test]
    fn a_picture_whose_upload_panics_fails_instead_of_loading_forever() {
        // Wider than the 2048 pixels egui assumes before a frame reports
        // the device's limit: its upload asserts that in a debug build.
        let wide = bundled_png(2049, 1);
        let probe = egui::Context::default();
        let image = decode(wide).expect("decodes");
        let upload = || probe.load_texture("probe", image, PHOTO);
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(upload)).is_err(),
            "the upload no longer panics: this test needs another way to make it panic"
        );
        let ctx = egui::Context::default();
        let worker = |job: Job| {
            job();
            false
        };
        assert!(bundled_on(&ctx, "too-wide", wide, worker).is_none());
        assert!(!bundled_loading(&ctx), "the picture stays loading");
        assert!(bundled_on(&ctx, "too-wide", wide, not_again).is_none());
    }

    #[test]
    fn a_rotated_photo_is_turned_upright() {
        let frames = decode_fitted(&rotated_jpeg(), &ANY);
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].0.resolution(), [2, 4]);
    }

    #[test]
    fn a_two_frame_gif_keeps_both_frames_and_delays() {
        let frames = decode_fitted(&two_frame_gif(), &ANY);
        assert_eq!(frames.len(), 2);
        assert!((frames[0].1 - 0.12).abs() < 1e-9);
        assert!((frames[1].1 - 0.3).abs() < 1e-9);
        assert_eq!(frames[0].0.resolution(), [4, 3]);
        assert_eq!(frames[0].0.pixels()[0], egui::Color32::from_rgb(255, 0, 0));
        assert_eq!(frames[1].0.pixels()[0], egui::Color32::from_rgb(0, 0, 255));
        // Two textures, played by their delays and looping.
        let ctx = egui::Context::default();
        let animation = Animation {
            frames: frames
                .into_iter()
                .enumerate()
                .map(|(i, (image, d))| (ctx.load_texture(format!("f{i}"), image, PHOTO), d))
                .collect(),
        };
        assert_eq!(animation.at(0.05).0.name(), "f0");
        assert_eq!(animation.at(0.2).0.name(), "f1");
        let (texture, left) = animation.at(0.42 + 0.05);
        assert_eq!(texture.name(), "f0");
        assert!((left - 0.07).abs() < 1e-6);
    }

    #[test]
    fn a_still_picture_is_one_frame() {
        let mut png = Vec::new();
        image::RgbaImage::from_pixel(2, 2, image::Rgba([1, 2, 3, 255]))
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .expect("png");
        assert_eq!(decode_fitted(&png, &ANY).len(), 1);
        assert!(decode_fitted(b"kein Bild", &ANY).is_empty());
    }

    pub(crate) fn png(width: u32, height: u32) -> Vec<u8> {
        let mut png = Vec::new();
        image::RgbaImage::from_pixel(width, height, image::Rgba([9, 8, 7, 255]))
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .expect("png");
        png
    }

    /// A server that answers `GET <path>` with the bytes for it, else 404.
    pub(crate) fn serve(files: Vec<(&'static str, Vec<u8>)>) -> String {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let origin = format!("http://{}", listener.local_addr().expect("addr"));
        let files = Arc::new(files);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let files = files.clone();
                std::thread::spawn(move || {
                    let mut reader = BufReader::new(stream.try_clone().expect("clone"));
                    let mut out = stream;
                    loop {
                        let mut line = String::new();
                        if reader.read_line(&mut line).unwrap_or(0) == 0 {
                            return;
                        }
                        let path = line.split_whitespace().nth(1).unwrap_or("").to_owned();
                        loop {
                            let mut header = String::new();
                            if reader.read_line(&mut header).unwrap_or(0) == 0 {
                                return;
                            }
                            if header.trim().is_empty() {
                                break;
                            }
                        }
                        let body = files.iter().find(|(p, _)| *p == path).map(|(_, b)| b);
                        let (status, body) = match body {
                            Some(b) => (200, b.as_slice()),
                            None => (404, &b"{}"[..]),
                        };
                        let head = format!(
                            "HTTP/1.1 {status} X\r\ncontent-length: {}\r\n\r\n",
                            body.len()
                        );
                        if out.write_all(head.as_bytes()).is_err() || out.write_all(body).is_err() {
                            return;
                        }
                    }
                });
            }
        });
        origin
    }

    /// Runs passes of `ctx` as a device with `max_side` textures until
    /// `done` holds for what `draw` returns.
    fn run_until<T>(
        ctx: &egui::Context,
        max_side: usize,
        mut draw: impl FnMut(&egui::Context) -> T,
        done: impl Fn(&T) -> bool,
    ) -> T {
        let mut settled = None;
        crate::app::testkit::eventually("the picture to settle", || {
            let mut out = None;
            let input = egui::RawInput {
                max_texture_side: Some(max_side),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| out = Some(draw(ui.ctx())));
            // No painter takes the uploads here.
            output.textures_delta.clear();
            let out = out.expect("drawn");
            let done = done(&out);
            settled = Some(out);
            done
        });
        settled.expect("drawn")
    }

    /// A row's avatar keeps the fine detail of a large one, its proportions
    /// and its transparent edge; a small one is kept as it is.
    #[test]
    fn a_row_avatar_is_small_and_sharp() {
        let mut stripes = ColorImage::filled([256, 512], egui::Color32::TRANSPARENT);
        for y in 0..512 {
            for x in 0..128 {
                let light = if x / 4 % 2 == 0 { 255 } else { 0 };
                stripes[(x, y)] = egui::Color32::from_gray(light);
            }
        }
        let small = row_sized(stripes);
        assert_eq!(small.resolution(), [128, 256]);
        let row: Vec<u8> = (8..56).map(|x| small[(x, 128)].r()).collect();
        let (low, high) = (row.iter().min().unwrap(), row.iter().max().unwrap());
        assert!(*low < 20 && *high > 235, "{row:?}");
        for colour in small.pixels() {
            let [r, g, b, a] = colour.to_array();
            assert!(r <= a && g <= a && b <= a, "{colour:?}");
        }
        let tiny = ColorImage::filled([40, 30], egui::Color32::GOLD);
        assert_eq!(row_sized(tiny.clone()), tiny);
    }

    /// A spoiler's stand-in keeps the colours and none of the shapes.
    #[test]
    fn a_blurred_picture_shows_no_shapes() {
        let mut stripes = ColorImage::filled([32, 32], egui::Color32::BLACK);
        for y in 0..32 {
            for x in (0..32).filter(|x| x / 3 % 2 == 0) {
                stripes[(x, y)] = egui::Color32::WHITE;
            }
        }
        let soft = blurred(&stripes);
        let row: Vec<u8> = (4..28).map(|x| soft[(x, 16)].r()).collect();
        let (low, high) = (row.iter().min().unwrap(), row.iter().max().unwrap());
        assert!(high - low < 40, "{row:?}");
        assert!((60..200).contains(low), "{row:?}");
    }

    #[test]
    fn a_picture_wider_than_the_device_takes_is_scaled_down() {
        let origin = serve(vec![("/wide.png", png(9000, 10))]);
        let images = Images::new(Client::new(&origin).expect("client"));
        let ctx = egui::Context::default();
        let full = run_until(
            &ctx,
            8192,
            |ctx| images.get(ctx, "/wide.png"),
            |s| !matches!(s, ImageState::Loading),
        );
        let texture = full.texture().expect("decoded");
        assert_eq!(texture.resolution(), [8192, 9]);
        // Inline it covers the chat's box at most, never more than it is.
        let inline = run_until(
            &ctx,
            8192,
            |ctx| images.shown(ctx, "/wide.png", Fit::Inline),
            |s| !matches!(s, ImageState::Loading),
        );
        assert_eq!(inline.texture().expect("decoded").resolution(), [8192, 9]);
        assert_eq!(fitted(9000, 10, &ANY), [9000, 10]);
        assert_eq!(
            fitted(
                20,
                10,
                &Limit {
                    max_side: 8192,
                    cover: Some([432, 240])
                }
            ),
            [20, 10]
        );
        assert_eq!(
            fitted(
                4000,
                3000,
                &Limit {
                    max_side: 8192,
                    cover: Some([432, 240])
                }
            ),
            [432, 324]
        );
    }

    #[test]
    fn pictures_not_drawn_make_room_for_new_ones() {
        // Three 1000×1000 pictures, 4 MB each, in a budget of two.
        let origin = serve(vec![
            ("/a.png", png(1000, 1000)),
            ("/b.png", png(1000, 1000)),
            ("/c.png", png(1000, 1000)),
        ]);
        let images = Images::new(Client::new(&origin).expect("client"));
        images.cache.lock().budget = 9_000_000;
        let ctx = egui::Context::default();
        let ready = |s: &Vec<ImageState>| s.iter().all(|s| matches!(s, ImageState::Ready(_)));
        run_until(&ctx, 2048, |ctx| vec![images.get(ctx, "/a.png")], ready);
        run_until(&ctx, 2048, |ctx| vec![images.get(ctx, "/b.png")], ready);
        // Only c is drawn now: a, the least recently drawn, goes.
        run_until(&ctx, 2048, |ctx| vec![images.get(ctx, "/c.png")], ready);
        for _ in 0..3 {
            run_until(&ctx, 2048, |ctx| images.get(ctx, "/c.png"), |_| true);
        }
        assert_eq!(images.held(), 8_000_000);
        assert!(ctx.tex_manager().read().num_allocated() <= 3);
        // A layout still knows a's size; drawing it brings it back.
        assert_eq!(
            images.natural(&ctx, "/a.png", Fit::Full),
            Some(egui::vec2(1000.0, 1000.0))
        );
        run_until(&ctx, 2048, |ctx| vec![images.get(ctx, "/a.png")], ready);
        assert_eq!(images.held(), 8_000_000);
    }

    /// GEL-1056: what is no longer on screen goes after some minutes, sooner
    /// while the window is away, and loads again when it is drawn; what the
    /// window last drew and small pictures stay.
    #[test]
    fn pictures_unseen_for_minutes_are_dropped() {
        let origin = serve(vec![
            ("/seen.png", png(400, 300)),
            ("/left.png", png(400, 300)),
            ("/left.gif", animated_gif(200, 200, 3)),
            ("/face.png", png(128, 128)),
        ]);
        let images = Images::new(Client::new(&origin).expect("client"));
        let ctx = egui::Context::default();
        let draw = |urls: &'static [&'static str]| {
            run_until(
                &ctx,
                2048,
                |ctx| urls.iter().map(|u| images.get(ctx, u)).collect::<Vec<_>>(),
                |s| s.iter().all(|s| matches!(s, ImageState::Ready(_))),
            );
        };
        let there = |url: &str| images.peek(url, Fit::Full).is_some();
        let all: &[&str] = &["/seen.png", "/left.png", "/left.gif", "/face.png"];
        draw(all);
        // An open window that nothing happens in draws for hours at most
        // once a minute: what it shows is not unseen.
        let start = Instant::now();
        assert_eq!(images.drop_unseen(&ctx, false, start + UNSEEN * 6), []);
        assert!(all.iter().all(|url| there(url)));

        images.cache.lock().looked = start;
        for _ in 0..3 {
            draw(&["/seen.png"]);
        }
        let short = start + UNSEEN_AWAY + LOOK_EVERY;
        assert_eq!(images.drop_unseen(&ctx, false, short), [], "a short look");
        let away = images.drop_unseen(&ctx, true, short + LOOK_EVERY);
        assert_eq!(away.len(), 4, "a still, 3 frames");
        assert!(there("/seen.png") && there("/face.png"));
        assert!(!there("/left.png") && !there("/left.gif"));
        assert_eq!(images.held(), (400 * 300 + 128 * 128) * 4);
        // Its box keeps its size, and drawing brings it back.
        assert_eq!(
            images.natural(&ctx, "/left.png", Fit::Full),
            Some(egui::vec2(400.0, 300.0))
        );
        draw(&["/left.png"]);
        for _ in 0..3 {
            draw(&["/seen.png"]);
        }
        let long = Instant::now() + UNSEEN + LOOK_EVERY;
        assert_eq!(images.drop_unseen(&ctx, false, long).len(), 1);
    }

    /// A picture that something else still holds is not handed out as free.
    #[test]
    fn a_dropped_picture_in_use_keeps_its_texture() {
        let origin = serve(vec![("/a.png", png(400, 300)), ("/b.png", png(4, 4))]);
        let images = Images::new(Client::new(&origin).expect("client"));
        let ctx = egui::Context::default();
        let ready = |s: &ImageState| matches!(s, ImageState::Ready(_));
        let used = run_until(&ctx, 2048, |ctx| images.get(ctx, "/a.png"), ready);
        for _ in 0..3 {
            run_until(&ctx, 2048, |ctx| images.get(ctx, "/b.png"), ready);
        }
        let long = Instant::now() + UNSEEN + LOOK_EVERY;
        assert_eq!(images.drop_unseen(&ctx, false, long), []);
        assert!(images.peek("/a.png", Fit::Full).is_none());
        let id = used.texture().expect("held").id();
        assert!(ctx.tex_manager().read().meta(id).is_some());
    }

    #[test]
    fn a_failed_picture_is_asked_for_again_later() {
        let origin = serve(vec![]);
        let images = Images::new(Client::new(&origin).expect("client"));
        let ctx = egui::Context::default();
        let failed = |s: &ImageState| matches!(s, ImageState::Failed);
        run_until(&ctx, 2048, |ctx| images.get(ctx, "/gone.png"), failed);
        // An idle app draws nothing by itself: the picture asks for the frame.
        let mut wait = Duration::MAX;
        for _ in 0..5 {
            let out = ctx.run_ui(Default::default(), |ui| {
                assert!(failed(&images.get(ui.ctx(), "/gone.png")));
            });
            wait = out.viewport_output[&ViewportId::ROOT].repaint_delay;
        }
        assert!(wait <= RETRY_FIRST, "{wait:?}");
        // Once its wait is over, the next draw asks again.
        if let Some(Entry {
            kind: Kind::Failed { at, .. },
            ..
        }) = images
            .cache
            .lock()
            .entries
            .get_mut(&("/gone.png".into(), Fit::Full))
        {
            *at -= RETRY_FIRST;
        }
        assert!(matches!(images.get(&ctx, "/gone.png"), ImageState::Loading));
        run_until(&ctx, 2048, |ctx| images.get(ctx, "/gone.png"), failed);
        assert_eq!(retry_after(2), RETRY_FIRST * 2);
        assert_eq!(retry_after(30), RETRY_MAX);
    }

    /// A server that refuses every connection while `away`, and counts the
    /// pictures asked for and the most asked for at once. None but
    /// `/there/…` exist.
    struct Flaky {
        away: std::sync::atomic::AtomicBool,
        asked: AtomicUsize,
        now: AtomicUsize,
        most: AtomicUsize,
    }

    fn flaky() -> (Arc<Flaky>, String) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let origin = format!("http://{}", listener.local_addr().expect("addr"));
        let server = Arc::new(Flaky {
            away: true.into(),
            asked: 0.into(),
            now: 0.into(),
            most: 0.into(),
        });
        let of = server.clone();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                if of.away.load(Ordering::SeqCst) {
                    continue;
                }
                let of = of.clone();
                std::thread::spawn(move || {
                    let mut head = [0; 4096];
                    let read = stream.read(&mut head).unwrap_or(0);
                    of.asked.fetch_add(1, Ordering::SeqCst);
                    let now = of.now.fetch_add(1, Ordering::SeqCst) + 1;
                    of.most.fetch_max(now, Ordering::SeqCst);
                    // Long enough for the others to come in as well.
                    std::thread::sleep(Duration::from_millis(30));
                    of.now.fetch_sub(1, Ordering::SeqCst);
                    let there = head[..read].starts_with(b"GET /there/");
                    let (status, body) = match there {
                        true => (200, png(4, 4)),
                        false => (404, b"{}".to_vec()),
                    };
                    let length = body.len();
                    let _ = write!(
                        stream,
                        "HTTP/1.1 {status} X\r\nconnection: close\r\ncontent-length: {length}\r\n\r\n"
                    );
                    let _ = stream.write_all(&body);
                });
            }
        });
        (server, origin)
    }

    /// GEL-1114: pictures an outage left out do not wait out their 30 s once
    /// the app is connected again, and come a few at a time.
    #[test]
    fn pictures_an_outage_left_out_come_back_with_the_connection() {
        let (server, origin) = flaky();
        let images = Images::new(Client::new(&origin).expect("client"));
        let ctx = egui::Context::default();
        let urls: Vec<_> = (0..20).map(|n| format!("/there/{n}.png")).collect();
        let draw = |ctx: &egui::Context| -> Vec<ImageState> {
            urls.iter().map(|url| images.get(ctx, url)).collect()
        };
        let failed = |all: &Vec<ImageState>| all.iter().all(|s| matches!(s, ImageState::Failed));
        run_until(&ctx, 2048, draw, failed);
        // Reachable again, but not connected yet: the wait goes on.
        server.away.store(false, Ordering::SeqCst);
        assert!(failed(&draw(&ctx)));

        images.connected(Some(Instant::now()));
        run_until(&ctx, 2048, draw, |all| {
            all.iter().all(|s| matches!(s, ImageState::Ready(_)))
        });
        assert_eq!(server.asked.load(Ordering::SeqCst), urls.len());
        assert!(server.most.load(Ordering::SeqCst) <= AFTER_OUTAGE);
    }

    /// One more try for each connection, however often the app draws, and
    /// none for a picture the server said it does not have.
    #[test]
    fn a_new_connection_asks_once_and_not_for_a_missing_picture() {
        let (server, origin) = flaky();
        let images = Images::new(Client::new(&origin).expect("client"));
        let ctx = egui::Context::default();
        let failed = |s: &ImageState| matches!(s, ImageState::Failed);
        let draw = |ctx: &egui::Context| images.get(ctx, "/gone.png");
        run_until(&ctx, 2048, draw, failed);
        // Connected, but this request finds nobody again.
        images.connected(Some(Instant::now()));
        assert!(matches!(draw(&ctx), ImageState::Loading));
        run_until(&ctx, 2048, draw, failed);
        assert!(failed(&draw(&ctx)));

        server.away.store(false, Ordering::SeqCst);
        images.connected(Some(Instant::now()));
        assert!(matches!(draw(&ctx), ImageState::Loading));
        run_until(&ctx, 2048, draw, failed);
        // The server answered: 404.
        images.connected(Some(Instant::now()));
        assert!(failed(&draw(&ctx)));
        assert_eq!(server.asked.load(Ordering::SeqCst), 1);
    }

    /// A PNG that says it is `width`×`height` and holds no pixels: enough
    /// for its size to be read.
    pub(crate) fn png_header(width: u32, height: u32) -> Vec<u8> {
        fn crc(bytes: &[u8]) -> u32 {
            let mut c = !0u32;
            for b in bytes {
                c ^= u32::from(*b);
                for _ in 0..8 {
                    c = if c & 1 == 1 {
                        0xEDB8_8320 ^ (c >> 1)
                    } else {
                        c >> 1
                    };
                }
            }
            !c
        }
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut chunk = |kind: &[u8], data: &[u8]| {
            out.extend((data.len() as u32).to_be_bytes());
            let mut body = kind.to_vec();
            body.extend(data);
            out.extend(&body);
            out.extend(crc(&body).to_be_bytes());
        };
        let mut ihdr = width.to_be_bytes().to_vec();
        ihdr.extend(height.to_be_bytes());
        ihdr.extend([8, 6, 0, 0, 0]);
        chunk(b"IHDR", &ihdr);
        chunk(b"IDAT", &[]);
        chunk(b"IEND", &[]);
        out
    }

    /// Bytes that can never show (too many pixels, no picture) are not
    /// fetched again by themselves, and a too large one says so.
    #[test]
    fn a_picture_that_can_never_show_is_not_asked_for_again() {
        let origin = serve(vec![
            ("/huge.png", png_header(8000, 8000)),
            ("/text.png", b"kein Bild".to_vec()),
        ]);
        let images = Images::new(Client::new(&origin).expect("client"));
        let ctx = egui::Context::default();
        let failed = |s: &ImageState| matches!(s, ImageState::Failed);
        for url in ["/huge.png", "/text.png"] {
            run_until(&ctx, 2048, |ctx| images.get(ctx, url), failed);
            if let Some(Entry {
                kind: Kind::Failed { at, .. },
                ..
            }) = images
                .cache
                .lock()
                .entries
                .get_mut(&(url.into(), Fit::Full))
            {
                *at -= RETRY_MAX;
            }
            assert!(failed(&images.get(&ctx, url)), "{url} asked for again");
        }
        assert!(images.too_large("/huge.png", Fit::Full));
        assert!(!images.too_large("/text.png", Fit::Full));
        // "Erneut laden" still asks.
        images.retry("/text.png");
        assert!(matches!(images.get(&ctx, "/text.png"), ImageState::Loading));
    }

    #[test]
    fn an_animation_over_its_cap_keeps_no_frames() {
        // Five 2000×2000 frames hold 80 MB.
        let frames = (0..5).map(|_| {
            let buffer = image::RgbaImage::new(2000, 2000);
            Ok(image::Frame::new(buffer))
        });
        let frames = image::Frames::new(Box::new(frames));
        assert!(matches!(
            decode_animation(frames, 2000, 2000, &ANY, ANIMATION_WORK),
            Frames::Capped
        ));
        // Scaled to fit, the same frames stay.
        let frames = image::Frames::new(Box::new(
            (0..5).map(|_| Ok(image::Frame::new(image::RgbaImage::new(2000, 2000)))),
        ));
        let small = Limit {
            max_side: 8192,
            cover: Some([432, 240]),
        };
        let Frames::Played(kept) = decode_animation(frames, 2000, 2000, &small, ANIMATION_WORK)
        else {
            panic!("the scaled frames do not play");
        };
        assert_eq!(kept.len(), 5);
        assert_eq!(kept[0].0.resolution(), [432, 432]);
        // Small once scaled, but more full-size frames than the decoder
        // may produce (here 5 × 16 MB over 64 MB).
        let frames = image::Frames::new(Box::new(
            (0..5).map(|_| Ok(image::Frame::new(image::RgbaImage::new(2000, 2000)))),
        ));
        assert!(matches!(
            decode_animation(frames, 2000, 2000, &small, 64 << 20),
            Frames::Capped
        ));
    }

    /// A looping GIF89a with a `width`×`height` canvas and `frames` frames
    /// of one pixel each (red, blue, red, …), 10 s each: the decoder
    /// still produces every frame at the canvas size.
    pub(crate) fn animated_gif(width: u16, height: u16, frames: usize) -> Vec<u8> {
        let mut b = b"GIF89a".to_vec();
        b.extend_from_slice(&width.to_le_bytes());
        b.extend_from_slice(&height.to_le_bytes());
        b.extend_from_slice(&[0xF1, 0, 0, 255, 0, 0, 0, 0, 255, 0, 0, 0, 0, 0, 0]);
        b.extend_from_slice(&[0x21, 0xFF, 0x0B]);
        b.extend_from_slice(b"NETSCAPE2.0");
        b.extend_from_slice(&[3, 1, 0, 0, 0]);
        for i in 0..frames {
            b.extend_from_slice(&[0x21, 0xF9, 4, 0, 0xE8, 0x03, 0, 0]);
            b.extend_from_slice(&[0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0]);
            b.extend_from_slice(&[2, 2, if i % 2 == 0 { 0x44 } else { 0x4C }, 1, 0]);
        }
        b.push(0x3B);
        b
    }

    /// An animation whose frames hold more than [`ANIMATION_MAX`] shows
    /// its first frame and says it is capped; one that fits plays.
    #[test]
    fn an_animation_too_large_to_play_shows_its_first_frame() {
        // Two 3000×3000 frames hold 72 MB.
        let origin = serve(vec![
            ("/large.gif", animated_gif(3000, 3000, 2)),
            ("/small.gif", animated_gif(1, 1, 2)),
        ]);
        let images = Images::new(Client::new(&origin).expect("client"));
        let ctx = egui::Context::default();
        let ready = |s: &ImageState| matches!(s, ImageState::Ready(_));
        let large = run_until(&ctx, 16384, |ctx| images.get(ctx, "/large.gif"), ready);
        assert_eq!(large.texture().expect("ready").resolution(), [3000, 3000]);
        assert!(images.capped("/large.gif", Fit::Full));
        run_until(&ctx, 16384, |ctx| images.get(ctx, "/small.gif"), ready);
        assert!(!images.capped("/small.gif", Fit::Full));
    }

    /// A GIF of one frame is a still picture, however large: over the
    /// cap of an animation it shows whole and is not marked capped.
    #[test]
    fn a_large_still_gif_is_not_a_capped_animation() {
        // One 5000×4000 frame holds 80 MB, over what an animation may hold.
        let decoded = decode_checked(&animated_gif(5000, 4000, 1), &ANY).expect("decodes");
        assert!(!decoded.capped);
        assert_eq!(decoded.frames.len(), 1);
        assert_eq!(decoded.frames[0].0.resolution(), [5000, 4000]);
        // With a second frame the same picture is a capped animation.
        let decoded = decode_checked(&animated_gif(5000, 4000, 2), &ANY).expect("decodes");
        assert!(decoded.capped);
        assert_eq!(decoded.frames.len(), 1);
    }

    #[test]
    fn text_decodes_like_the_web() {
        assert_eq!(decode_text("Grüße".as_bytes()), "Grüße");
        assert_eq!(decode_text(&[0xef, 0xbb, 0xbf, b'a']), "a");
        assert_eq!(decode_text(&[0xff, 0xfe, b'h', 0, b'i', 0]), "hi");
        // Windows-1252: "Größe €".
        assert_eq!(
            decode_text(&[0x47, 0x72, 0xf6, 0xdf, 0x65, 0x20, 0x80]),
            "Größe €"
        );
    }

    /// Where the last frame shows the picture of `url` (or any texture of
    /// that name), if it does.
    pub(crate) fn pictured<S>(h: &egui_kittest::Harness<'_, S>, url: &str) -> Option<egui::Rect> {
        let textures = h.ctx.tex_manager();
        let textures = textures.read();
        h.output().shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Rect(r) => {
                let name = &textures.meta(r.brush.as_ref()?.fill_texture_id)?.name;
                name.starts_with(url).then_some(r.rect)
            }
            _ => None,
        })
    }

    /// Where `draw` shows the picture that the server has at `url`.
    pub(crate) fn drawn_picture(
        url: &'static str,
        mut draw: impl FnMut(&mut egui::Ui, &Images),
    ) -> egui::Rect {
        let origin = serve(vec![(url, png(60, 20))]);
        let images = Images::new(Client::new(&origin).expect("client"));
        let mut h = egui_kittest::Harness::builder()
            .with_size(egui::vec2(600.0, 500.0))
            .build_ui(|ui| {
                crate::fonts::install(ui.ctx());
                crate::theme::ensure(ui.ctx());
                draw(ui, &images);
            });
        let mut at = None;
        crate::app::testkit::eventually(url, || {
            h.step();
            at = pictured(&h, url);
            at.is_some()
        });
        at.expect("the picture")
    }
}
