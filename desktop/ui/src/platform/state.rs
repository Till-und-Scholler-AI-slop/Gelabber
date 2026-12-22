//! What the web keeps in localStorage per account and this app keeps in
//! `native-state.json`: the last place, channel and DM (servers/lastPlace.ts,
//! lastChannel.ts, dms/lastDm.ts), the places opened last
//! (servers/recentPlaces.ts), unsent texts for a week
//! (messages/drafts.ts), the messages not sent yet (GEL-306), the window's
//! size and position, and the sidebars' widths and the folded channel list
//! (components/sidebarLayout.ts), and the call a crash or an update restart
//! would end (GEL-290). Per-person volumes are screens/voice/levels.rs's
//! (`user-volumes.json`, `live-volumes.json`).

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use gelabber_call::logic::CallIntent;
use gelabber_client::StoredSend;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::screens::chat::Unsent;
use crate::screens::layout::Sidebars;
use crate::screens::shell::first_steps::Kept;
use crate::screens::shell::{Memory, Place};

const FILE: &str = "native-state.json";
/// `DRAFT_MAX_AGE_MS` of messages/drafts.ts.
pub const DRAFT_MAX_AGE_MS: i64 = 7 * 24 * 60 * 60 * 1000;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Stored {
    #[serde(default)]
    pub accounts: HashMap<Uuid, Account>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<Window>,
    /// For the device, not the account, as the web keeps it per browser.
    #[serde(default, skip_serializing_if = "is_default")]
    pub sidebars: Sidebars,
}

fn is_default(sidebars: &Sidebars) -> bool {
    *sidebars == Sidebars::default()
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Account {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<StoredPlace>,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub channels: HashMap<Uuid, Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dm: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recent: Vec<Uuid>,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub first_steps: HashMap<Uuid, Kept>,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub collapsed_welcome: HashMap<Uuid, DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings_area: Option<String>,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub drafts: HashMap<Uuid, Draft>,
    /// The messages not sent yet, without their files' bytes; they come
    /// back after a restart and go when they can.
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "readable_sends"
    )]
    pub outbox: Vec<StoredSend>,
    /// The call that runs, for the next start to join again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call: Option<CallIntent>,
}

/// The sends this build can read: one it cannot (a newer version's) is left
/// out rather than making the whole file unreadable.
fn readable_sends<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<StoredSend>, D::Error> {
    let values = Vec::<serde_json::Value>::deserialize(d)?;
    Ok(values
        .into_iter()
        .filter_map(|v| serde_json::from_value(v).ok())
        .collect())
}

/// `Place` of lastPlace.ts, as it stores it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "id", rename_all = "lowercase")]
pub enum StoredPlace {
    Server(Uuid),
    Dm(Uuid),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Draft {
    #[serde(flatten)]
    pub unsent: Unsent,
    /// Milliseconds since 1970 of the last change.
    pub at: i64,
}

/// The window in the desktop's logical pixels (egui points at zoom 1); no
/// position where the desktop does not tell it (Wayland).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Window {
    pub width: f32,
    pub height: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<f32>,
    #[serde(default)]
    pub maximized: bool,
}

/// Smallest window the Tauri app allowed.
pub const MIN_SIZE: [f32; 2] = [480.0, 360.0];
pub const DEFAULT_SIZE: [f32; 2] = [1280.0, 800.0];

impl Window {
    /// Sizes a damaged file or another screen could make useless are
    /// brought back into range.
    pub fn sane(self) -> Option<Self> {
        let ok = |v: f32| v.is_finite();
        if !ok(self.width) || !ok(self.height) {
            return None;
        }
        let finite = |v: Option<f32>| v.filter(|v| ok(*v) && v.abs() < 100_000.0);
        Some(Self {
            width: self.width.clamp(MIN_SIZE[0], 16_384.0),
            height: self.height.clamp(MIN_SIZE[1], 16_384.0),
            x: finite(self.x),
            y: finite(self.y),
            maximized: self.maximized,
        })
    }
}

