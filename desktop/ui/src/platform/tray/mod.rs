//! The tray icon with "Gelabber öffnen" and "Beenden" and a dot for unread
//! messages (the Tauri app's shell.rs): a StatusNotifierItem on Linux
//! (`sni.rs`), the notification area on Windows (`win.rs`). In a call its
//! menu mutes, deafens and leaves, and the icon and tooltip say how the call
//! stands (GEL-245). Without a tray the app runs as before and closing ends
//! it. Icon, tooltip and menu are built anew when what they show or the
//! interface's language changes.

#[cfg(target_os = "linux")]
mod sni;
#[cfg(target_os = "linux")]
pub mod unity;
#[cfg(windows)]
mod win;

use std::sync::Arc;

use gelabber_client::Badge;
use gelabber_i18n::{app as texts, voice};
use parking_lot::Mutex;

use super::call_control::{CallAction, Control, InCall, Lock};
use crate::app_icon::AppIcon;

/// Red of the unread dot, the web client's badge red.
pub const ALERT: [u8; 4] = [0xe5, 0x48, 0x4d, 0xff];
/// Ordinary unread messages: a light dot, like the web client's rail.
pub const UNREAD: [u8; 4] = [0xee, 0xf0, 0xee, 0xff];
/// Green of the call's mark: the web client's online green of light
/// themes (`online` in web/src/theme/model.ts), dark enough for light
/// panels and still apart from dark ones.
pub const IN_CALL: [u8; 4] = [0x28, 0x7a, 0x45, 0xff];
const WHITE: [u8; 4] = [0xff; 4];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Show,
    Quit,
    Call(CallAction),
}

/// The ids of menu entries that are built anew (Windows).
#[cfg(any(windows, test))]
const IDS: [(Event, &str); 5] = [
    (Event::Show, "show"),
    (Event::Quit, "quit"),
    (Event::Call(CallAction::Mute), "mute"),
    (Event::Call(CallAction::Deafen), "deafen"),
    (Event::Call(CallAction::Leave), "leave"),
];

#[cfg(any(windows, test))]
impl Event {
    pub(crate) fn id(self) -> &'static str {
        IDS.iter()
            .find(|(event, _)| *event == self)
            .map_or("", |(_, id)| id)
    }

    pub(crate) fn from_id(id: &str) -> Option<Self> {
        IDS.iter()
            .find(|(_, known)| *known == id)
            .map(|(event, _)| *event)
    }
}

/// `unreadMark` of web/src/messages/unreadIndicators.ts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Unread {
    /// The number for badges; 0 shows none.
    pub count: u32,
    /// Something is unread at all, counted or not.
    pub any: bool,
}

impl Unread {
    /// `dot`: the switch for the dot of plain unread messages (GEL-204).
    pub fn of(badge: Badge, dot: bool) -> Self {
        let count = u32::try_from(badge.count.max(0)).unwrap_or(u32::MAX);
        Self {
            count,
            any: count > 0 || (badge.dot && dot),
        }
    }

    /// The dot on the tray's `icon`.
    pub fn dot(self, icon: AppIcon) -> Option<[u8; 4]> {
        if self.count > 0 {
            Some(ALERT)
        } else if self.any {
            Some(icon.unread_dot())
        } else {
            None
        }
    }

    /// `titleWith` of unreadIndicators.ts: `(3) Gelabber`, `(99+) …` from
    /// 100 on, `• Gelabber` for unread messages without a number. A
    /// `place` goes before the app's name: `(3) #allgemein · Server –
    /// Gelabber` (GEL-315).
    pub fn title(self, place: Option<&str>) -> String {
        let base = match place {
            Some(place) => format!("{place} – Gelabber"),
            None => "Gelabber".to_owned(),
        };
        match self.count {
            0 if self.any => format!("• {base}"),
            0 => base,
            n if n > 99 => format!("(99+) {base}"),
            n => format!("({n}) {base}"),
        }
    }

    /// The tray's tooltip (shell.rs `shell_unread`).
    pub fn tooltip(self) -> String {
        match self.count {
            0 if self.any => texts::tray_unread().to_owned(),
            0 => "Gelabber".to_owned(),
            n => texts::tray_new_messages(n as u64),
        }
    }
}

/// Everything the tray shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    pub icon: AppIcon,
    pub unread: Unread,
    pub call: Option<InCall>,
}

