//! How often and how recently this account used each emoji on this
//! device (web/src/messages/emojiUsage.ts): inserted into a draft or given
//! as a reaction. The picker opens with the most used ones.

use std::collections::HashMap;
use std::path::PathBuf;

use egui::Id;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::screens::settings::prefs;

/// Per account, like `user-volumes.json`; not `settings.json`, which holds
/// device settings without an account.
pub(crate) const FILE: &str = "emoji-usage.json";
/// `HALF_LIFE_MS`: a use counts half after 30 days, so one use today beats
/// three two months ago.
pub const HALF_LIFE_MS: f64 = 2_592_000_000.0;
/// `MAX_TRACKED`: how many emoji are kept per account.
pub const MAX_TRACKED: usize = 64;
/// `FREQUENT_MAX`: how many the picker's "Häufig verwendet" shows.
pub const FREQUENT_MAX: usize = 16;

/// `EmojiUse`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Use {
    Insert,
    Reaction,
}

/// Two scores that decay with one shared time; `at` is ms since the epoch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Entry {
    pub insert: f64,
    pub reaction: f64,
    pub at: i64,
}

/// By emoji.
pub type Usage = HashMap<String, Entry>;

/// What a score from `at` is worth at `now_ms`; a clock set back does not
/// grow it.
fn decay(at: i64, now_ms: i64) -> f64 {
    if now_ms > at {
        0.5_f64.powf((now_ms - at) as f64 / HALF_LIFE_MS)
    } else {
        1.0
    }
}

fn value(entry: &Entry, kind: Option<Use>, now_ms: i64) -> f64 {
    let score = match kind {
        None => entry.insert + entry.reaction,
        Some(Use::Insert) => entry.insert,
        Some(Use::Reaction) => entry.reaction,
    };
    score * decay(entry.at, now_ms)
}

/// `recordedUse`: one use of `emoji` at `now_ms`. Both scores decay, the
/// used one grows by 1, and only the MAX_TRACKED most used stay (the emoji
/// just used always among them).
pub fn recorded(usage: &mut Usage, emoji: &str, kind: Use, now_ms: i64) {
    let entry = usage.entry(emoji.to_owned()).or_insert(Entry {
        insert: 0.0,
        reaction: 0.0,
        at: now_ms,
    });
    let factor = decay(entry.at, now_ms);
    entry.insert *= factor;
    entry.reaction *= factor;
    match kind {
        Use::Insert => entry.insert += 1.0,
        Use::Reaction => entry.reaction += 1.0,
    }
    entry.at = entry.at.max(now_ms);
    if usage.len() > MAX_TRACKED {
        let used = usage.remove(emoji);
        let keep = rank(usage, None, MAX_TRACKED - 1, now_ms);
        usage.retain(|e, _| keep.contains(e));
        if let Some(used) = used {
            usage.insert(emoji.to_owned(), used);
        }
    }
}

/// `rankEmoji`: the emoji with a value above 0 for `kind` (`None`: insert
/// and reaction together), best first, at most `limit`. Ties go to the
/// later use, then to the emoji itself, so the order is always the same.
pub fn rank(usage: &Usage, kind: Option<Use>, limit: usize, now_ms: i64) -> Vec<String> {
    let mut items: Vec<(&String, i64, f64)> = usage
        .iter()
        .map(|(emoji, entry)| (emoji, entry.at, value(entry, kind, now_ms)))
        .filter(|(_, _, v)| *v > 0.0)
        .collect();
    items.sort_by(|a, b| {
        b.2.total_cmp(&a.2)
            .then(b.1.cmp(&a.1))
            .then_with(|| a.0.cmp(b.0))
    });
    items
        .into_iter()
        .take(limit)
        .map(|(emoji, _, _)| emoji.clone())
        .collect()
}

/// `sanitizeEmojiUsage`: one account's stored object, without malformed
/// entries.
fn parse(saved: &Value) -> Usage {
    let Some(entries) = saved.as_object() else {
        return Usage::new();
    };
    entries
        .iter()
        .filter_map(|(emoji, v)| {
            let v = v.as_object()?;
            let number = |key: &str| v.get(key).and_then(Value::as_f64).filter(|x| x.is_finite());
            let entry = Entry {
                insert: number("insert")?,
                reaction: number("reaction")?,
                // Whole milliseconds, as JavaScript writes them.
                at: number("at")? as i64,
            };
            let valid = !emoji.is_empty()
                && entry.insert >= 0.0
                && entry.reaction >= 0.0
                && entry.insert + entry.reaction > 0.0;
            valid.then(|| (emoji.clone(), entry))
        })
        .collect()
}

