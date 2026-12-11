//! Opening a link in the system's browser or mail program: the one way the
//! app hands a URL to the OS. Only http, https and mailto pass, and the URL
//! never goes through a shell (a chat link's `&` must not start a command).
//! A click that the system could not hand over says so ([`open_link`]).

use gelabber_i18n::app as texts;

/// The schemes the app opens outside itself.
const SCHEMES: [&str; 3] = ["http", "https", "mailto"];

/// The URL as it may be opened, or why not.
fn checked(url: &str) -> Result<String, String> {
    let parsed = url::Url::parse(url.trim()).map_err(|e| format!("{url}: {e}"))?;
    if !SCHEMES.contains(&parsed.scheme()) {
        return Err(format!("{url}: only http, https and mailto links open")); // i18n-ok
    }
    Ok(parsed.into())
}

/// Opens `url` in the default browser (mail program for `mailto:`).
pub fn open_url(url: &str) -> Result<(), String> {
    hand_over(&checked(url)?)
}

/// A checked URL to the system, or to a test's [`testing::Recording`].
fn hand_over(url: &str) -> Result<(), String> {
    #[cfg(test)]
    if let Some(recorded) = testing::record(url) {
        return recorded;
    }
    launch(url)
}

/// Opens `url` from a click (GEL-270). A link the app does not open is
/// only logged; one the system could not hand to the browser or mail
/// program goes to the clipboard, and a toast says so.
pub fn open_link(ctx: &egui::Context, url: &str) {
    let url = match checked(url) {
        Ok(url) => url,
        Err(e) => {
            tracing::warn!("open url: {e}");
            return;
        }
    };
    let Err(e) = hand_over(&url) else { return };
    tracing::warn!("open url: {e}");
    let mut text = if url.starts_with("mailto:") {
        texts::open_mail_failed()
    } else {
        texts::open_browser_failed()
    }
    .to_owned();
    if crate::screens::chat::clipboard::copy(ctx, &url) {
        text.push(' ');
        text += texts::open_address_copied();
    }
    super::files::notice(ctx, text, true);
}

/// Tests: the URLs this thread opened instead of handing them to the OS.
#[cfg(test)]
pub(crate) mod testing {
    use std::cell::RefCell;

    /// The URLs kept, and whether the system is to refuse them.
    #[derive(Default)]
    struct Kept {
        urls: Vec<String>,
        failing: bool,
    }

    thread_local! {
        static OPENED: RefCell<Option<Kept>> = const { RefCell::new(None) };
    }

    /// Until the guard drops, this thread's opened URLs are kept, not opened.
    pub struct Recording(());

    impl Recording {
        pub fn start() -> Self {
            OPENED.with(|o| *o.borrow_mut() = Some(Kept::default()));
            Self(())
        }

        /// As [`Self::start`], with a system that cannot open them.
        pub fn failing() -> Self {
            OPENED.with(|o| {
                *o.borrow_mut() = Some(Kept {
                    failing: true,
                    ..Kept::default()
                })
            });
            Self(())
        }

        pub fn opened(&self) -> Vec<String> {
            OPENED
                .with(|o| o.borrow().as_ref().map(|k| k.urls.clone()))
                .unwrap_or_default()
        }
    }

    impl Drop for Recording {
        fn drop(&mut self) {
            OPENED.with(|o| *o.borrow_mut() = None);
        }
    }

    /// What the system said to a URL kept for a test; `None` outside one.
    pub(super) fn record(url: &str) -> Option<Result<(), String>> {
        OPENED.with(|o| {
            let mut kept = o.borrow_mut();
            let kept = kept.as_mut()?;
            kept.urls.push(url.to_owned());
            Some(if kept.failing {
                Err(format!("{url}: no opener"))
            } else {
                Ok(())
            })
        })
    }
}