impl Shown {
    /// In a call first the channel and how the call stands, then the
    /// unread line; outside one only that.
    pub fn tooltip(&self) -> Vec<String> {
        let unread = self.unread.tooltip();
        let Some(call) = &self.call else {
            return vec![unread];
        };
        let state = if call.headset != Control::On {
            voice::controls_deafened()
        } else if call.mic != Control::On {
            voice::controls_muted()
        } else {
            texts::tray_in_call()
        };
        vec![format!("{} · {state}", call.channel), unread]
    }

    pub fn mark(&self) -> Option<CallMark> {
        self.call.as_ref().map(|call| {
            if call.mic == Control::On && call.headset == Control::On {
                CallMark::Open
            } else {
                CallMark::Closed
            }
        })
    }
}

/// An entry of the tray's menu, which each backend draws its own way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    Action {
        label: String,
        event: Event,
        enabled: bool,
    },
    /// Not clickable: the call's channel.
    Heading(String),
    Separator,
}

/// Open and quit; in a call between them the channel and its controls. A
/// locked control is greyed out and says why.
pub fn menu(call: Option<&InCall>) -> Vec<Entry> {
    let action = |label: &str, event, enabled| Entry::Action {
        label: label.to_owned(),
        event,
        enabled,
    };
    let mut entries = vec![action(texts::tray_open(), Event::Show, true)];
    if let Some(call) = call {
        let (mute, mute_open) = match call.mic {
            Control::On => (voice::controls_mute(), true),
            Control::Off => (voice::controls_unmute(), true),
            Control::Locked(Lock::Moderator) => (voice::moderator_muted(), false),
            Control::Locked(Lock::NoSpeak) => (texts::tray_cannot_speak(), false),
            Control::Locked(Lock::MicTest) => (voice::controls_test_muted(), false),
            Control::Locked(Lock::NoMic) => (voice::mic_none(), false),
        };
        let (deafen, deafen_open) = match call.headset {
            Control::On => (voice::controls_deafen(), true),
            Control::Off => (voice::controls_undeafen(), true),
            Control::Locked(_) => (voice::moderator_deafened(), false),
        };
        entries.extend([
            Entry::Separator,
            Entry::Heading(call.channel.clone()),
            action(mute, Event::Call(CallAction::Mute), mute_open),
            action(deafen, Event::Call(CallAction::Deafen), deafen_open),
            action(texts::tray_leave(), Event::Call(CallAction::Leave), true),
            Entry::Separator,
        ]);
    }
    entries.push(action(texts::tray_quit(), Event::Quit, true));
    entries
}

/// The call's mark on the icon; the two differ in shape, not only colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallMark {
    /// Microphone and headset open: a green disc.
    Open,
    /// Muted or deafened, by choice or lock: a red disc crossed by a white
    /// bar.
    Closed,
}

/// The app icon with the call's mark in its lower left corner and the
/// unread dot in its lower right, each with a transparent ring that sets
/// it off from the icon. The dot comes last: where the two meet, it shows.
pub fn compose(
    rgba: &[u8],
    width: u32,
    height: u32,
    mark: Option<CallMark>,
    dot: Option<[u8; 4]>,
) -> Vec<u8> {
    let mut out = rgba.to_vec();
    let size = width.min(height) as f32;
    let radius = size * 0.24;
    let ring = (size * 0.06).max(1.0);
    let low = height as f32 - radius - ring;
    let mut disc = |cx: f32, paint: &dyn Fn(f32, f32) -> [u8; 4]| {
        for y in 0..height {
            for x in 0..width {
                let dx = x as f32 + 0.5 - cx;
                let dy = y as f32 + 0.5 - low;
                let distance = dx.hypot(dy);
                let at = ((y * width + x) * 4) as usize;
                if distance <= radius {
                    out[at..at + 4].copy_from_slice(&paint(dx, dy));
                } else if distance <= radius + ring {
                    out[at + 3] = 0;
                }
            }
        }
    };
    if let Some(mark) = mark {
        let bar = (radius * 0.25).max(0.75);
        disc(radius + ring, &|dx, dy| match mark {
            CallMark::Open => IN_CALL,
            // Upper left to lower right, as the mic-off icon's stroke.
            CallMark::Closed if (dx - dy).abs() / std::f32::consts::SQRT_2 <= bar => WHITE,
            CallMark::Closed => ALERT,
        });
    }
    if let Some(color) = dot {
        disc(width as f32 - radius - ring, &|_, _| color);
    }
    out
}

