//! "Andere Programme leiser stellen, wenn jemand spricht" (GEL-263): other
//! programs' volumes go down while a voice is heard and come back exactly.
//!
//! A volume only ever takes values on a ladder: the original lowered by whole
//! decibels ([`gain`]). That is how a volume found in the system is told
//! apart: on the ladder it is this module's, anywhere else the person moved
//! it meanwhile, and theirs stays. So the originals are written to a file
//! once, before the first change, and whoever reads that file later, after a
//! crash or when a program was closed while lowered (Windows and WirePlumber
//! keep a program's last volume and give it back), can undo the lowering.
//!
//! One thread owns the system's volumes ([`start`]); the call only says what
//! it wants ([`Wanted`]).

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

/// The most a volume goes down, in dB ([`crate::logic::DuckingStrength`]).
const MOST: u8 = 18;
/// Down by [`DOWN`] dB every [`DOWN_EVERY`], up by one every [`UP_EVERY`].
const DOWN: u8 = 3;
const DOWN_EVERY: Duration = Duration::from_millis(10);
const UP_EVERY: Duration = Duration::from_millis(50);
/// Nobody has to speak this long before the volumes come back.
const PAUSE: Duration = Duration::from_millis(500);
/// How often the programs are listed while lowered, and while only one that
/// was closed lowered is waited for.
const LOOK_EVERY: Duration = Duration::from_millis(500);
const WAIT_FOR_CLOSED: Duration = Duration::from_secs(5);
/// PipeWire's volumes arrive some time after they were set: how often to
/// look, and when to set one again.
const CONFIRM_EVERY: Duration = Duration::from_millis(20);
const SET_AGAIN: Duration = Duration::from_secs(1);
/// The end of the app waits this long for the volumes.
const CLOSE_WAIT: Duration = Duration::from_millis(500);

/// What the call wants of the other programs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Wanted {
    /// How far down they go, in dB; 0 brings them back after a pause.
    pub db: u8,
    /// No pause and no fade: the call ended, or nothing may be lowered.
    pub at_once: bool,
    /// The program whose sound goes into the own Live, as the sound's
    /// choices name it: it keeps its volume.
    pub spared: Option<String>,
}

impl Wanted {
    /// Every volume as it was: no call, or nobody is heard.
    pub(crate) const NOTHING: Self = Self {
        db: 0,
        at_once: true,
        spared: None,
    };
}

/// One program's sound as the system plays it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Stream {
    pub id: String,
    /// The program, then the other names a Live's sound can choose it by.
    pub apps: Vec<String>,
    /// What the system keeps the volume under for the next stream. Programs
    /// on one binary may differ in it, and different programs share it.
    pub kept_as: String,
    /// Linear, per channel.
    pub volumes: Vec<f32>,
}

impl Stream {
    fn is_spared(&self, wanted: &Wanted) -> bool {
        let spared = wanted.spared.as_ref();
        spared.is_some_and(|spared| self.apps.contains(spared))
    }
}

/// The system's volumes per program, without this app's own.
pub(crate) trait Programs {
    /// `None`: the system does not say.
    fn list(&mut self) -> Option<Vec<Stream>>;
    fn volumes(&mut self, stream: &str) -> Option<Vec<f32>>;
    /// Whether the system took it. A stream that is gone may still take it,
    /// for the program's next one.
    fn set(&mut self, stream: &str, volumes: &[f32]) -> bool;
    /// Nothing to do for a while: what is held open may go.
    fn rest(&mut self) {}
}

/// An original volume, as the file has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Original {
    /// Of [`Stream::kept_as`] only a [`fingerprint`]: it may be a path or
    /// the title of what plays.
    kept_as: u64,
    volumes: Vec<f32>,
}

