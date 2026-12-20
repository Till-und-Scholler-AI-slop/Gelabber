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

/// Opens `url` in the default browser (mail program for `mailto:`). An
/// opener that starts and then fails is only logged.
pub fn open_url(url: &str) -> Result<(), String> {
    hand_over(&checked(url)?, |e| tracing::warn!("open url: {e}"))
}

/// A checked URL to the system, or to a test's [`testing::Recording`].
/// `Err` when the opener did not start; `failed` hears of one that started
/// and then could not hand the URL over.
fn hand_over(url: &str, failed: impl FnOnce(String) + Send + 'static) -> Result<(), String> {
    #[cfg(test)]
    if let Some(recorded) = testing::record(url) {
        return recorded;
    }
    launch(url, failed)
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
    if let Err(e) = hand_over(&url, reporter(ctx, &url)) {
        cannot_open(ctx, &url, &e);
    }
}

/// Opens `folder` in the system's file manager; a toast names it where
/// that fails.
pub fn open_folder(ctx: &egui::Context, folder: &std::path::Path) {
    let say = {
        let (ctx, folder) = (ctx.clone(), folder.display().to_string());
        move |e: String| {
            tracing::warn!("open folder: {e}");
            super::files::notice(&ctx, texts::open_folder_failed(&folder), true);
        }
    };
    let opened = match folder.to_str() {
        Some(path) => hand_over(path, say.clone()),
        None => Err(format!("{}: not UTF-8", folder.display())), // i18n-ok
    };
    if let Err(e) = opened {
        say(e);
    }
}

/// [`cannot_open`] from the thread that watches the opener.
fn reporter(ctx: &egui::Context, url: &str) -> impl FnOnce(String) + Send + 'static {
    let ctx = ctx.clone();
    let url = url.to_owned();
    move |e| cannot_open(&ctx, &url, &e)
}

/// The address to the clipboard and a toast that says which program failed.
fn cannot_open(ctx: &egui::Context, url: &str, e: &str) {
    tracing::warn!("open url: {e}");
    let mut text = if url.starts_with("mailto:") {
        texts::open_mail_failed()
    } else {
        texts::open_browser_failed()
    }
    .to_owned();
    if crate::screens::chat::clipboard::copy(ctx, url) {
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
fn launch(url: &str, failed: impl FnOnce(String) + Send + 'static) -> Result<(), String> {
    let child = command(url).spawn().map_err(|e| format!("{url}: {e}"))?;
    watch(child, url.to_owned(), HAND_OVER, failed);
    Ok(())
}

/// How long after its start an opener that fails is one that could not
/// hand the URL over: `xdg-open` and `open` end as soon as the browser or
/// mail program has it, or fail at once when there is none. Some `xdg-open`
/// setups run the browser in their place; its exit, maybe hours later, says
/// nothing about the link.
#[cfg(any(target_os = "linux", target_os = "macos", all(test, unix)))]
const HAND_OVER: std::time::Duration = std::time::Duration::from_secs(5);

/// Waits for the opener off the UI thread, so that each click leaves no
/// zombie behind, and tells `failed` when it fails `within` its start.
#[cfg(any(target_os = "linux", target_os = "macos", all(test, unix)))]
fn watch(
    mut child: std::process::Child,
    url: String,
    within: std::time::Duration,
    failed: impl FnOnce(String) + Send + 'static,
) -> std::thread::JoinHandle<()> {
    let started = std::time::Instant::now();
    std::thread::spawn(move || match child.wait() {
        Ok(status) if !status.success() && started.elapsed() < within => {
            failed(format!("{url}: {status}"));
        }
        Ok(_) => {}
        Err(e) => tracing::warn!("open url: {url}: {e}"),
    })
}

/// ShellExecuteW as for the update's installer: the URL is the file, no cmd.
#[cfg(windows)]
fn launch(url: &str, _failed: impl FnOnce(String) + Send + 'static) -> Result<(), String> {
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
fn launch(url: &str, _failed: impl FnOnce(String) + Send + 'static) -> Result<(), String> {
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

    fn copied_id() -> egui::Id {
        egui::Id::unique("open-tests-copied")
    }

    /// A context whose clipboard is a list, also for copies from the
    /// thread that watches the opener.
    fn copying() -> egui::Context {
        let ctx = egui::Context::default();
        crate::screens::chat::clipboard::set_copier(&ctx, |ctx, text| {
            ctx.data_mut(|d| {
                d.get_temp_mut_or_default::<Vec<String>>(copied_id())
                    .push(text.to_owned())
            });
            true
        });
        ctx
    }

    /// What was copied since the last call.
    fn copied(ctx: &egui::Context) -> Vec<String> {
        ctx.data_mut(|d| std::mem::take(d.get_temp_mut_or_default::<Vec<String>>(copied_id())))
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
            copied(&ctx),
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

    #[test]
    fn a_folder_that_does_not_open_is_named() {
        let ctx = copying();
        let opened = testing::Recording::failing();
        open_folder(&ctx, std::path::Path::new("/home/lena/Gelabber & Co"));
        assert_eq!(opened.opened(), ["/home/lena/Gelabber & Co"]);
        assert_eq!(
            crate::platform::files::take_notices(&ctx),
            [(
                "Der Ordner ließ sich nicht öffnen: /home/lena/Gelabber & Co".to_owned(),
                true
            )]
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
        assert!(copied(&ctx).is_empty());
        assert!(crate::platform::files::take_notices(&ctx).is_empty());
    }

    /// An opener that starts but fails, as `xdg-open` without a browser:
    /// the address is on the clipboard and the toast shows (GEL-270).
    #[cfg(unix)]
    #[test]
    fn an_opener_that_fails_after_its_start_is_reported() {
        let ctx = copying();
        let url = "https://example.com/";
        let opener = std::process::Command::new("false").spawn().unwrap();
        watch(opener, url.to_owned(), HAND_OVER, reporter(&ctx, url))
            .join()
            .unwrap();
        assert_eq!(copied(&ctx), [url]);
        assert_eq!(
            crate::platform::files::take_notices(&ctx),
            [(
                "Der Browser ließ sich nicht öffnen. Die Adresse ist in der Zwischenablage."
                    .to_owned(),
                true
            )]
        );
    }

    /// An opener that succeeds, or a browser run in its place that ends
    /// with an error long after the click, says nothing.
    #[cfg(unix)]
    #[test]
    fn an_opener_that_succeeds_or_fails_late_says_nothing() {
        let ctx = copying();
        let url = "https://example.com/";
        for (program, within) in [("true", HAND_OVER), ("false", std::time::Duration::ZERO)] {
            let opener = std::process::Command::new(program).spawn().unwrap();
            watch(opener, url.to_owned(), within, reporter(&ctx, url))
                .join()
                .unwrap();
        }
        assert!(copied(&ctx).is_empty());
        assert!(crate::platform::files::take_notices(&ctx).is_empty());
    }
}