/// One account's usage; loaded again whenever another account asks.
#[derive(Clone, Default)]
struct Store {
    account: Option<Uuid>,
    usage: Usage,
}

fn store_id() -> Id {
    Id::unique("gelabber-emoji-usage")
}

/// Runs `f` on `account`'s usage, loading it first when the store holds
/// another account's (a sign-out and sign-in needs no extra call).
fn with_usage<R>(ctx: &egui::Context, account: Uuid, f: impl FnOnce(&mut Usage) -> R) -> R {
    ctx.data_mut(|d| {
        let store = d.get_temp_mut_or_default::<Store>(store_id());
        if store.account != Some(account) {
            store.account = Some(account);
            store.usage = load(account);
        }
        f(&mut store.usage)
    })
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// `recordEmojiUse`: counts one use for `account` and queues the file's
/// write. Nothing is counted for nobody (the nil id of a signed-out app).
pub fn record(ctx: &egui::Context, account: Uuid, emoji: &str, kind: Use) {
    if emoji.is_empty() || account.is_nil() {
        return;
    }
    let usage = with_usage(ctx, account, |usage| {
        recorded(usage, emoji, kind, now_ms());
        usage.clone()
    });
    save(account, &usage);
}

/// `account`'s ranking now (`None`: insert and reaction together).
pub fn ranked(ctx: &egui::Context, account: Uuid, kind: Option<Use>, limit: usize) -> Vec<String> {
    let now = now_ms();
    with_usage(ctx, account, |usage| rank(usage, kind, limit, now))
}

fn read_file() -> Map<String, Value> {
    prefs::config_file(FILE)
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

/// The whole file as this process last queued it, so that a queued write of
/// one account never drops another's, and an account read again before
/// that write landed still finds its uses.
static WRITTEN: parking_lot::Mutex<Option<(PathBuf, Map<String, Value>)>> =
    parking_lot::Mutex::new(None);

fn load(account: Uuid) -> Usage {
    let key = account.to_string();
    let path = prefs::config_file(FILE);
    let written = WRITTEN.lock();
    match &*written {
        Some((at, all)) if Some(at) == path.as_ref() => {
            parse(all.get(&key).unwrap_or(&Value::Null))
        }
        _ => parse(read_file().get(&key).unwrap_or(&Value::Null)),
    }
}

fn save(account: Uuid, usage: &Usage) {
    let Some(path) = prefs::config_file(FILE) else {
        return;
    };
    let mut written = WRITTEN.lock();
    let all = match &mut *written {
        Some((at, all)) if *at == path => all,
        slot => &mut slot.insert((path.clone(), read_file())).1,
    };
    let entries: Map<String, Value> = usage
        .iter()
        .map(|(emoji, e)| {
            (
                emoji.clone(),
                json!({ "insert": e.insert, "reaction": e.reaction, "at": e.at }),
            )
        })
        .collect();
    if entries.is_empty() {
        all.remove(&account.to_string());
    } else {
        all.insert(account.to_string(), Value::Object(entries));
    }
    let text = serde_json::to_vec_pretty(&Value::Object(all.clone())).unwrap_or_default();
    // Off the UI thread and in order; a failed write only loses the history
    // on restart.
    crate::platform::paths::write_latest(path, text, false);
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use serde_json::json;
    use uuid::Uuid;

    use super::*;

    const T0: i64 = 1_800_000_000_000;
    const DAY: i64 = 86_400_000;

    fn used(usage: &mut Usage, now_ms: i64, uses: &[(&str, Use)]) {
        for (emoji, kind) in uses {
            recorded(usage, emoji, *kind, now_ms);
        }
    }

    #[test]
    fn a_use_counts_and_halves_every_30_days() {
        let mut usage = Usage::new();
        recorded(&mut usage, "👍", Use::Reaction, T0);
        assert_eq!(
            usage["👍"],
            Entry {
                insert: 0.0,
                reaction: 1.0,
                at: T0
            }
        );
        recorded(&mut usage, "👍", Use::Reaction, T0 + 30 * DAY);
        assert_eq!(usage["👍"].reaction, 1.5);
        assert_eq!(usage["👍"].at, T0 + 30 * DAY);
        // A clock set back does not make the old uses worth more.
        recorded(&mut usage, "👍", Use::Insert, T0);
        assert_eq!(
            usage["👍"],
            Entry {
                insert: 1.0,
                reaction: 1.5,
                at: T0 + 30 * DAY
            }
        );
    }

    #[test]
    fn ranks_by_use_and_recency_and_by_kind() {
        let later = T0 + 60 * DAY;
        let mut usage = Usage::new();
        used(
            &mut usage,
            T0,
            &[
                ("😂", Use::Insert),
                ("😂", Use::Insert),
                ("😂", Use::Insert),
            ],
        );
        used(&mut usage, later, &[("❤️", Use::Insert)]);
        // Three uses 60 days ago are worth 0.75, one use today 1.
        assert_eq!(rank(&usage, None, 16, later), ["❤️", "😂"]);

        let mut usage = Usage::new();
        used(
            &mut usage,
            T0,
            &[
                ("🎉", Use::Insert),
                ("🎉", Use::Insert),
                ("👍", Use::Reaction),
            ],
        );
        assert_eq!(rank(&usage, None, 16, T0), ["🎉", "👍"]);
        assert_eq!(rank(&usage, Some(Use::Insert), 16, T0), ["🎉"]);
        assert_eq!(rank(&usage, Some(Use::Reaction), 16, T0), ["👍"]);
        assert!(rank(&Usage::new(), None, 16, T0).is_empty());
    }

    #[test]
    fn ties_go_to_the_later_use_then_the_emoji() {
        let mut usage = Usage::new();
        used(&mut usage, T0, &[("😃", Use::Insert), ("😀", Use::Insert)]);
        assert_eq!(rank(&usage, None, 16, T0), ["😀", "😃"]);
        let usage = Usage::from([
            (
                "😀".to_string(),
                Entry {
                    insert: 2.0,
                    reaction: 0.0,
                    at: T0,
                },
            ),
            (
                "😃".to_string(),
                Entry {
                    insert: 1.0,
                    reaction: 0.0,
                    at: T0 + 30 * DAY,
                },
            ),
        ]);
        assert_eq!(rank(&usage, None, 16, T0 + 30 * DAY), ["😃", "😀"]);
    }

    #[test]
    fn keeps_the_64_most_used_and_the_newest() {
        let mut usage = Usage::new();
        for n in 0..64 {
            let emoji = format!("e{n}");
            used(
                &mut usage,
                T0,
                &[(&emoji, Use::Insert), (&emoji, Use::Insert)],
            );
        }
        recorded(&mut usage, "newest", Use::Insert, T0);
        assert_eq!(usage.len(), MAX_TRACKED);
        assert!(usage.contains_key("newest"));
        assert_eq!(rank(&usage, None, 100, T0).len(), 64);
        assert_eq!(rank(&usage, None, 3, T0).len(), 3);
    }

    #[test]
    fn saved_usage_is_sanitized() {
        let saved = json!({
            "👍": { "insert": 1.0, "reaction": 0.0, "at": T0 },
            "x": "loud",
            "y": { "insert": -1.0, "reaction": 0.0, "at": T0 },
            "z": { "insert": 0.0, "reaction": 0.0, "at": T0 },
            "": { "insert": 1.0, "reaction": 0.0, "at": T0 },
        });
        let usage = parse(&saved);
        assert_eq!(usage.keys().collect::<Vec<_>>(), ["👍"]);
        assert!(parse(&json!([1])).is_empty());
        assert!(parse(&serde_json::Value::Null).is_empty());
    }

    #[test]
    fn each_account_has_its_own_history() {
        let config = crate::platform::paths::testing::TempConfig::new("emoji-usage");
        let (a, b) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let ctx = egui::Context::default();
        record(&ctx, a, "👍", Use::Reaction);
        assert!(ranked(&ctx, b, None, 16).is_empty());
        record(&ctx, b, "🎉", Use::Insert);
        assert_eq!(ranked(&ctx, a, None, 16), ["👍"]);
        // Both accounts are in the one file.
        while !crate::platform::paths::flush(Duration::from_secs(1)) {}
        let saved: serde_json::Value =
            serde_json::from_slice(&std::fs::read(config.dir.join(FILE)).unwrap()).unwrap();
        assert_eq!(
            parse(&saved[a.to_string()]).keys().collect::<Vec<_>>(),
            ["👍"]
        );
        assert_eq!(
            parse(&saved[b.to_string()]).keys().collect::<Vec<_>>(),
            ["🎉"]
        );
        let restarted = egui::Context::default();
        assert_eq!(ranked(&restarted, a, None, 16), ["👍"]);
        assert_eq!(ranked(&restarted, b, None, 16), ["🎉"]);
    }

    #[test]
    fn nothing_is_counted_for_nobody() {
        let _config = crate::platform::paths::testing::TempConfig::new("emoji-usage-nobody");
        let ctx = egui::Context::default();
        record(&ctx, Uuid::nil(), "👍", Use::Reaction);
        assert!(ranked(&ctx, Uuid::nil(), None, 16).is_empty());
    }
}