/// FNV-1a: the same in every version of the app, as the file outlives it.
fn fingerprint(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// The gain `db` decibels down.
fn gain(db: u8) -> f32 {
    10f32.powf(-f32::from(db) / 20.0)
}

impl Original {
    /// This original `db` down, for a stream of `channels`. A program may
    /// come back with other channels; that has an answer only where all of
    /// them were equally loud.
    fn lowered(&self, db: u8, channels: usize) -> Option<Vec<f32>> {
        let volumes = if channels == self.volumes.len() {
            self.volumes.clone()
        } else {
            let first = *self.volumes.first()?;
            if self.volumes.iter().any(|v| *v != first) {
                return None;
            }
            vec![first; channels]
        };
        Some(if db == 0 {
            volumes
        } else {
            volumes.iter().map(|v| v * gain(db)).collect()
        })
    }

    /// Whether `volumes` are this original `db` down. The system may store
    /// them as text with six decimals.
    fn is_at(&self, db: u8, volumes: &[f32]) -> bool {
        self.lowered(db, volumes.len()).is_some_and(|expected| {
            expected
                .iter()
                .zip(volumes)
                .all(|(e, v)| (e - v).abs() <= e * 5e-4 + 2e-6)
        })
    }
}

/// A stream this module changes, or is about to.
struct Held {
    stream: Stream,
    original: Original,
    /// The step last read back, and those set since that may still arrive,
    /// in their order.
    confirmed: u8,
    on_the_way: Vec<u8>,
    set_at: Instant,
}

impl Held {
    fn is_original(&self) -> bool {
        self.confirmed == 0 && self.on_the_way.is_empty()
    }

    /// The step last set.
    fn set(&self) -> u8 {
        *self.on_the_way.last().unwrap_or(&self.confirmed)
    }

    /// Takes in what the system says the volume is; false when that is
    /// neither the last step read nor one on its way: the person moved it.
    fn is_ours(&mut self, now: Instant, volumes: &[f32]) -> bool {
        let at = |db: &u8| self.original.is_at(*db, volumes);
        if at(&self.confirmed) {
            // After a fade that turned round, this may be the step from
            // before it or the same one set again. Time tells.
            if self.set() == self.confirmed && now - self.set_at >= SET_AGAIN {
                self.on_the_way.clear();
            }
            return true;
        }
        let Some(arrived) = self.on_the_way.iter().position(at) else {
            return false;
        };
        self.confirmed = self.on_the_way[arrived];
        self.on_the_way.drain(..=arrived);
        true
    }
}

/// The lowering: what is lowered, how far, and what is still to be undone.
pub(crate) struct Lowering<P> {
    programs: P,
    file: PathBuf,
    /// What the file holds.
    saved: Vec<Original>,
    held: Vec<Held>,
    /// Originals of programs closed while lowered, or of the last run.
    owed: Vec<Original>,
    /// Streams the person moved while lowered: not touched again before
    /// everything is back.
    left_alone: Vec<String>,
    /// Where the fade is, in dB down, and since when.
    level: u8,
    moved_at: Instant,
    /// The last strength asked for, and when speech paused.
    strength: u8,
    quiet_since: Option<Instant>,
    looked_at: Option<Instant>,
    /// The streams of the last look; `None` before the first one.
    seen: Option<Vec<String>>,
}

impl<P: Programs> Lowering<P> {
    /// Starts with what the last run left in `file`: after a crash its
    /// programs are still lowered.
    pub(crate) fn new(programs: P, file: PathBuf, now: Instant) -> Self {
        let saved = read(&file);
        Self {
            programs,
            file,
            owed: saved.clone(),
            saved,
            held: Vec::new(),
            left_alone: Vec::new(),
            level: 0,
            moved_at: now,
            strength: 0,
            quiet_since: None,
            looked_at: None,
            seen: None,
        }
    }

    /// Goes on towards `wanted`. Returns when to call again, or `None` once
    /// there is nothing to do until something else is wanted.
    pub(crate) fn step(&mut self, now: Instant, wanted: &Wanted) -> Option<Duration> {
        let target = self.target(now, wanted);
        if self.is_done(target) {
            return None;
        }
        self.read_back(now);
        let look_every = if target == 0 && self.level == 0 {
            WAIT_FOR_CLOSED
        } else {
            LOOK_EVERY
        };
        // The first word: who plays now, not at the last look.
        let begins = target > 0 && self.level == 0 && self.held.is_empty();
        if begins || self.looked_at.is_none_or(|at| now - at >= look_every) {
            self.looked_at = Some(now);
            self.look(now, wanted, target);
        }
        self.fade(now, target, wanted.at_once);
        // Nothing changes before its original is in the file.
        if !self.save() {
            self.held.retain(|h| !h.is_original());
        }
        self.apply(now, wanted);
        self.read_back(now);
        let lowers = self.level > 0;
        self.held
            .retain(|h| !h.is_original() || (lowers && !h.stream.is_spared(wanted)));
        self.save();
        if self.is_back() {
            self.left_alone.clear();
        }
        if self.is_done(target) {
            self.looked_at = None;
            self.programs.rest();
            return None;
        }
        Some(self.next(now, target))
    }

    fn is_done(&self, target: u8) -> bool {
        target == 0 && self.is_back() && self.owed.is_empty()
    }

    /// How far down now: as asked while someone speaks, and still for
    /// [`PAUSE`] after.
    fn target(&mut self, now: Instant, wanted: &Wanted) -> u8 {
        if wanted.db > 0 {
            self.strength = wanted.db.min(MOST);
            self.quiet_since = None;
        } else {
            let since = *self.quiet_since.get_or_insert(now);
            if wanted.at_once || now - since >= PAUSE {
                self.strength = 0;
            }
        }
        self.strength
    }

    /// Reads where the held volumes are, and lets go of those the person
    /// moved.
    fn read_back(&mut self, now: Instant) {
        let Self {
            programs,
            held,
            left_alone,
            ..
        } = self;
        held.retain_mut(|h| {
            // Gone: the next look finds out.
            let Some(volumes) = programs.volumes(&h.stream.id) else {
                return true;
            };
            let ours = h.is_ours(now, &volumes);
            if !ours {
                left_alone.push(h.stream.id.clone());
            }
            ours
        });
    }

    /// Lists the programs: which are gone, which came back lowered, which
    /// are new.
    fn look(&mut self, now: Instant, wanted: &Wanted, target: u8) {
        let Some(streams) = self.programs.list() else {
            self.seen = None;
            return;
        };
        let ids = streams.iter().map(|s| s.id.clone()).collect();
        let seen = self.seen.replace(ids);
        let gone = |id: &String| !streams.iter().any(|s| s.id == *id);
        self.left_alone.retain(|id| !gone(id));
        for held in self.held.extract_if(.., |h| gone(&h.stream.id)) {
            if held.is_original() {
                continue;
            }
            self.programs.set(&held.stream.id, &held.original.volumes);
            if !self.owed.contains(&held.original) {
                self.owed.push(held.original);
            }
        }
        // A stream starts at the volume the system kept: those a volume
        // owed explains, and those it does not. One that played before says
        // nothing about what is kept.
        let (mut known, mut strange) = (Vec::new(), Vec::new());
        for stream in streams {
            if self.left_alone.contains(&stream.id)
                || self.held.iter().any(|h| h.stream.id == stream.id)
            {
                continue;
            }
            let kept_as = fingerprint(&stream.kept_as);
            let played = seen.as_ref().is_some_and(|ids| ids.contains(&stream.id));
            let started = seen.is_some() && !played;
            let origin = if played {
                None
            } else {
                self.origin(kept_as, &stream.volumes)
            };
            if started {
                let explained = if origin.is_some() {
                    &mut known
                } else {
                    &mut strange
                };
                explained.push(kept_as);
            }
            let (original, at) = origin.unwrap_or_else(|| {
                let volumes = stream.volumes.clone();
                (Original { kept_as, volumes }, 0)
            });
            if at > 0 || started {
                self.owed.retain(|o| *o != original);
            }
            let audible = stream.volumes.iter().any(|v| *v > 0.0);
            if at > 0 || (target > 0 && audible && !stream.is_spared(wanted)) {
                self.held.push(Held {
                    stream,
                    original,
                    confirmed: at,
                    on_the_way: Vec::new(),
                    set_at: now,
                });
            }
        }
        // The system keeps another volume by now, the person's or that of
        // another stream it keeps under the same name.
        self.owed
            .retain(|o| known.contains(&o.kept_as) || !strange.contains(&o.kept_as));
    }

    /// The original a new stream's volume comes from, and how far down it
    /// is: the last volume kept under its name, which this module had
    /// lowered.
    fn origin(&self, kept_as: u64, volumes: &[f32]) -> Option<(Original, u8)> {
        let held = self.held.iter().map(|h| &h.original);
        let candidates: Vec<&Original> = self
            .owed
            .iter()
            .chain(held)
            .filter(|o| o.kept_as == kept_as)
            .collect();
        (1..=MOST).chain([0]).find_map(|db| {
            let original = candidates.iter().find(|o| o.is_at(db, volumes))?;
            Some(((*original).clone(), db))
        })
    }

    fn fade(&mut self, now: Instant, target: u8, at_once: bool) {
        let passed = now.saturating_duration_since(self.moved_at);
        let level = if at_once && target == 0 {
            0
        } else if target > self.level && (self.level == 0 || passed >= DOWN_EVERY) {
            (self.level + DOWN).min(target)
        } else if target < self.level && passed >= UP_EVERY {
            self.level - 1
        } else {
            return;
        };
        self.level = level;
        self.moved_at = now;
    }

    /// Sets every held volume to where it belongs.
    fn apply(&mut self, now: Instant, wanted: &Wanted) {
        for h in &mut self.held {
            let db = if h.stream.is_spared(wanted) {
                0
            } else {
                self.level
            };
            let late = !h.on_the_way.is_empty() && now - h.set_at >= SET_AGAIN;
            if h.set() == db && !late {
                continue;
            }
            let Some(volumes) = h.original.lowered(db, h.stream.volumes.len()) else {
                continue;
            };
            if self.programs.set(&h.stream.id, &volumes) {
                if late {
                    h.on_the_way.clear();
                }
                h.on_the_way.push(db);
                h.set_at = now;
            } else {
                // Gone, or changed under this: look who is there.
                self.looked_at = None;
            }
        }
    }

    /// Writes what is to be undone, if it changed; whether the file has it.
    fn save(&mut self) -> bool {
        let mut originals = self.owed.clone();
        for h in &self.held {
            if !originals.contains(&h.original) {
                originals.push(h.original.clone());
            }
        }
        if originals == self.saved {
            return true;
        }
        match write(&self.file, &originals) {
            Ok(()) => {
                self.saved = originals;
                true
            }
            Err(e) => {
                tracing::debug!("other programs' volumes are not lowered: {e}");
                false
            }
        }
    }

    /// How long until the next step.
    fn next(&self, now: Instant, target: u8) -> Duration {
        let mut next = LOOK_EVERY;
        if target > self.level {
            next = next.min(DOWN_EVERY);
        } else if target < self.level {
            next = next.min(UP_EVERY);
        } else if self.held.is_empty() && target == 0 {
            next = WAIT_FOR_CLOSED;
        }
        if self.held.iter().any(|h| !h.on_the_way.is_empty()) {
            next = next.min(CONFIRM_EVERY);
        }
        if target > 0
            && let Some(since) = self.quiet_since
        {
            next = next.min((since + PAUSE).saturating_duration_since(now));
        }
        next
    }

    /// Whether every volume that can be set is back.
    fn is_back(&self) -> bool {
        self.held.is_empty() && self.level == 0
    }
}

/// The originals the last run left; none where there is no file, or nothing
/// of this app's in it.
fn read(file: &Path) -> Vec<Original> {
    let Ok(bytes) = std::fs::read(file) else {
        return Vec::new();
    };
    let mut originals: Vec<Original> = serde_json::from_slice(&bytes).unwrap_or_else(|_| {
        tracing::warn!("the file of other programs' volumes cannot be read");
        let _ = std::fs::remove_file(file);
        Vec::new()
    });
    originals.retain(|o| {
        let sound = |v: &f32| v.is_finite() && *v >= 0.0;
        !o.volumes.is_empty() && o.volumes.iter().all(sound)
    });
    originals
}

/// Writes whole or not at all, for this user only; nothing to undo is no
/// file.
fn write(file: &Path, originals: &[Original]) -> std::io::Result<()> {
    if originals.is_empty() {
        return match std::fs::remove_file(file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let partial = file.with_extension("partial");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut out = options.open(&partial)?;
    out.write_all(&serde_json::to_vec(originals)?)?;
    out.sync_all()?;
    std::fs::rename(&partial, file)
}

enum Message {
    Want(Wanted),
    /// The app ends: everything back, then the answer.
    Close(mpsc::Sender<()>),
}

/// The thread that owns the other programs' volumes. One per process, as
/// the volumes are.
static THREAD: OnceLock<Mutex<mpsc::Sender<Message>>> = OnceLock::new();

/// Undoes what a crashed run left lowered and, from then on, lowers for the
/// call. `file` keeps the originals meanwhile. For the app's start, once it
/// is the only one running.
#[cfg(feature = "media")]
pub fn start(file: PathBuf) {
    let (sender, messages) = mpsc::channel();
    let thread = std::thread::Builder::new()
        .name("gelabber-programs".into())
        .spawn(move || {
            run(
                Lowering::new(native::Native::default(), file, Instant::now()),
                &messages,
            )
        });
    match thread {
        Ok(_) => drop(THREAD.set(Mutex::new(sender))),
        Err(e) => tracing::warn!("other programs' volumes: no thread ({e})"),
    }
}

fn send(message: Message) -> bool {
    let sender = THREAD.get().and_then(|sender| sender.lock().ok());
    sender.is_some_and(|sender| sender.send(message).is_ok())
}

/// What the call wants now; nothing happens where [`start`] did not run
/// (tests, tools).
pub(crate) fn want(wanted: Wanted) {
    send(Message::Want(wanted));
}

/// The app ends: gives the volumes back before it does.
pub fn close() {
    let (back, answer) = mpsc::channel();
    if send(Message::Close(back)) {
        let _ = answer.recv_timeout(CLOSE_WAIT);
    }
}

fn run<P: Programs>(mut lowering: Lowering<P>, messages: &mpsc::Receiver<Message>) {
    let mut wanted = Wanted::NOTHING;
    let mut closing: Option<(mpsc::Sender<()>, Instant)> = None;
    loop {
        let now = Instant::now();
        let wait = lowering.step(now, &wanted);
        if let Some((back, until)) = &closing
            && (lowering.is_back() || now >= *until)
        {
            let _ = back.send(());
            return;
        }
        let message = match wait {
            Some(wait) => messages.recv_timeout(wait),
            None => messages.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match message {
            Ok(Message::Want(next)) if closing.is_none() => wanted = next,
            Ok(Message::Close(back)) => {
                wanted = Wanted::NOTHING;
                closing = Some((back, Instant::now() + CLOSE_WAIT));
            }
            Ok(Message::Want(_)) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

#[cfg(feature = "media")]
mod native {
    use super::{Programs, Stream};
    use gelabber_media_core::ProgramVolumes;

    /// The system's volumes through the media core, opened when needed.
    #[derive(Default)]
    pub struct Native(Option<ProgramVolumes>);

    impl Programs for Native {
        fn list(&mut self) -> Option<Vec<Stream>> {
            if self.0.is_none() {
                self.0 = ProgramVolumes::open()
                    .inspect_err(|e| tracing::debug!("other programs' volumes: {e}"))
                    .ok();
            }
            let listed = self.0.as_ref()?.list();
            match listed {
                Ok(streams) => Some(
                    streams
                        .into_iter()
                        .map(|s| Stream {
                            id: s.id,
                            apps: s.apps,
                            kept_as: s.kept_as,
                            volumes: s.volumes,
                        })
                        .collect(),
                ),
                Err(e) => {
                    // The sound server went away: a new one next time.
                    tracing::debug!("other programs' volumes: {e}");
                    self.0 = None;
                    None
                }
            }
        }

        fn volumes(&mut self, stream: &str) -> Option<Vec<f32>> {
            self.0.as_ref()?.volumes(stream)
        }

        fn set(&mut self, stream: &str, volumes: &[f32]) -> bool {
            self.0.as_ref().is_some_and(|p| p.set(stream, volumes))
        }

        fn rest(&mut self) {
            self.0 = None;
        }
    }
}

#[cfg(test)]
mod tests;
