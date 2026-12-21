//! The first picture of a video before anyone plays it (GEL-271): from the
//! start of the file, which a range request fetches, decoded small on a
//! worker. Only the rows on screen ask, so only their videos load; the
//! newest asks go first.

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::{Arc, Weak, mpsc};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use uuid::Uuid;

use crate::pictures::{self, Decoded, VideoDecoders};
use crate::video::{Poster, Unplayable};
use crate::video_file::{OpenError, Partial, VideoTrack};

/// The most of a video's start fetched for its first picture.
pub(crate) const POSTER_BYTES: u64 = 2 * 1024 * 1024;
/// A poster fits a row's box of 420 x 236 at twice the pixels.
const POSTER_SIZE: (u32, u32) = (840, 472);
/// So many posters stay in memory; the one asked for longest ago goes.
const KEPT: usize = 24;
/// So many posters load at once.
const WORKERS: usize = 2;
/// A poster that failed to load is tried again when asked after this.
const RETRY_AFTER: Duration = Duration::from_secs(60);
/// So many units are decoded at most for the first picture.
const UNITS: usize = 60;
/// A decoder with a thread of its own (GStreamer) may hand the first
/// picture out after the last unit went in.
const LAST_PICTURE: Duration = Duration::from_secs(1);

/// Gets at most this many bytes of the start of a video, and how long the
/// whole file is; the error is for the log.
pub(crate) type FetchStart = Box<dyn FnOnce(u64) -> Result<(Vec<u8>, u64), String> + Send>;

struct Entry {
    poster: Poster,
    /// When it was last asked for, as a running count.
    asked: u64,
    /// When loading it failed.
    failed: Option<Instant>,
}

#[derive(Default)]
struct State {
    entries: HashMap<Uuid, Entry>,
    /// Waiting to load, the newest last.
    queue: Vec<(Uuid, FetchStart)>,
    workers: usize,
    asks: u64,
}

struct Shared {
    state: Mutex<State>,
    decoders: Mutex<Arc<dyn VideoDecoders>>,
    repaint: Box<dyn Fn() + Send + Sync>,
}

#[derive(Clone)]
pub(crate) struct Posters(Arc<Shared>);

impl Posters {
    pub(crate) fn new(
        decoders: Arc<dyn VideoDecoders>,
        repaint: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        Self(Arc::new(Shared {
            state: Mutex::default(),
            decoders: Mutex::new(decoders),
            repaint: Box::new(repaint),
        }))
    }

    #[cfg(feature = "testing")]
    pub(crate) fn set_decoders(&self, decoders: Arc<dyn VideoDecoders>) {
        *self.0.decoders.lock() = decoders;
    }

    /// The poster of `id`; one not there yet starts to load with `fetch`.
    pub(crate) fn get(&self, id: Uuid, fetch: impl FnOnce() -> FetchStart) -> Poster {
        if !self.0.decoders.lock().available() {
            return Poster::Unplayable(Unplayable::NoMediaCore);
        }
        let mut state = self.0.state.lock();
        state.asks += 1;
        let asked = state.asks;
        if let Some(entry) = state.entries.get_mut(&id) {
            entry.asked = asked;
            if !entry.failed.is_some_and(|at| at.elapsed() >= RETRY_AFTER) {
                return entry.poster.clone();
            }
        }
        state.entries.insert(
            id,
            Entry {
                poster: Poster::Loading,
                asked,
                failed: None,
            },
        );
        state.queue.push((id, fetch()));
        if state.workers < WORKERS {
            state.workers += 1;
            let shared = Arc::downgrade(&self.0);
            std::thread::spawn(move || work(&shared));
        }
        Poster::Loading
    }
}

/// Loads the newest poster asked for until none waits.
fn work(shared: &Weak<Shared>) {
    loop {
        let Some(shared) = shared.upgrade() else {
            return;
        };
        let Some((id, fetch)) = ({
            let mut state = shared.state.lock();
            let next = state.queue.pop();
            if next.is_none() {
                state.workers -= 1;
            }
            next
        }) else {
            return;
        };
        let decoders = shared.decoders.lock().clone();
        let (poster, failed) = match fetch(POSTER_BYTES) {
            Ok((start, length)) => (first_picture(start, length, &*decoders), None),
            Err(error) => {
                tracing::info!("no poster for {id}: {error}");
                (Poster::Plain, Some(Instant::now()))
            }
        };
        let mut state = shared.state.lock();
        if let Some(entry) = state.entries.get_mut(&id) {
            (entry.poster, entry.failed) = (poster, failed);
        }
        forget_oldest(&mut state);
        drop(state);
        (shared.repaint)();
    }
}

/// Lets go of the posters beyond the few kept, those asked for longest ago
/// first; none that is loading.
fn forget_oldest(state: &mut State) {
    let mut loaded: Vec<(u64, Uuid)> = state
        .entries
        .iter()
        .filter(|(_, entry)| !matches!(entry.poster, Poster::Loading))
        .map(|(id, entry)| (entry.asked, *id))
        .collect();
    let over = state.entries.len().saturating_sub(KEPT);
    loaded.sort_unstable();
    for (_, id) in loaded.into_iter().take(over) {
        state.entries.remove(&id);
    }
}

/// The first picture in the start of a video `length` bytes long: none
/// where the start holds none (its index at the end, say), and unplayable
/// where it is in a codec without a decoder here.
fn first_picture(start: Vec<u8>, length: u64, decoders: &dyn VideoDecoders) -> Poster {
    let source = Partial::new(Cursor::new(start), length);
    let mut track = match VideoTrack::open(Box::new(source)) {
        Ok(track) => track,
        Err(OpenError::Codec) => return Poster::Unplayable(Unplayable::Codec),
        Err(OpenError::NoVideo | OpenError::Damaged) => return Poster::Plain,
    };
    let (picture, pictures) = mpsc::channel();
    let sink = Box::new(move |decoded: Decoded| {
        let _ = picture.send(decoded.frame);
    });
    let Some(mut decoder) = decoders.make(track.codec(), POSTER_SIZE, sink) else {
        return Poster::Unplayable(Unplayable::Codec);
    };
    let mut first = None;
    for unit in std::iter::from_fn(|| track.next()).take(UNITS) {
        decoder.decode(&unit);
        first = pictures.try_recv().ok();
        if first.is_some() {
            break;
        }
    }
    let first = first.or_else(|| pictures.recv_timeout(LAST_PICTURE).ok());
    drop(decoder);
    match first {
        Some(mut frame) => {
            frame.serial = pictures::next_serial();
            frame.rotation = (frame.rotation + track.rotation()) % 360;
            Poster::Picture {
                picture: Arc::new(frame),
                size: track.size(),
            }
        }
        None => Poster::Plain,
    }
}