/// A file this build cannot read (a hand edit, a newer version's) is moved
/// to `native-state.json.unreadable` (`-2` and on when that is taken), so
/// the next save does not overwrite it.
pub fn load() -> Stored {
    let Some(path) = super::paths::file(FILE) else {
        return Stored::default();
    };
    let read =
        std::fs::read(&path).map_err(|e| (e.kind() != std::io::ErrorKind::NotFound, e.to_string()));
    let parsed =
        read.and_then(|bytes| serde_json::from_slice(&bytes).map_err(|e| (true, e.to_string())));
    match parsed {
        Ok(stored) => stored,
        Err((there, e)) => {
            if there {
                // Each one kept: an earlier rescued copy is not replaced.
                let aside = (1..)
                    .map(|n| match n {
                        1 => path.with_file_name(format!("{FILE}.unreadable")),
                        n => path.with_file_name(format!("{FILE}.unreadable-{n}")),
                    })
                    .find(|p| !p.exists())
                    .unwrap_or_else(|| path.with_file_name(format!("{FILE}.unreadable")));
                tracing::warn!("state: {e}; kept as {}", aside.display());
                if let Err(e) = std::fs::rename(&path, &aside) {
                    tracing::warn!("state: {e}");
                }
            }
            Stored::default()
        }
    }
}

/// Off the UI thread, in order; a failed write only loses the newest change.
pub fn save(stored: &Stored) {
    let (Ok(bytes), Some(path)) = (serde_json::to_vec_pretty(stored), super::paths::file(FILE))
    else {
        return;
    };
    super::paths::write_latest(path, bytes, true);
}

/// The stored window for the viewport builder.
pub fn window() -> Option<Window> {
    let mut window = load().window.and_then(Window::sane)?;
    // A monitor that is gone would open the window where nobody sees it.
    if !on_screen(&window) {
        window.x = None;
        window.y = None;
    }
    Some(window)
}

/// The stored window (logical pixels) in physical pixels at `scale`, as
/// winit places it; `None` without a position.
#[cfg(any(windows, test))]
fn physical_rect(window: &Window, scale: f32) -> Option<[i32; 4]> {
    let (x, y) = (window.x?, window.y?);
    let px = |v: f32| (v * scale).round() as i32;
    Some([px(x), px(y), px(x + window.width), px(y + window.height)])
}

/// Whether a monitor shows any part of the window at its stored place.
/// Compared in physical pixels: winit turns the logical position into
/// physical ones with the scale of the monitor it creates the window on
/// (the primary one), and monitors are found by physical rectangles.
#[cfg(windows)]
fn on_screen(window: &Window) -> bool {
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::{
        MONITOR_DEFAULTTONULL, MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint, MonitorFromRect,
    };
    use windows_sys::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor, MDT_EFFECTIVE_DPI,
        SetThreadDpiAwarenessContext,
    };
    // SAFETY: plain calls with values on the stack; the thread's DPI
    // awareness (physical coordinates from here on) is put back below.
    unsafe {
        let before = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let primary = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let (mut dpi_x, mut dpi_y) = (96u32, 96u32);
        let scale = if GetDpiForMonitor(primary, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) == 0 {
            dpi_x as f32 / 96.0
        } else {
            1.0
        };
        let shown = physical_rect(window, scale).is_none_or(|[left, top, right, bottom]| {
            let rect = RECT {
                left,
                top,
                right,
                bottom,
            };
            !MonitorFromRect(&rect, MONITOR_DEFAULTTONULL).is_null()
        });
        if !before.is_null() {
            SetThreadDpiAwarenessContext(before);
        }
        shown
    }
}

/// X11 window managers keep a window on screen; Wayland ignores positions.
#[cfg(not(windows))]
fn on_screen(_: &Window) -> bool {
    true
}

impl From<&Memory> for Account {
    fn from(m: &Memory) -> Self {
        Self {
            place: m.place.map(|p| match p {
                Place::Server(id) => StoredPlace::Server(id),
                Place::Dm(id) => StoredPlace::Dm(id),
            }),
            channels: m.channels.clone(),
            dm: m.dm,
            recent: m.recent.clone(),
            first_steps: m.first_steps.clone(),
            collapsed_welcome: m.collapsed_welcome.clone(),
            settings_area: m.settings_area.clone(),
            drafts: HashMap::new(),
            outbox: Vec::new(),
            call: None,
        }
    }
}

impl Account {
    pub fn memory(&self) -> Memory {
        Memory {
            place: self.place.map(|p| match p {
                StoredPlace::Server(id) => Place::Server(id),
                StoredPlace::Dm(id) => Place::Dm(id),
            }),
            channels: self.channels.clone(),
            dm: self.dm,
            recent: self.recent.clone(),
            first_steps: self.first_steps.clone(),
            collapsed_welcome: self.collapsed_welcome.clone(),
            settings_area: self.settings_area.clone(),
        }
    }