/// The tray icon's picture: the app icon, small, RGBA.
#[cfg(any(windows, target_os = "linux"))]
pub(crate) struct Picture {
    icon: AppIcon,
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

#[cfg(any(windows, target_os = "linux"))]
impl Picture {
    pub fn app(icon: AppIcon, size: u32) -> Option<Self> {
        let lanczos = image::imageops::FilterType::Lanczos3;
        let image = image::imageops::resize(&icon.picture()?, size, size, lanczos);
        Some(Self {
            icon,
            width: image.width(),
            height: image.height(),
            rgba: image.into_raw(),
        })
    }

    pub fn composed(&mut self, shown: &Shown) -> Vec<u8> {
        if self.icon != shown.icon
            && let Some(other) = Self::app(shown.icon, self.width)
        {
            *self = other;
        }
        compose(
            &self.rgba,
            self.width,
            self.height,
            shown.mark(),
            shown.unread.dot(shown.icon),
        )
    }
}

pub type Events = Arc<Mutex<Vec<Event>>>;

/// A running tray icon.
pub struct Tray {
    #[cfg(target_os = "linux")]
    inner: sni::Sni,
    #[cfg(windows)]
    inner: win::Win,
    shown: Shown,
    /// The language the menu is in.
    locale: gelabber_i18n::Locale,
}

impl Tray {
    /// The tray, or `None` where the desktop has none. `wake` repaints the
    /// window so the app sees a click.
    pub fn start(events: Events, wake: Arc<dyn Fn() + Send + Sync>) -> Option<Self> {
        #[cfg(target_os = "linux")]
        let inner = sni::Sni::start(events, wake)?;
        #[cfg(windows)]
        let inner = win::Win::start(events, wake)?;
        #[cfg(any(windows, target_os = "linux"))]
        return Some(Self {
            inner,
            shown: Shown::default(),
            locale: gelabber_i18n::get(),
        });
        #[cfg(not(any(windows, target_os = "linux")))]
        {
            let _ = (events, wake);
            None
        }
    }

    /// A host shows it right now (Linux: a StatusNotifierWatcher runs).
    pub fn visible(&self) -> bool {
        #[cfg(any(windows, target_os = "linux"))]
        return self.inner.visible();
        #[cfg(not(any(windows, target_os = "linux")))]
        false
    }

    /// The app icon's variant (GEL-214).
    pub fn set_icon(&mut self, icon: AppIcon) {
        if icon != self.shown.icon {
            self.shown.icon = icon;
            self.show();
        }
    }

    pub fn set_unread(&mut self, unread: Unread) {
        if unread != self.shown.unread {
            self.shown.unread = unread;
            self.show();
        }
    }

    /// The running call, `None` outside one.
    pub fn set_call(&mut self, call: Option<InCall>) {
        if call != self.shown.call {
            self.shown.call = call;
            self.show();
        }
    }

    /// Builds the menu and tooltip anew in `locale` when it changed.
    pub fn set_locale(&mut self, locale: gelabber_i18n::Locale) {
        if locale != self.locale {
            self.locale = locale;
            self.show();
        }
    }

