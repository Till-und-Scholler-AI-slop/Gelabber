//! Windows: toast notifications, from the Tauri app's notify/toast.rs. The
//! app is not packaged, so Windows learns its name and icon from the
//! AppUserModelID's entry under `HKCU\Software\Classes\AppUserModelId`,
//! written at every start. A click arrives through the toast's `Activated`.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use windows::{
    Data::Xml::Dom::XmlDocument,
    Foundation::TypedEventHandler,
    UI::Notifications::{
        ToastDismissalReason, ToastDismissedEventArgs, ToastNotification, ToastNotificationManager,
        ToastNotifier,
    },
    core::{HSTRING, IInspectable, Ref},
};

use windows_sys::Win32::UI::Shell;

use super::{Callback, Notice, Report, matches, toast_xml};

/// All of the app's toasts are in one group; the tags tell them apart.
const GROUP: &str = "gelabber";
const APP_NAME: &str = "Gelabber";

pub struct Backend {
    aumid: HSTRING,
    notifier: ToastNotifier,
    shown: Arc<Mutex<HashMap<String, Shown>>>,
    /// Toast tags are at most 64 characters: each tag gets a short one.
    next: AtomicU32,
    report: Callback,
}

struct Shown {
    tag: HSTRING,
    toast: ToastNotification,
}

fn text(error: windows::core::Error) -> String {
    error.message()
}

impl Backend {
    pub fn start(report: Callback) -> Result<Self, String> {
        let aumid = crate::platform::paths::IDENTIFIER;
        register(aumid);
        let aumid = HSTRING::from(aumid);
        let notifier = ToastNotificationManager::CreateToastNotifierWithId(&aumid).map_err(text)?;
        // From an earlier run that did not end on its own.
        if let Ok(history) = ToastNotificationManager::History() {
            let _ = history.ClearWithId(&aumid);
        }
        let _ = std::fs::remove_dir_all(pictures_dir());
        Ok(Self {
            aumid,
            notifier,
            shown: Arc::default(),
            next: AtomicU32::new(1),
            report,
        })
    }
}

impl super::Backend for Backend {
    fn available(&self) -> bool {
        true
    }

    fn known(&self) -> Option<bool> {
        Some(true)
    }

    fn show(&self, notice: Notice) -> Result<(), String> {
        // A toast of an app without a package takes its picture from a file.
        let picture = notice
            .picture
            .as_deref()
            .and_then(|picture| picture.save(&pictures_dir()))
            .and_then(|file| url::Url::from_file_path(file).ok())
            .map(String::from);
        let xml = XmlDocument::new().map_err(text)?;
        xml.LoadXml(&HSTRING::from(toast_xml(
            &notice.title,
            &notice.body,
            picture.as_deref(),
        )))
        .map_err(text)?;
        let toast = ToastNotification::CreateToastNotification(&xml).map_err(text)?;
        let mut shown = self.shown.lock().map_err(|e| e.to_string())?;
        let tag = match shown.get(&notice.tag) {
            Some(earlier) => earlier.tag.clone(),
            None => HSTRING::from(format!("m{}", self.next.fetch_add(1, Ordering::Relaxed))),
        };
        // Same tag and group: Windows replaces the older toast.
        toast.SetTag(&tag).map_err(text)?;
        toast.SetGroup(&HSTRING::from(GROUP)).map_err(text)?;
        let clicked = {
            let (key, report, all) = (notice.tag.clone(), self.report.clone(), self.shown.clone());
            TypedEventHandler::new(move |toast: Ref<ToastNotification>, _: Ref<IInspectable>| {
                forget(&all, &key, toast.as_ref());
                report(Report::Clicked {
                    tag: key.clone(),
                    activation: None,
                });
                Ok(())
            })
        };
        toast.Activated(&clicked).map_err(text)?;
        let dismissed = {
            let (key, report, all) = (notice.tag.clone(), self.report.clone(), self.shown.clone());
            TypedEventHandler::new(
                move |toast: Ref<ToastNotification>, args: Ref<ToastDismissedEventArgs>| {
                    let canceled = args
                        .as_ref()
                        .and_then(|args| args.Reason().ok())
                        .is_some_and(|reason| reason == ToastDismissalReason::UserCanceled);
                    // Timed out, it stays in the notification centre, where
                    // the next one of its conversation replaces it.
                    if canceled && forget(&all, &key, toast.as_ref()) {
                        report(Report::Closed { tag: key.clone() });
                    }
                    Ok(())
                },
            )
        };
        toast.Dismissed(&dismissed).map_err(text)?;
        self.notifier.Show(&toast).map_err(text)?;
        shown.insert(notice.tag, Shown { tag, toast });
        Ok(())
    }

    fn close(&self, tag: &str, prefix: bool) {
        let Ok(mut shown) = self.shown.lock() else {
            return;
        };
        let history = ToastNotificationManager::History().ok();
        let group = HSTRING::from(GROUP);
        shown.retain(|key, toast| {
            if !matches(key, tag, prefix) {
                return true;
            }
            let _ = self.notifier.Hide(&toast.toast);
            if let Some(history) = &history {
                let _ = history.RemoveGroupedTagWithId(&toast.tag, &group, &self.aumid);
            }
            false
        });
    }