/// The opener with the URL as its single, unquoted argument.
#[cfg(any(target_os = "linux", target_os = "macos", test))]
fn command(url: &str) -> std::process::Command {
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let mut command = std::process::Command::new(opener);
    command
        .arg(url)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null());
    command
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn launch(url: &str) -> Result<(), String> {
    let mut child = command(url).spawn().map_err(|e| format!("{url}: {e}"))?;
    // Reaped, so that each click leaves no zombie behind.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// ShellExecuteW as for the update's installer: the URL is the file, no cmd.
#[cfg(windows)]
fn launch(url: &str) -> Result<(), String> {
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let verb = wide("open");
    let file = wide(url);
    // SAFETY: NUL-terminated UTF-16 strings that outlive the call.
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    // Values up to 32 are errors.
    if result as isize <= 32 {
        return Err(format!("{url}: ShellExecuteW {}", result as isize));
    }
    Ok(())
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn launch(url: &str) -> Result<(), String> {
    Err(format!("{url}: no opener on this system")) // i18n-ok
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_and_mail_links_pass() {
        assert!(checked("https://example.com/a?b=c").is_ok());
        assert!(checked("http://example.com").is_ok());
        assert!(checked("mailto:a@example.com").is_ok());
        for refused in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "smb://host/share",
            "ms-settings:",
            "C:\\Windows\\System32\\calc.exe",
            "/usr/bin/xterm",
            "calc",
            "",
        ] {
            assert!(checked(refused).is_err(), "{refused}");
        }
    }

    #[test]
    fn an_ampersand_stays_inside_the_one_argument() {
        let url = checked("https://example.com/?a&calc|x^y%PATH%").unwrap();
        let command = command(&url);
        let args: Vec<_> = command.get_args().collect();
        assert_eq!(args.len(), 1);
        assert_eq!(
            args[0].to_str().unwrap(),
            "https://example.com/?a&calc|x^y%PATH%"
        );
    }

    thread_local! {
        static COPIED: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    }

    /// A context whose clipboard is [`COPIED`].
    fn copying() -> egui::Context {
        let ctx = egui::Context::default();
        crate::screens::chat::clipboard::set_copier(&ctx, |_, text| {
            COPIED.with(|c| c.borrow_mut().push(text.to_owned()));
            true
        });
        ctx
    }

    /// A browser or mail program that does not start: the address is on
    /// the clipboard and a toast says which program failed (GEL-270).
    #[test]
    fn a_link_the_system_cannot_open_goes_to_the_clipboard() {
        let ctx = copying();
        let opened = testing::Recording::failing();
        open_link(&ctx, "https://example.com/a?b=c");
        open_link(&ctx, "mailto:a@example.com");
        assert_eq!(
            opened.opened(),
            ["https://example.com/a?b=c", "mailto:a@example.com"]
        );
        assert_eq!(
            COPIED.with(|c| c.take()),
            ["https://example.com/a?b=c", "mailto:a@example.com"]
        );
        assert_eq!(
            crate::platform::files::take_notices(&ctx),
            [
                (
                    "Der Browser ließ sich nicht öffnen. Die Adresse ist in der Zwischenablage."
                        .to_owned(),
                    true
                ),
                (
                    "Das Mailprogramm ließ sich nicht öffnen. Die Adresse ist in der Zwischenablage."
                        .to_owned(),
                    true
                ),
            ]
        );
        // Without a clipboard the toast promises nothing about it.
        crate::screens::chat::clipboard::set_copier(&ctx, |_, _| false);
        open_link(&ctx, "https://example.com/");
        assert_eq!(
            crate::platform::files::take_notices(&ctx),
            [("Der Browser ließ sich nicht öffnen.".to_owned(), true)]
        );
    }

    /// A refused scheme is not the system's failure: nothing is copied and
    /// no toast shows; an opened link is quiet too.
    #[test]
    fn a_refused_or_opened_link_says_nothing() {
        let ctx = copying();
        let opened = testing::Recording::failing();
        open_link(&ctx, "file:///etc/passwd");
        assert!(opened.opened().is_empty());
        drop(opened);
        let opened = testing::Recording::start();
        open_link(&ctx, "https://example.com/");
        assert_eq!(opened.opened(), ["https://example.com/"]);
        assert!(COPIED.with(|c| c.take()).is_empty());
        assert!(crate::platform::files::take_notices(&ctx).is_empty());
    }
}