    /// The places of `memory`, leaving the drafts as they are.
    pub fn set_memory(&mut self, memory: &Memory) {
        let places = Account::from(memory);
        self.place = places.place;
        self.channels = places.channels;
        self.dm = places.dm;
        self.recent = places.recent;
        self.first_steps = places.first_steps;
        self.collapsed_welcome = places.collapsed_welcome;
        self.settings_area = places.settings_area;
    }

    /// The drafts that are not older than a week at `now`.
    pub fn fresh_drafts(&self, now: i64) -> HashMap<Uuid, Unsent> {
        self.drafts
            .iter()
            .filter(|(_, d)| now - d.at < DRAFT_MAX_AGE_MS && !d.unsent.text.is_empty())
            .map(|(id, d)| (*id, d.unsent.clone()))
            .collect()
    }

    /// Takes the drafts on screen: a changed one gets `now`, a sent one goes;
    /// expired ones are dropped.
    pub fn set_drafts(&mut self, shown: &HashMap<Uuid, Unsent>, now: i64) {
        self.drafts.retain(|id, d| {
            shown.get(id).is_some_and(|u| *u == d.unsent) && now - d.at < DRAFT_MAX_AGE_MS
        });
        for (id, unsent) in shown {
            self.drafts.entry(*id).or_insert_with(|| Draft {
                unsent: unsent.clone(),
                at: now,
            });
        }
    }
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_round_trip_in_the_webs_shape() {
        let (s, c, d) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let memory = Memory {
            place: Some(Place::Server(s)),
            channels: HashMap::from([(s, c)]),
            dm: Some(d),
            recent: vec![d, c],
            first_steps: HashMap::from([(
                s,
                Kept {
                    hidden: true,
                    opened_settings: false,
                },
            )]),
            collapsed_welcome: HashMap::from([(s, DateTime::UNIX_EPOCH)]),
            settings_area: Some("security".into()),
        };
        let account = Account::from(&memory);
        let json = serde_json::to_value(&account).unwrap();
        assert_eq!(json["place"]["kind"], "server");
        assert_eq!(json["place"]["id"], s.to_string());
        let back: Account = serde_json::from_value(json).unwrap();
        let again = back.memory();
        assert_eq!(again.place, Some(Place::Server(s)));
        assert_eq!(again.channels.get(&s), Some(&c));
        assert_eq!(again.dm, Some(d));
        assert_eq!(again.recent, [d, c]);
        assert_eq!(again.first_steps, memory.first_steps);
        assert_eq!(again.collapsed_welcome, memory.collapsed_welcome);
        assert_eq!(again.settings_area, memory.settings_area);
    }

    #[test]
    fn drafts_keep_their_time_until_changed_and_expire_after_a_week() {
        let text = |text: &str| Unsent {
            text: text.into(),
            reply: None,
        };
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        let mut account = Account::default();
        account.set_drafts(&HashMap::from([(a, text("hallo"))]), 1_000);
        account.set_drafts(&HashMap::from([(a, text("hallo")), (b, text("x"))]), 2_000);
        assert_eq!(account.drafts[&a].at, 1_000);
        account.set_drafts(
            &HashMap::from([(a, text("hallo du")), (b, text("x"))]),
            3_000,
        );
        assert_eq!(account.drafts[&a].at, 3_000);
        // Sent: gone.
        account.set_drafts(&HashMap::from([(b, text("x"))]), 4_000);
        assert!(!account.drafts.contains_key(&a));
        assert_eq!(account.fresh_drafts(4_000).len(), 1);
        assert!(account.fresh_drafts(2_000 + DRAFT_MAX_AGE_MS).is_empty());
    }

    /// GEL-342: a draft comes back as the reply it was, with its switch, and
    /// a reply started or dropped counts as a change.
    #[test]
    fn a_draft_keeps_what_it_answers() {
        use crate::screens::chat::Replying;
        let channel = Uuid::new_v4();
        let plain = Unsent {
            text: "bin dabei".into(),
            reply: None,
        };
        let answer = Unsent {
            reply: Some(Replying {
                id: Uuid::new_v4(),
                author_id: Uuid::new_v4(),
                author_name: "Jonas".into(),
                notify: false,
            }),
            ..plain.clone()
        };
        let mut account = Account::default();
        account.set_drafts(&HashMap::from([(channel, plain.clone())]), 1_000);
        account.set_drafts(&HashMap::from([(channel, answer.clone())]), 2_000);
        assert_eq!(account.drafts[&channel].at, 2_000);
        let stored = serde_json::to_string(&account).unwrap();
        let back: Account = serde_json::from_str(&stored).unwrap();
        assert_eq!(back.fresh_drafts(2_000)[&channel], answer);
        account.set_drafts(&HashMap::from([(channel, plain.clone())]), 3_000);
        assert_eq!(account.fresh_drafts(3_000)[&channel], plain);
    }

