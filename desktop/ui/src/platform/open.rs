//! Opening a link in the system's browser or mail program: the one way the
//! app hands a URL to the OS. Only http, https and mailto pass, and the URL
//! never goes through a shell (a chat link's `&` must not start a command).
//! A click that the system could not hand over says so ([`open_link`]).
//! A folder, a saved file and the file in its folder open the same way,
//! the path as the opener's one argument; a file that would run something
//! is never opened ([`opens`]).

use std::path::{Path, PathBuf};

use gelabber_i18n::app as texts;

use super::files::Notice;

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

/// Where the system lets an app at the microphone; `None` where it asks no
/// one.
const fn microphone_settings() -> Option<&'static str> {
    if cfg!(windows) {
        Some("ms-settings:privacy-microphone")
    } else if cfg!(target_os = "macos") {
        Some("x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone")
    } else {
        None
    }
}

/// Whether the system has a page of its settings for the microphone.
pub const fn has_microphone_settings() -> bool {
    microphone_settings().is_some()
}

/// Opens that page.
pub fn open_microphone_settings() {
    let failed = |e: String| tracing::warn!("open microphone settings: {e}");
    if let Some(page) = microphone_settings()
        && let Err(e) = hand_over(page, failed)
    {
        failed(e);
    }
}

/// Opens `folder` in the system's file manager; a toast names it where
/// that fails.
pub fn open_folder(ctx: &egui::Context, folder: &std::path::Path) {
    let say = {
        let (ctx, folder) = (ctx.clone(), folder.display().to_string());
        move |e: String| {
            tracing::warn!("open folder: {e}");
            super::files::notice(&ctx, Notice::Failed(texts::open_folder_failed(&folder)));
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

/// Kinds of file that run something when the system opens them: programs,
/// scripts, installers, shortcuts, launchers. A saved file of one of these
/// gets no "Öffnen" (GEL-267); in doubt a kind belongs here.
const RUNS: &[&str] = &[
    // Windows
    "exe",
    "msi",
    "msix",
    "msixbundle",
    "appx",
    "appxbundle",
    "appinstaller",
    "application",
    "bat",
    "cmd",
    "com",
    "scr",
    "pif",
    "cpl",
    "msc",
    "msp",
    "mst",
    "ps1",
    "psm1",
    "psd1",
    "ps1xml",
    "psc1",
    "vb",
    "vbs",
    "vbe",
    "js",
    "jse",
    "ws",
    "wsf",
    "wsh",
    "hta",
    "lnk",
    "url",
    "reg",
    "inf",
    "scf",
    "gadget",
    "chm",
    "settingcontent-ms",
    "appref-ms",
    "diagcab",
    "xbap",
    // Any system
    "jar",
    "jnlp",
    "py",
    "pyw",
    "pyz",
    "pl",
    "rb",
    "php",
    "lua",
    "tcl",
    // Unix
    "sh",
    "bash",
    "zsh",
    "fish",
    "csh",
    "ksh",
    "run",
    "bin",
    "out",
    "elf",
    "appimage",
    "desktop",
    "deb",
    "rpm",
    "flatpakref",
    "flatpak",
    "snap",
    "apk",
    // macOS
    "app",
    "command",
    "tool",
    "terminal",
    "workflow",
    "action",
    "pkg",
    "mpkg",
    "dmg",
    "prefpane",
    "scpt",
    "scptd",
    "applescript",
    "osax",
];

/// Whether opening `path` would only show the file, not run something:
/// not a kind of [`RUNS`] and, on Unix, without an executable bit.
pub fn opens(path: &Path) -> bool {
    let Some(name) = path.file_name().map(|n| n.to_string_lossy()) else {
        return false;
    };
    // Windows ignores dots and spaces at the end of a name.
    let name = name.trim_end_matches(['.', ' ']);
    let kind = name
        .rsplit_once('.')
        .map(|(_, kind)| kind.to_ascii_lowercase());
    !kind.is_some_and(|kind| RUNS.contains(&kind.as_str())) && !executable(path)
}

/// A file with an executable bit (Unix).
fn executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        false
    }
}

/// Opens the file at `path` with the program the system has for it, as
/// [`open_folder`] opens a folder: the path is the opener's one argument.
/// A relative path or one that [`opens`] refuses is only logged; where
/// nothing opened the file a toast says so.
pub fn open_file(ctx: &egui::Context, path: &Path) {
    if !path.is_absolute() || !opens(path) {
        tracing::warn!("open file: {} is not opened", path.display()); // i18n-ok
        return;
    }
    let say = {
        let (ctx, shown) = (ctx.clone(), path.display().to_string());
        move |e: String| {
            tracing::warn!("open file: {e}");
            super::files::notice(&ctx, Notice::Failed(texts::open_file_failed(&shown)));
        }
    };
    let opened = match path.to_str() {
        Some(path) => hand_over(path, say.clone()),
        None => Err(format!("{}: not UTF-8", path.display())), // i18n-ok
    };
    if let Err(e) = opened {
        say(e);
    }
}

/// Shows the file at `path` selected in the system's file manager where it
/// can (Linux: `org.freedesktop.FileManager1`, Windows: Explorer, macOS:
/// the Finder), else opens its folder.
pub fn show_in_folder(ctx: &egui::Context, path: &Path) {
    let Some(folder) = path.parent().filter(|_| path.is_absolute()) else {
        tracing::warn!("show file: {} is not shown", path.display()); // i18n-ok
        return;
    };
    let (ctx, path, folder) = (ctx.clone(), path.to_path_buf(), folder.to_path_buf());
    #[cfg(test)]
    if let Some(shown) = testing::record_shown(&path) {
        if !shown {
            open_folder(&ctx, &folder);
        }
        return;
    }
    select(ctx, path, folder);
}

/// `ShowItems` with the file's URI: the file manager opens its folder with
/// the file selected. False where no file manager answered on the session
/// bus, or on the bus at `bus` (tests).
#[cfg(target_os = "linux")]
fn show_items(bus: Option<&str>, path: &Path) -> bool {
    let Ok(uri) = url::Url::from_file_path(path) else {
        return false;
    };
    let builder = match bus {
        Some(address) => zbus::blocking::connection::Builder::address(address),
        None => zbus::blocking::connection::Builder::session(),
    };
    let Ok(conn) = builder.and_then(|b| b.build()) else {
        return false;
    };
    conn.call_method(
        Some("org.freedesktop.FileManager1"),
        "/org/freedesktop/FileManager1",
        Some("org.freedesktop.FileManager1"),
        "ShowItems",
        &(vec![uri.as_str()], ""),
    )
    .inspect_err(|e| tracing::debug!("show file: {e}"))
    .is_ok()
}

#[cfg(target_os = "linux")]
fn select(ctx: egui::Context, path: PathBuf, folder: PathBuf) {
    std::thread::spawn(move || {
        if !show_items(None, &path) {
            open_folder(&ctx, &folder);
        }
    });
}

/// `SHOpenFolderAndSelectItems` on a thread with its own COM apartment.
#[cfg(windows)]
fn select(ctx: egui::Context, path: PathBuf, folder: PathBuf) {
    std::thread::spawn(move || {
        if !explorer_select(&path) {
            open_folder(&ctx, &folder);
        }
    });
}

#[cfg(windows)]
fn explorer_select(path: &Path) -> bool {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
    use windows::Win32::UI::Shell::{ILCreateFromPathW, ILFree, SHOpenFolderAndSelectItems};
    use windows::core::HSTRING;
    // SAFETY: an apartment of this thread, ended below.
    if unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_err() {
        return false;
    }
    let wide = HSTRING::from(path.as_os_str());
    // SAFETY: the list is the shell's allocation, freed once used; the
    // string outlives the call.
    let selected = unsafe {
        let list = ILCreateFromPathW(&wide);
        let selected = !list.is_null() && SHOpenFolderAndSelectItems(list, None, 0).is_ok();
        if !list.is_null() {
            ILFree(Some(list));
        }
        selected
    };
    // SAFETY: pairs the successful CoInitializeEx above.
    unsafe { CoUninitialize() };
    selected
}

/// `open -R`: the Finder with the file selected.
#[cfg(target_os = "macos")]
fn select(ctx: egui::Context, path: PathBuf, folder: PathBuf) {
    let shown = path.display().to_string();
    let child = std::process::Command::new("open")
        .arg("-R")
        .arg(&path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .spawn();
    let fall_back = move |e: String| {
        tracing::warn!("show file: {e}");
        open_folder(&ctx, &folder);
    };
    match child {
        Ok(child) => {
            watch(child, shown, HAND_OVER, fall_back);
        }
        Err(e) => fall_back(format!("{shown}: {e}")),
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn select(ctx: egui::Context, _path: PathBuf, folder: PathBuf) {
    open_folder(&ctx, &folder);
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
    super::files::notice(ctx, Notice::Failed(text));
}

/// Tests: the URLs this thread opened instead of handing them to the OS.
#[cfg(test)]
pub(crate) mod testing {
    use std::cell::RefCell;

    /// `rest` ("Downloads/bericht.pdf") in a made-up home folder, as an
    /// absolute path of this system: `/home/lena`, on Windows
    /// `C:\Users\lena`.
    pub fn lena(rest: &str) -> std::path::PathBuf {
        let home = if cfg!(windows) {
            r"C:\Users\lena"
        } else {
            "/home/lena"
        };
        rest.split('/')
            .filter(|part| !part.is_empty())
            .fold(std::path::PathBuf::from(home), |path, part| path.join(part))
    }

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

    /// Whether the system showed a file kept for a test in its folder;
    /// `None` outside one. Kept as "show <path>".
    pub(super) fn record_shown(path: &std::path::Path) -> Option<bool> {
        record(&format!("show {}", path.display())).map(|r| r.is_ok())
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
                Notice::Failed(
                    "Der Browser ließ sich nicht öffnen. Die Adresse ist in der Zwischenablage."
                        .to_owned()
                ),
                Notice::Failed(
                    "Das Mailprogramm ließ sich nicht öffnen. Die Adresse ist in der Zwischenablage."
                        .to_owned()
                ),
            ]
        );
        // Without a clipboard the toast promises nothing about it.
        crate::screens::chat::clipboard::set_copier(&ctx, |_, _| false);
        open_link(&ctx, "https://example.com/");
        assert_eq!(
            crate::platform::files::take_notices(&ctx),
            [Notice::Failed(
                "Der Browser ließ sich nicht öffnen.".to_owned()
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

    /// GEL-267: "Öffnen" only for files that opening shows: no program,
    /// script, installer or shortcut, however its name is written.
    #[test]
    fn only_files_that_do_not_run_open() {
        for shown in [
            "/x/bericht.pdf",
            "/x/Foto.JPG",
            "/x/liste.txt",
            "/x/ohne",
            "/x/a.tar.gz",
        ] {
            assert!(opens(Path::new(shown)), "{shown}");
        }
        for runs in [
            "/x/setup.exe",
            "/x/SETUP.EXE",
            "/x/setup.exe.",
            "/x/setup.exe . ",
            "/x/start.bat",
            "/x/run.sh",
            "/x/spiel.desktop",
            "/x/Spiel.AppImage",
            "/x/link.lnk",
            "/x/Programm.app",
            "/x/a.pdf.ps1",
            "/x/.desktop.sh",
        ] {
            assert!(!opens(Path::new(runs)), "{runs}");
        }
    }

    /// On Unix a file with an executable bit runs whatever its name.
    #[cfg(unix)]
    #[test]
    fn an_executable_file_does_not_open() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!(
            "gelabber-opens-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("bericht.pdf");
        std::fs::write(&file, b"%PDF").unwrap();
        assert!(opens(&file));
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(!opens(&file));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A file goes to the system as the opener's one argument; one that
    /// runs, or a relative path, never does. Where nothing opened it a
    /// toast names it.
    #[test]
    fn a_file_opens_as_one_argument_or_says_it_did_not() {
        let ctx = copying();
        let shown = |path: &Path| path.display().to_string();
        let (report, report_shown) = (
            testing::lena("Bericht & Co.pdf"),
            testing::lena("bericht.pdf"),
        );
        let opened = testing::Recording::start();
        open_file(&ctx, &report);
        open_file(&ctx, &testing::lena("setup.exe"));
        open_file(&ctx, Path::new("bericht.pdf"));
        assert_eq!(opened.opened(), [shown(&report)]);
        assert!(crate::platform::files::take_notices(&ctx).is_empty());
        drop(opened);
        let opened = testing::Recording::failing();
        open_file(&ctx, &report_shown);
        assert_eq!(opened.opened(), [shown(&report_shown)]);
        assert_eq!(
            crate::platform::files::take_notices(&ctx),
            [Notice::Failed(format!(
                "Die Datei ließ sich nicht öffnen: {}",
                shown(&report_shown)
            ))]
        );
    }

    /// "Ordner öffnen" shows the file in its folder; where the system
    /// cannot, the folder opens, and a toast names it if that fails too.
    #[test]
    fn a_file_is_shown_in_its_folder_or_the_folder_opens() {
        let ctx = copying();
        let (file, home) = (testing::lena("bericht.pdf"), testing::lena(""));
        let show = format!("show {}", file.display());
        let opened = testing::Recording::start();
        show_in_folder(&ctx, &file);
        assert_eq!(opened.opened(), std::slice::from_ref(&show));
        drop(opened);
        let opened = testing::Recording::failing();
        show_in_folder(&ctx, &file);
        assert_eq!(opened.opened(), [show, home.display().to_string()]);
        assert_eq!(
            crate::platform::files::take_notices(&ctx),
            [Notice::Failed(format!(
                "Der Ordner ließ sich nicht öffnen: {}",
                home.display()
            ))]
        );
    }

    /// Linux: the file manager on the session bus gets the file's URI to
    /// show; without one `show_items` says so and the folder opens instead.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_file_manager_is_asked_to_show_the_file() {
        use std::sync::{Arc, Mutex};
        /// The URIs and startup id of each call.
        type Asked = Arc<Mutex<Vec<(Vec<String>, String)>>>;
        struct Fake(Asked);
        #[zbus::interface(name = "org.freedesktop.FileManager1")]
        impl Fake {
            fn show_items(&self, uris: Vec<String>, startup_id: String) {
                self.0.lock().unwrap().push((uris, startup_id));
            }
        }
        let Some((_daemon, address)) = crate::platform::testing::private_bus("show-items") else {
            return gelabber_testing::missing("dbus-daemon");
        };
        let path = Path::new("/home/lena/Bericht & Co.pdf");
        assert!(!show_items(Some(&address), path), "nobody answers");
        let asked = Asked::default();
        let _service = zbus::blocking::connection::Builder::address(address.as_str())
            .unwrap()
            .name("org.freedesktop.FileManager1")
            .unwrap()
            .serve_at("/org/freedesktop/FileManager1", Fake(asked.clone()))
            .unwrap()
            .build()
            .unwrap();
        assert!(show_items(Some(&address), path));
        assert_eq!(
            *asked.lock().unwrap(),
            [(
                vec!["file:///home/lena/Bericht%20&%20Co.pdf".to_owned()],
                String::new()
            )]
        );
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
            [Notice::Failed(
                "Der Browser ließ sich nicht öffnen. Die Adresse ist in der Zwischenablage."
                    .to_owned()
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