    /// The texts are made here, on the window's thread, whose language
    /// tests set apart from the process.
    fn show(&mut self) {
        #[cfg(any(windows, target_os = "linux"))]
        self.inner.show(&self.shown);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dot_sits_in_the_lower_right_corner_with_a_clear_ring() {
        let (w, h) = (20, 20);
        let base = vec![10; (w * h * 4) as usize];
        let out = compose(&base, w, h, None, Some(ALERT));
        let at = |x: u32, y: u32| &out[((y * w + x) * 4) as usize..((y * w + x) * 4 + 4) as usize];
        assert_eq!(at(14, 14), ALERT);
        assert_eq!(at(1, 1), [10, 10, 10, 10]);
        assert!((0..w).any(|x| at(x, 14)[3] == 0));
    }

    fn pixel(rgba: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
        let at = ((y * width + x) * 4) as usize;
        rgba[at..at + 4].try_into().unwrap()
    }

    /// At 16 px as a tray draws it: the call's marks differ in shape,
    /// and the unread dot stays as it was.
    #[test]
    fn the_call_mark_sits_lower_left_and_leaves_the_dot_as_it_was() {
        let (w, h) = (16, 16);
        let base = vec![10; (w * h * 4) as usize];
        let open = compose(&base, w, h, Some(CallMark::Open), None);
        let closed = compose(&base, w, h, Some(CallMark::Closed), None);
        // The mark's centre: radius 3.84 and ring 1 from the corner.
        let (cx, cy) = (4, 11);
        assert_eq!(pixel(&open, w, cx, cy), IN_CALL);
        assert_eq!(pixel(&closed, w, cx, cy), WHITE, "the bar crosses it");
        assert_eq!(pixel(&closed, w, cx + 2, cy - 2), ALERT, "off the bar");
        assert_eq!(pixel(&open, w, cx + 2, cy - 2), IN_CALL);
        assert!((0..w).any(|x| pixel(&open, w, x, cy)[3] == 0), "a ring");
        assert_eq!(pixel(&open, w, 8, 2), [10, 10, 10, 10], "the icon above");
        assert_eq!(pixel(&open, w, 13, 11), [10, 10, 10, 10], "no dot");

        let dot = compose(&base, w, h, None, Some(ALERT));
        for mark in [CallMark::Open, CallMark::Closed] {
            let both = compose(&base, w, h, Some(mark), Some(ALERT));
            for (x, y) in (9..w).flat_map(|x| (6..h).map(move |y| (x, y))) {
                assert_eq!(
                    pixel(&both, w, x, y),
                    pixel(&dot, w, x, y),
                    "{mark:?} {x},{y}"
                );
            }
        }
    }

    fn joined(mic: Control, headset: Control) -> InCall {
        InCall {
            channel: "Plauderecke".into(),
            mic,
            headset,
        }
    }

    fn labels(entries: &[Entry]) -> Vec<(String, bool)> {
        entries
            .iter()
            .map(|entry| match entry {
                Entry::Action { label, enabled, .. } => (label.clone(), *enabled),
                Entry::Heading(label) => (format!("# {label}"), false),
                Entry::Separator => ("-".into(), false),
            })
            .collect()
    }

    #[test]
    fn outside_a_call_the_menu_opens_and_quits() {
        assert_eq!(
            menu(None),
            [
                Entry::Action {
                    label: "Gelabber öffnen".into(),
                    event: Event::Show,
                    enabled: true
                },
                Entry::Action {
                    label: "Beenden".into(),
                    event: Event::Quit,
                    enabled: true
                },
            ]
        );
    }

    #[test]
    fn in_a_call_the_menu_names_the_channel_and_its_controls() {
        let open = |s: &str| (s.to_owned(), true);
        let shut = |s: &str| (s.to_owned(), false);
        let entries = menu(Some(&joined(Control::On, Control::On)));
        assert_eq!(
            labels(&entries),
            [
                open("Gelabber öffnen"),
                shut("-"),
                shut("# Plauderecke"),
                open("Stummschalten"),
                open("Taubschalten"),
                open("Anruf verlassen"),
                shut("-"),
                open("Beenden"),
            ]
        );
        let events: Vec<Event> = entries
            .iter()
            .filter_map(|e| match e {
                Entry::Action { event, .. } => Some(*event),
                _ => None,
            })
            .collect();
        assert_eq!(
            events,
            [
                Event::Show,
                Event::Call(CallAction::Mute),
                Event::Call(CallAction::Deafen),
                Event::Call(CallAction::Leave),
                Event::Quit,
            ]
        );

        let off = labels(&menu(Some(&joined(Control::Off, Control::Off))));
        assert_eq!(off[3], open("Stummschaltung aufheben"));
        assert_eq!(off[4], open("Taubschaltung aufheben"));
        let locked = labels(&menu(Some(&joined(
            Control::Locked(Lock::Moderator),
            Control::Locked(Lock::Moderator),
        ))));
        assert_eq!(locked[3], shut("Von einem Moderator stummgeschaltet"));
        assert_eq!(locked[4], shut("Von einem Moderator taub geschaltet"));
        for (lock, says) in [
            (Lock::NoSpeak, "Du kannst hier nicht sprechen"),
            (Lock::MicTest, "Stumm, solange der Mikrofontest läuft"),
            (Lock::NoMic, "Kein Mikrofon"),
        ] {
            let entries = labels(&menu(Some(&joined(Control::Locked(lock), Control::On))));
            assert_eq!(entries[3], shut(says));
        }
    }

    #[test]
    fn menu_ids_find_their_events_again() {
        for (event, _) in IDS {
            assert_eq!(Event::from_id(event.id()), Some(event));
        }
        assert_eq!(Event::from_id("heading"), None);
    }

    #[test]
    fn in_a_call_the_tooltip_says_where_and_how_first() {
        let unread = Unread {
            count: 2,
            any: true,
        };
        assert_eq!(
            Shown {
                unread,
                ..Shown::default()
            }
            .tooltip(),
            ["Gelabber: 2 neue Nachrichten"]
        );
        let tip = |mic, headset| {
            Shown {
                unread,
                call: Some(joined(mic, headset)),
                ..Shown::default()
            }
            .tooltip()
        };
        assert_eq!(
            tip(Control::On, Control::On),
            ["Plauderecke · Im Anruf", "Gelabber: 2 neue Nachrichten"]
        );
        assert_eq!(tip(Control::Off, Control::On)[0], "Plauderecke · Stumm");
        assert_eq!(
            tip(Control::Locked(Lock::NoSpeak), Control::On)[0],
            "Plauderecke · Stumm"
        );
        assert_eq!(tip(Control::Off, Control::Off)[0], "Plauderecke · Taub");
        assert_eq!(
            tip(Control::On, Control::Locked(Lock::Moderator))[0],
            "Plauderecke · Taub"
        );
    }

    /// GEL-204: without the dot, plain unread messages leave no mark; what
    /// counts stays.
    #[test]
    fn a_switched_off_dot_hides_only_what_nothing_counts() {
        let plain = Badge {
            count: 0,
            dot: true,
        };
        let off = Unread::of(plain, false);
        assert_eq!(off, Unread::default());
        assert_eq!(off.title(None), "Gelabber");
        assert_eq!(off.dot(AppIcon::Amber), None);
        assert_eq!(Unread::of(plain, true).title(None), "• Gelabber");
        for dot in [true, false] {
            let counted = Unread::of(
                Badge {
                    count: 3,
                    dot: true,
                },
                dot,
            );
            assert_eq!(
                counted,
                Unread {
                    count: 3,
                    any: true
                }
            );
        }
    }

    #[test]
    fn counted_messages_are_red_others_light() {
        let two = Unread {
            count: 2,
            any: true,
        };
        assert_eq!(two.dot(AppIcon::Light), Some(ALERT));
        assert_eq!(two.tooltip(), "Gelabber: 2 neue Nachrichten");
        let quiet = Unread {
            count: 0,
            any: true,
        };
        assert_eq!(quiet.dot(AppIcon::Amber), Some(UNREAD));
        assert_eq!(quiet.tooltip(), "Gelabber: ungelesene Nachrichten");
        assert_eq!(Unread::default().dot(AppIcon::Amber), None);
        assert_eq!(
            Unread {
                count: 1,
                any: true
            }
            .tooltip(),
            "Gelabber: 1 neue Nachricht"
        );
        // titleWith: the window title follows like the browser tab's.
        assert_eq!(two.title(None), "(2) Gelabber");
        assert_eq!(quiet.title(None), "• Gelabber");
        assert_eq!(Unread::default().title(None), "Gelabber");
        let many = Unread {
            count: 100,
            any: true,
        };
        assert_eq!(many.title(None), "(99+) Gelabber");
        assert_eq!(
            Unread {
                count: 99,
                any: true
            }
            .title(None),
            "(99) Gelabber"
        );
    }

    /// GEL-214: also after the icon's variant changed while the app runs.
    #[cfg(any(windows, target_os = "linux"))]
    #[test]
    fn the_tray_picture_is_the_chosen_app_icon_and_takes_the_dot() {
        let mut picture = Picture::app(AppIcon::Amber, 32).unwrap();
        for icon in AppIcon::ALL {
            let mut shown = Shown {
                icon,
                ..Shown::default()
            };
            let plain = picture.composed(&shown);
            assert_eq!(plain.len(), 32 * 32 * 4);
            assert_eq!(plain, Picture::app(icon, 32).unwrap().rgba, "{icon:?}");
            shown.unread.any = true;
            assert_ne!(picture.composed(&shown), plain, "{icon:?}");
        }
    }
}