    /// The file of a version that kept only the text.
    #[test]
    fn a_draft_stored_without_a_reply_still_loads() {
        let channel = Uuid::new_v4();
        let mut old = serde_json::to_value(Account::default()).unwrap();
        old["drafts"] = serde_json::json!({channel.to_string(): {"text": "hallo", "at": 1_000}});
        let account: Account = serde_json::from_value(old).unwrap();
        let drafts = account.fresh_drafts(1_000);
        assert_eq!(drafts[&channel].text, "hallo");
        assert_eq!(drafts[&channel].reply, None);
    }

    /// GEL-306: the unsent messages are kept per account; one this build
    /// cannot read is left out, the file and the rest stay.
    #[test]
    fn unsent_messages_are_kept_and_an_unreadable_one_is_left_out() {
        let at = chrono::Utc::now();
        let send = gelabber_client::PendingMessage {
            status: gelabber_client::SendStatus::Queued,
            ..gelabber_client::PendingMessage::new(Uuid::new_v4(), "Hallo".into(), at)
        }
        .stored();
        let user = Uuid::new_v4();
        let stored = Stored {
            accounts: HashMap::from([(
                user,
                Account {
                    outbox: vec![send.clone()],
                    ..Account::default()
                },
            )]),
            ..Stored::default()
        };
        let mut json = serde_json::to_value(&stored).unwrap();
        let back: Stored = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(back, stored);
        json["accounts"][user.to_string()]["outbox"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({"status": "teleported"}));
        let back: Stored = serde_json::from_value(json).unwrap();
        assert_eq!(back.accounts[&user].outbox, [send]);
    }

    /// The off-screen check compares physical pixels with physical pixels.
    #[test]
    fn the_stored_place_scales_to_physical_pixels() {
        let w = Window {
            width: 800.0,
            height: 600.0,
            x: Some(-100.0),
            y: Some(50.0),
            maximized: false,
        };
        assert_eq!(physical_rect(&w, 1.5), Some([-150, 75, 1050, 975]));
        assert_eq!(physical_rect(&w, 1.0), Some([-100, 50, 700, 650]));
        assert_eq!(physical_rect(&Window { x: None, ..w }, 1.5), None);
    }

    #[test]
    fn windows_come_back_in_range() {
        let w = Window {
            width: 100.0,
            height: f32::INFINITY,
            x: None,
            y: None,
            maximized: false,
        };
        assert_eq!(w.sane(), None);
        let w = Window {
            width: 100.0,
            height: 20_000.0,
            x: Some(f32::NAN),
            y: Some(40.0),
            maximized: true,
        }
        .sane()
        .unwrap();
        assert_eq!(
            (w.width, w.height, w.x, w.y),
            (480.0, 16_384.0, None, Some(40.0))
        );
        // Unknown files read as empty, not as an error.
        let s: Stored = serde_json::from_str(r#"{"accounts":{},"other":1}"#).unwrap();
        assert_eq!(s, Stored::default());
    }

    #[test]
    fn a_file_this_build_cannot_read_is_moved_aside_not_overwritten() {
        let config = super::super::paths::testing::TempConfig::new("state-unreadable");
        let path = config.dir.join(FILE);
        let text =
            r#"{"accounts":{"0f9a4c1e-8f1b-4f3e-9d55-2b7a1c3e5d01":{"place":{"kind":"planet"}}}}"#;
        std::fs::write(&path, text).unwrap();
        assert_eq!(load(), Stored::default());
        assert!(!path.exists());
        let aside = config.dir.join(format!("{FILE}.unreadable"));
        assert_eq!(std::fs::read_to_string(&aside).unwrap(), text);
        // A second one does not replace the first.
        std::fs::write(&path, "{halb").unwrap();
        assert_eq!(load(), Stored::default());
        assert_eq!(std::fs::read_to_string(&aside).unwrap(), text);
        let second = config.dir.join(format!("{FILE}.unreadable-2"));
        assert_eq!(std::fs::read_to_string(second).unwrap(), "{halb");
        drop(config);
    }
}
