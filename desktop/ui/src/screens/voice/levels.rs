//! Playback levels per person, kept on this device and apart for each own
//! account (web voice/accountLevels.ts): their voice (volume.rs) and their
//! Live (live_sound.rs).

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use egui::Id;
use gelabber_call::Call;
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::platform::paths;

/// `SAVE_DELAY_MS`: a slider drag is written once it rests.
const SAVE_DELAY: Duration = Duration::from_millis(400);

/// One kind of level. A person at the default is left out of the file.
pub trait Kept: Copy + Default + PartialEq + Send + Sync + 'static {
    /// By own account, then by person.
    const FILE: &'static str;
    /// From a saved entry; what it cannot read is the default.
    fn read(entry: &Map<String, Value>) -> Self;
    fn entry(&self) -> Value;
    /// Hands everyone's level to the call.
    fn apply(call: &Call, levels: HashMap<Uuid, Self>);
}

/// The levels of the signed-in account.
#[derive(Clone)]
struct Store<L> {
    account: Option<Uuid>,
    levels: HashMap<Uuid, L>,
    save_at: Option<Instant>,
}

impl<L> Default for Store<L> {
    fn default() -> Self {
        Self {
            account: None,
            levels: HashMap::new(),
            save_at: None,
        }
    }
}

fn store_id<L: Kept>() -> Id {
    Id::unique(("gelabber-levels", L::FILE))
}

fn with_store<L: Kept, R>(ctx: &egui::Context, f: impl FnOnce(&mut Store<L>) -> R) -> R {
    ctx.data_mut(|d| f(d.get_temp_mut_or_default::<Store<L>>(store_id::<L>())))
}

pub fn level<L: Kept>(ctx: &egui::Context, user: Uuid) -> L {
    ctx.data(|d| {
        d.get_temp::<Store<L>>(store_id::<L>())
            .and_then(|s| s.levels.get(&user).copied())
    })
    .unwrap_or_default()
}

/// Keeps `level` for the account and hands it to the call.
pub fn set<L: Kept>(ctx: &egui::Context, call: &Call, user: Uuid, level: L) {
    let levels = with_store::<L, _>(ctx, |s| {
        if level == L::default() {
            s.levels.remove(&user);
        } else {
            s.levels.insert(user, level);
        }
        s.save_at = Some(Instant::now() + SAVE_DELAY);
        let mut levels = s.levels.clone();
        levels.insert(user, level);
        levels
    });
    ctx.request_repaint_after(SAVE_DELAY);
    L::apply(call, levels);
}

/// Once per frame: the account's kept levels reach the call when someone
/// signs in, and a change is written once it rests.
pub fn sync<L: Kept>(ctx: &egui::Context, call: &Call, account: Option<Uuid>) {
    let (switched, write) = with_store::<L, _>(ctx, |s| {
        let due = s
            .save_at
            .is_some_and(|at| at <= Instant::now() || s.account != account);
        let write = due.then(|| (s.account, s.levels.clone()));
        if due {
            s.save_at = None;
        }
        let switched = s.account != account;
        if switched {
            s.account = account;
            s.levels = account.map(load).unwrap_or_default();
        }
        (switched.then(|| s.levels.clone()), write)
    });
    if let Some((Some(owner), levels)) = write {
        save(owner, levels);
    }
    if let Some(levels) = switched {
        L::apply(call, levels);
    }
}

fn load<L: Kept>(account: Uuid) -> HashMap<Uuid, L> {
    let file = paths::file(L::FILE);
    let file = file.map(|path| paths::read_or_set_aside::<Map<String, Value>>(&path));
    let saved = file.and_then(|mut all| all.remove(&account.to_string()));
    parse(&saved.unwrap_or_default())
}

pub(super) fn parse<L: Kept>(saved: &Value) -> HashMap<Uuid, L> {
    let Some(entries) = saved.as_object() else {
        return HashMap::new();
    };
    entries
        .iter()
        .filter_map(|(id, v)| {
            let user = Uuid::parse_str(id).ok()?;
            let level = L::read(v.as_object()?);
            (level != L::default()).then_some((user, level))
        })
        .collect()
}

/// A saved volume up to `max`, 100 % where there is none.
pub(super) fn saved_volume(entry: &Map<String, Value>, max: f64) -> f64 {
    entry
        .get("volume")
        .and_then(Value::as_f64)
        .filter(|x| x.is_finite())
        .unwrap_or(1.0)
        .clamp(0.0, max)
}

/// Whether the saved `key` is `true`.
pub(super) fn saved_flag(entry: &Map<String, Value>, key: &str) -> bool {
    entry.get(key).and_then(Value::as_bool) == Some(true)
}

/// Each whole file as this process last queued it, so that a queued write of
/// one account never drops another's.
static WRITTEN: parking_lot::Mutex<Vec<(PathBuf, Map<String, Value>)>> =
    parking_lot::Mutex::new(Vec::new());

fn save<L: Kept>(account: Uuid, levels: HashMap<Uuid, L>) {
    let Some(path) = paths::file(L::FILE) else {
        return;
    };
    let mut written = WRITTEN.lock();
    let at = written.iter().position(|(file, _)| *file == path);
    let at = at.unwrap_or_else(|| {
        written.push((path.clone(), paths::read_or_set_aside(&path)));
        written.len() - 1
    });
    let all = &mut written[at].1;
    let entries: Map<String, Value> = levels
        .iter()
        .map(|(u, l)| (u.to_string(), l.entry()))
        .collect();
    if entries.is_empty() {
        all.remove(&account.to_string());
    } else {
        all.insert(account.to_string(), Value::Object(entries));
    }
    let text = serde_json::to_vec_pretty(&Value::Object(all.clone())).unwrap_or_default();
    // Off the UI thread and in order; a failed write only loses the levels on restart.
    paths::write_latest(path, text, false);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screens::voice::volume::Level;

    #[test]
    fn a_damaged_file_is_kept_beside_the_new_one() {
        let config = paths::testing::TempConfig::new("levels-damaged");
        let name = Level::FILE;
        std::fs::write(config.dir.join(name), "{halb").unwrap();
        save(
            Uuid::from_u128(1),
            HashMap::from([(Uuid::from_u128(2), Level::default())]),
        );
        while !paths::flush(Duration::from_secs(1)) {}
        let aside = config.dir.join(format!("{name}.unreadable"));
        assert_eq!(std::fs::read_to_string(aside).unwrap(), "{halb");
    }
}