    fn clear(&self) {
        if let Ok(history) = ToastNotificationManager::History() {
            let _ = history.ClearWithId(&self.aumid);
        }
        if let Ok(mut shown) = self.shown.lock() {
            shown.clear();
        }
        let _ = std::fs::remove_dir_all(pictures_dir());
    }

    fn quiet(&self) -> bool {
        let mut state = 0;
        // SAFETY: the call writes one `QUERY_USER_NOTIFICATION_STATE` into
        // the local it is given.
        let shell = unsafe { Shell::SHQueryUserNotificationState(&mut state) } >= 0;
        (shell && holds_notifications(state)) || focus_assist().is_some_and(|p| p > 0)
    }
}

/// Whether the user asked Windows to hold notifications back: presentation
/// mode or quiet time. A full-screen game or app, a locked screen also hold
/// the banners, but nobody chose quiet there: in a game the cue is the only
/// sign of a message. Focus assist's rules for those cases count through
/// [`focus_assist`].
fn holds_notifications(state: Shell::QUERY_USER_NOTIFICATION_STATE) -> bool {
    matches!(
        state,
        Shell::QUNS_PRESENTATION_MODE | Shell::QUNS_QUIET_TIME
    )
}

/// Focus assist's profile (Windows 11: Do not disturb): 0 off, 1 priority
/// only, 2 alarms only. `SHQueryUserNotificationState` does not say it, so
/// it is read from the shell's WNF state, as other apps do; undocumented,
/// hence `None` where the read fails.
fn focus_assist() -> Option<u32> {
    /// `WNF_SHEL_QUIETHOURS_ACTIVE_PROFILE_CHANGED`.
    const STATE: u64 = 0x0D83_063E_A3BF_1C75;
    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtQueryWnfStateData(
            state_name: *const u64,
            type_id: *const std::ffi::c_void,
            explicit_scope: *const std::ffi::c_void,
            change_stamp: *mut u32,
            buffer: *mut std::ffi::c_void,
            buffer_size: *mut u32,
        ) -> i32;
    }
    let (mut stamp, mut profile, mut size) = (0u32, 0u32, 4u32);
    // SAFETY: the buffer is the four bytes of `profile`, and `size` says so.
    let status = unsafe {
        NtQueryWnfStateData(
            &STATE,
            std::ptr::null(),
            std::ptr::null(),
            &mut stamp,
            (&raw mut profile).cast(),
            &mut size,
        )
    };
    (status >= 0 && size == 4).then_some(profile)
}

/// Where the senders' pictures of this run's toasts are; emptied at the
/// start and the end of the app.
fn pictures_dir() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("{}-notify", crate::platform::paths::IDENTIFIER))
}

/// Drops the entry of `key` if it is still this toast, not a newer one;
/// true when it did.
fn forget(
    all: &Mutex<HashMap<String, Shown>>,
    key: &str,
    toast: Option<&ToastNotification>,
) -> bool {
    if let Ok(mut shown) = all.lock()
        && shown
            .get(key)
            .is_some_and(|entry| toast.is_none_or(|toast| *toast == entry.toast))
    {
        shown.remove(key);
        return true;
    }
    false
}

/// Name and icon of the app's toasts; the icon is the `icon.png` next to
/// the binary, else Windows shows a generic one.
fn register(aumid: &str) {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegSetKeyValueW};
    let wide = |text: &str| -> Vec<u16> { text.encode_utf16().chain(Some(0)).collect() };
    let key = wide(&format!(r"Software\Classes\AppUserModelId\{aumid}"));
    let set = |name: &str, value: &str| {
        let (wide_name, value) = (wide(name), wide(value));
        // SAFETY: NUL-terminated UTF-16 strings that outlive the call; the
        // size is the value's in bytes, with its NUL.
        let status = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                wide_name.as_ptr(),
                REG_SZ,
                value.as_ptr().cast(),
                (value.len() * 2) as u32,
            )
        };
        if status != 0 {
            tracing::warn!("notifications: registering {name} failed ({status})");
        }
    };
    set("DisplayName", APP_NAME);
    if let Some(icon) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("icon.png")))
        .filter(|icon| icon.is_file())
    {
        set("IconUri", &icon.display().to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GEL-247: the app's own cues stay quiet where the user asked Windows
    /// for quiet, and play where Windows only holds the banners on its own
    /// (a full-screen game, a locked screen).
    #[test]
    fn the_cues_stay_quiet_where_the_user_asked_windows_for_quiet() {
        for quiet in [Shell::QUNS_PRESENTATION_MODE, Shell::QUNS_QUIET_TIME] {
            assert!(holds_notifications(quiet), "{quiet}");
        }
        for open in [
            Shell::QUNS_ACCEPTS_NOTIFICATIONS,
            Shell::QUNS_APP,
            Shell::QUNS_NOT_PRESENT,
            Shell::QUNS_BUSY,
            Shell::QUNS_RUNNING_D3D_FULL_SCREEN,
        ] {
            assert!(!holds_notifications(open), "{open}");
        }
    }
}
