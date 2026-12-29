//! Choosing files to open and where to save one, where the web has
//! `<input type=file>` and downloads. On Linux the FileChooser portal of
//! xdg-desktop-portal over zbus, then zenity or kdialog; on Windows the
//! system's open and save dialogs; on macOS `choose file`. Without any of
//! them the window's own picker lists the folders and has a path field,
//! and a save goes to the Downloads folder. A save says in a toast where
//! the file went, or why it did not.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gelabber_i18n::app as texts;
use gelabber_i18n::chat as texts_chat;
use parking_lot::Mutex;

/// What is asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mode {
    Open,
    OpenMany,
    /// Where to save a file suggested as `name`.
    Save {
        name: String,
    },
}

#[derive(Clone, Debug)]
pub struct Request {
    pub title: String,
    /// Named lists of glob patterns ("*.png") to choose between, the
    /// first chosen at the start; none for any file.
    pub filters: Vec<(String, Vec<String>)>,
    pub mode: Mode,
}

impl Request {
    /// One filter, named as the dialog.
    fn new(title: &str, filter: &[&str], mode: Mode) -> Self {
        let filters = if filter.is_empty() {
            Vec::new()
        } else {
            vec![(title.to_owned(), owned(filter))]
        };
        Self {
            title: title.to_owned(),
            filters,
            mode,
        }
    }
}

/// `patterns`, written in lower case, in both cases: not every chooser
/// matches a pattern regardless of case.
fn owned(patterns: &[&str]) -> Vec<String> {
    let upper = patterns.iter().map(|p| p.to_uppercase());
    let upper = upper.filter(|p| !patterns.contains(&p.as_str()));
    patterns
        .iter()
        .map(|p| (*p).to_owned())
        .chain(upper)
        .collect()
}

/// The pictures the chat shows (#574).
const PICTURES: &[&str] = &["*.jpg", "*.jpeg", "*.png", "*.gif", "*.webp"];

/// What a chooser said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    /// One path, or for [`Mode::OpenMany`] one or more.
    Chosen(Vec<PathBuf>),
    Cancelled,
    /// No chooser answered: ask in the window (save: the Downloads folder).
    InApp,
}

/// Where to look for choosers; tests point it at a private bus and at
/// programs that do not exist.
#[derive(Clone, Debug)]
pub struct Choosers {
    /// A bus address; the user's session bus when `None`.
    pub bus: Option<String>,
    pub portal: bool,
    /// The system's own dialogs (Windows).
    pub native: bool,
    /// Programs by name; empty for none. Not on Windows, where a bare name
    /// would run whatever `zenity.exe` the PATH or the folder holds.
    /// `osascript` runs `choose file`, for opening only.
    pub osascript: String,
    pub zenity: String,
    pub kdialog: String,
    /// Where a save goes without a dialog; the user's Downloads when `None`.
    pub downloads: Option<PathBuf>,
    /// Where the window's picker starts; the home folder when `None`.
    pub start: Option<PathBuf>,
}

impl Default for Choosers {
    fn default() -> Self {
        // `choose file` on macOS, zenity and kdialog on the other Unixes.
        let mac = cfg!(target_os = "macos");
        let unix = cfg!(unix) && !mac;
        let program = |name: &str, here: bool| if here { name } else { "" }.to_owned();
        Self {
            bus: None,
            portal: cfg!(target_os = "linux"),
            native: cfg!(windows),
            osascript: program("osascript", mac),
            zenity: program("zenity", unix),
            kdialog: program("kdialog", unix),
            downloads: None,
            start: None,
        }
    }
}

fn choosers_id() -> egui::Id {
    egui::Id::unique("gelabber-file-choosers")
}

/// The choosers `ctx` uses (tests set their own).
pub fn choosers(ctx: &egui::Context) -> Choosers {
    ctx.data(|d| d.get_temp::<Choosers>(choosers_id()))
        .unwrap_or_default()
}

pub fn set_choosers(ctx: &egui::Context, choosers: Choosers) {
    ctx.data_mut(|d| d.insert_temp(choosers_id(), choosers));
}

/// Asks the choosers in order, on the calling thread.
pub fn choose(choosers: &Choosers, request: &Request) -> Choice {
    #[cfg(target_os = "linux")]
    if choosers.portal
        && let Some(choice) = portal(choosers.bus.as_deref(), request)
    {
        return choice;
    }
    #[cfg(windows)]
    if choosers.native
        && let Some(choice) = native::dialog(request)
    {
        return choice;
    }
    for (program, args) in programs(choosers, request) {
        if program.is_empty() {
            continue;
        }
        match std::process::Command::new(&program).args(&args).output() {
            Ok(out) if out.status.success() => {
                let mut paths: Vec<PathBuf> = String::from_utf8_lossy(&out.stdout)
                    .lines()
                    .map(str::trim_end)
                    .filter(|l| !l.is_empty())
                    .map(PathBuf::from)
                    .collect();
                if request.mode != Mode::OpenMany {
                    paths.truncate(1);
                }
                return if paths.is_empty() {
                    Choice::Cancelled
                } else {
                    Choice::Chosen(paths)
                };
            }
            // Exit 1 is a cancelled dialog in all of them; anything else (no
            // display, a broken install) tries the next chooser.
            Ok(out) if out.status.code() == Some(1) => return Choice::Cancelled,
            Ok(_) | Err(_) => continue,
        }
    }
    Choice::InApp
}

/// The dialog programs to try, with their arguments for `request`.
fn programs(choosers: &Choosers, request: &Request) -> Vec<(String, Vec<String>)> {
    let title = request.title.clone();
    let many = request.mode == Mode::OpenMany;
    let mut programs = Vec::new();
    if !matches!(request.mode, Mode::Save { .. }) {
        let choose = if many {
            "set f to choose file with multiple selections allowed" // i18n-ok
        } else {
            "set f to {choose file}" // i18n-ok
        };
        let script = [
            choose,
            "set out to \"\"",                             // i18n-ok
            "repeat with x in f",                          // i18n-ok
            "set out to out & POSIX path of x & linefeed", // i18n-ok
            "end repeat",                                  // i18n-ok
            "out",
        ];
        let args = script
            .iter()
            .flat_map(|l| ["-e".to_owned(), (*l).to_owned()]);
        programs.push((choosers.osascript.clone(), args.collect()));
    }
    let (zenity, kdialog) = match &request.mode {
        Mode::Save { name } => {
            let suggested = downloads_dir(choosers)
                .map(|d| d.join(name))
                .unwrap_or_else(|| PathBuf::from(name))
                .to_string_lossy()
                .into_owned();
            (
                vec![
                    "--file-selection".into(),
                    "--save".into(),
                    "--confirm-overwrite".into(),
                    format!("--title={title}"),
                    format!("--filename={suggested}"),
                ],
                vec![
                    "--title".into(),
                    title,
                    "--getsavefilename".into(),
                    suggested,
                ],
            )
        }
        Mode::Open | Mode::OpenMany => {
            let mut zenity = vec!["--file-selection".into(), format!("--title={title}")];
            let mut kdialog = vec!["--title".into(), title];
            for (name, patterns) in &request.filters {
                zenity.push(format!("--file-filter={name} | {}", patterns.join(" ")));
            }
            if many {
                zenity.extend(["--multiple".into(), "--separator=\n".into()]);
                kdialog.extend(["--multiple".into(), "--separate-output".into()]);
            }
            kdialog.extend(["--getopenfilename".into(), ".".into()]);
            if !request.filters.is_empty() {
                // KDE's filter: "patterns|name", one per line.
                let filters: Vec<String> = request
                    .filters
                    .iter()
                    .map(|(name, patterns)| format!("{}|{name}", patterns.join(" ")))
                    .collect();
                kdialog.push(filters.join("\n"));
            }
            (zenity, kdialog)
        }
    };
    programs.push((choosers.zenity.clone(), zenity));
    programs.push((choosers.kdialog.clone(), kdialog));
    programs
}

/// `org.freedesktop.portal.FileChooser` OpenFile or SaveFile; `None` when
/// there is no portal (or no session bus) to ask.
#[cfg(target_os = "linux")]
fn portal(bus: Option<&str>, request: &Request) -> Option<Choice> {
    use std::collections::HashMap;
    use zbus::blocking::{MessageIterator, connection};
    use zbus::message::Type;
    use zbus::zvariant::{OwnedValue, Value};

    const DESKTOP: &str = "org.freedesktop.portal.Desktop";
    const PATH: &str = "/org/freedesktop/portal/desktop";
    const REQUEST: &str = "org.freedesktop.portal.Request";

    let builder = match bus {
        Some(address) => connection::Builder::address(address).ok()?,
        None => connection::Builder::session().ok()?,
    };
    let conn = builder.build().ok()?;
    let sender = conn
        .unique_name()?
        .trim_start_matches(':')
        .replace('.', "_");
    let token = "gelabber_file";
    let path = format!("{PATH}/request/{sender}/{token}");
    // Subscribed before the call, so the answer cannot come first.
    let rule = zbus::MatchRule::builder()
        .msg_type(Type::Signal)
        .interface(REQUEST)
        .ok()?
        .member("Response")
        .ok()?
        .path(path.as_str())
        .ok()?
        .build();
    let mut answers = MessageIterator::for_match_rule(rule, &conn, None).ok()?;
    let title = request.title.as_str();
    let filters: Vec<(String, Vec<(u32, String)>)> = request
        .filters
        .iter()
        .map(|(name, patterns)| {
            let globs = patterns.iter().map(|p| (0u32, p.clone())).collect();
            (name.clone(), globs)
        })
        .collect();
    let mut options: HashMap<&str, Value<'_>> = HashMap::from([
        ("handle_token", Value::from(token)),
        ("modal", Value::from(true)),
    ]);
    if let Some(first) = filters.first().cloned() {
        options.insert("filters", Value::from(filters.clone()));
        options.insert("current_filter", Value::from(first));
    }
    let method = match &request.mode {
        Mode::Open => "OpenFile",
        Mode::OpenMany => {
            options.insert("multiple", Value::from(true));
            "OpenFile"
        }
        Mode::Save { name } => {
            options.insert("current_name", Value::from(name.as_str()));
            "SaveFile"
        }
    };
    // No portal, or one without a file chooser: the next chooser.
    conn.call_method(
        Some(DESKTOP),
        PATH,
        Some("org.freedesktop.portal.FileChooser"),
        method,
        &("", title, options),
    )
    .ok()?;
    // The user may take their time; the portal always answers.
    let message = answers.next()?.ok()?;
    let (code, results): (u32, HashMap<String, OwnedValue>) = message.body().deserialize().ok()?;
    if code != 0 {
        return Some(Choice::Cancelled);
    }
    let uris = results
        .get("uris")
        .and_then(|v| Vec::<String>::try_from(v.try_clone().ok()?).ok())
        .unwrap_or_default();
    let mut paths: Vec<PathBuf> = uris
        .iter()
        .filter_map(|uri| url::Url::parse(uri).ok()?.to_file_path().ok())
        .collect();
    if request.mode != Mode::OpenMany {
        paths.truncate(1);
    }
    Some(if paths.is_empty() {
        Choice::Cancelled
    } else {
        Choice::Chosen(paths)
    })
}

/// The Windows open and save dialogs (IFileOpenDialog, IFileSaveDialog).
#[cfg(windows)]
mod native {
    use std::path::PathBuf;

    use windows::Win32::Foundation::ERROR_CANCELLED;
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance,
        CoInitializeEx, CoTaskMemFree, CoUninitialize,
    };
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{
        FOS_ALLOWMULTISELECT, FOS_FORCEFILESYSTEM, FOS_OVERWRITEPROMPT, FileOpenDialog,
        FileSaveDialog, IFileOpenDialog, IFileSaveDialog, IShellItem, SIGDN_FILESYSPATH,
    };
    use windows::core::{HSTRING, PCWSTR};

    use super::{Choice, Mode, Request};

    /// `None` when the dialog cannot be had: the window asks then.
    pub fn dialog(request: &Request) -> Option<Choice> {
        // SAFETY: an apartment of this (worker) thread, ended below after
        // every COM object of `run` is gone.
        let init =
            unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
        if init.is_err() {
            tracing::warn!("file dialog: {init:?}");
            return None;
        }
        // SAFETY: COM is initialized on this thread.
        let result = unsafe { run(request) };
        // SAFETY: pairs the successful CoInitializeEx above.
        unsafe { CoUninitialize() };
        match result {
            Ok(choice) => Some(choice),
            Err(e) if e.code() == ERROR_CANCELLED.to_hresult() => Some(Choice::Cancelled),
            Err(e) => {
                tracing::warn!("file dialog: {e}");
                None
            }
        }
    }

    unsafe fn path_of(item: &IShellItem) -> windows::core::Result<PathBuf> {
        // SAFETY: the name is the shell's allocation, freed once copied.
        unsafe {
            let name = item.GetDisplayName(SIGDN_FILESYSPATH)?;
            let path = String::from_utf16_lossy(name.as_wide());
            CoTaskMemFree(Some(name.0 as *const _));
            Ok(PathBuf::from(path))
        }
    }

    unsafe fn run(request: &Request) -> windows::core::Result<Choice> {
        let title = HSTRING::from(request.title.as_str());
        // SAFETY: COM calls on this thread's apartment; the strings outlive them.
        unsafe {
            if let Mode::Save { name } = &request.mode {
                let dialog: IFileSaveDialog =
                    CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?;
                dialog
                    .SetOptions(dialog.GetOptions()? | FOS_OVERWRITEPROMPT | FOS_FORCEFILESYSTEM)?;
                dialog.SetTitle(&title)?;
                dialog.SetFileName(&HSTRING::from(name.as_str()))?;
                dialog.Show(None)?;
                return Ok(Choice::Chosen(vec![path_of(&dialog.GetResult()?)?]));
            }
            let dialog: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            let mut options = dialog.GetOptions()? | FOS_FORCEFILESYSTEM;
            if request.mode == Mode::OpenMany {
                options |= FOS_ALLOWMULTISELECT;
            }
            dialog.SetOptions(options)?;
            dialog.SetTitle(&title)?;
            let named: Vec<(HSTRING, HSTRING)> = request
                .filters
                .iter()
                .map(|(name, patterns)| {
                    (
                        HSTRING::from(name.as_str()),
                        HSTRING::from(patterns.join(";")),
                    )
                })
                .collect();
            if !named.is_empty() {
                let filters: Vec<COMDLG_FILTERSPEC> = named
                    .iter()
                    .map(|(name, spec)| COMDLG_FILTERSPEC {
                        pszName: PCWSTR(name.as_ptr()),
                        pszSpec: PCWSTR(spec.as_ptr()),
                    })
                    .collect();
                dialog.SetFileTypes(&filters)?;
            }
            dialog.Show(None)?;
            let items = dialog.GetResults()?;
            let mut paths = Vec::new();
            for i in 0..items.GetCount()? {
                paths.push(path_of(&items.GetItemAt(i)?)?);
            }
            Ok(Choice::Chosen(paths))
        }
    }
}

/// Where a save goes without a dialog: the given folder, else the user's
/// Downloads (else home) folder.
fn downloads_dir(choosers: &Choosers) -> Option<PathBuf> {
    if let Some(dir) = &choosers.downloads {
        return Some(dir.clone());
    }
    let home = home()?;
    let downloads = var("XDG_DOWNLOAD_DIR")
        .filter(|_| !cfg!(windows))
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join("Downloads"));
    Some(if downloads.is_dir() { downloads } else { home })
}

fn var(name: &str) -> Option<std::ffi::OsString> {
    std::env::var_os(name).filter(|v| !v.is_empty())
}

/// The user's home folder.
fn home() -> Option<PathBuf> {
    if cfg!(windows) {
        var("USERPROFILE")
    } else {
        var("HOME")
    }
    .map(PathBuf::from)
}

/// `name` in `dir`, or `name (2)` and on when it is taken: no dialog asked
/// whether to replace it.
fn free_path(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let (stem, ext) = match name.split_once('.') {
        Some((stem, ext)) if !stem.is_empty() => (stem, format!(".{ext}")),
        _ => (name, String::new()),
    };
    (2..)
        .map(|n| dir.join(format!("{stem} ({n}){ext}")))
        .find(|p| !p.exists())
        .unwrap_or(first)
}

/// Writes `bytes` to a hidden file beside `path` and renames it: a write
/// that fails (a full disk) leaves no partial file under the chosen name.
/// The folder must exist, as for a plain write.
fn write_whole(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    static WRITES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = WRITES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    // Short: the chosen name may already be near the file system's limit.
    let partial = path.with_file_name(format!(".gelabber-{}-{n}.partial", std::process::id()));
    let written = std::fs::File::create(&partial).and_then(|mut out| {
        out.write_all(bytes)?;
        out.sync_all()
    });
    let done = written.and_then(|()| std::fs::rename(&partial, path));
    if done.is_err() {
        let _ = std::fs::remove_file(&partial);
    }
    done
}

/// What the app's toasts hear from off the UI thread: where a save went or
/// why not, a link or file the system could not open, a file to open now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    Info(String),
    Failed(String),
    /// A file saved here: the toast names it and offers to open it and its
    /// folder (GEL-267).
    Saved(PathBuf),
    /// A file fetched to open in the system's program for it (GEL-271),
    /// opened on the UI thread ([`super::open::open_file`]).
    Open(PathBuf),
}

type Notices = Arc<Mutex<Vec<Notice>>>;

fn notices_id() -> egui::Id {
    egui::Id::unique("gelabber-file-notices")
}

fn notices(ctx: &egui::Context) -> Notices {
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Notices>(notices_id()).clone())
}

/// The notices since the last call; the app shows them as toasts.
pub fn take_notices(ctx: &egui::Context) -> Vec<Notice> {
    ctx.data(|d| d.get_temp::<Notices>(notices_id()))
        .map(|n| std::mem::take(&mut *n.lock()))
        .unwrap_or_default()
}

/// Saves `bytes` where the user chooses (the web's download), off the UI
/// thread; without a dialog into the Downloads folder. A toast says where.
pub fn save(ctx: &egui::Context, title: &str, name: &str, bytes: Vec<u8>) {
    save_then(ctx, title, name, bytes, || {});
}

/// [`save`]; `saved` runs once the file is there.
pub fn save_then(
    ctx: &egui::Context,
    title: &str,
    name: &str,
    bytes: Vec<u8>,
    saved: impl FnOnce() + Send + 'static,
) {
    let notices = notices(ctx);
    save_to(ctx, title, name, move |path| {
        let notice = match write_whole(&path, &bytes) {
            Ok(()) => {
                saved();
                Notice::Saved(path)
            }
            Err(e) => {
                tracing::warn!("save {}: {e}", path.display());
                Notice::Failed(texts::file_not_saved(&e.to_string()))
            }
        };
        notices.lock().push(notice);
    });
}

/// Asks where to save a file suggested as `name`, off the UI thread;
/// without a dialog it is a free name in the Downloads folder. `then` gets
/// the path on the asking thread (the data export writes the file itself);
/// nothing happens when it was cancelled.
pub fn save_to(
    ctx: &egui::Context,
    title: &str,
    name: &str,
    then: impl FnOnce(PathBuf) + Send + 'static,
) {
    let ctx = ctx.clone();
    // Only the last part of `name`: a path in it must not leave the folder.
    let Some(name) = Path::new(name)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
    else {
        tracing::warn!("save: {name:?} is no file name");
        notices(&ctx)
            .lock()
            .push(Notice::Failed(texts::file_save_no_name().into()));
        ctx.request_repaint();
        return;
    };
    let request = Request::new(title, &[], Mode::Save { name: name.clone() });
    let choosers = choosers(&ctx);
    let notices = notices(&ctx);
    std::thread::spawn(move || {
        let target = match choose(&choosers, &request) {
            Choice::Chosen(paths) => paths.into_iter().next(),
            Choice::Cancelled => None,
            Choice::InApp => match downloads_dir(&choosers) {
                Some(dir) => Some(free_path(&dir, &name)),
                None => {
                    let e = texts::file_no_downloads();
                    notices
                        .lock()
                        .push(Notice::Failed(texts::file_not_saved(e)));
                    None
                }
            },
        };
        if let Some(path) = target {
            then(path);
        }
        ctx.request_repaint();
    });
}

/// A toast from off the UI thread: a file saved by other means than
/// [`save`] (the data export's download), a link that did not open.
pub fn notice(ctx: &egui::Context, notice: Notice) {
    notices(ctx).lock().push(notice);
    ctx.request_repaint();
}

/// A file the user picked: its bytes and name, or `None` when nothing was
/// chosen (the slot of `pick_file` in the settings).
pub type Picked = Arc<Mutex<Option<Option<(Vec<u8>, String)>>>>;

/// Files chosen to attach, once the chooser closed; empty when none.
pub type PickedMany = Arc<Mutex<Option<Vec<PathBuf>>>>;

/// Reads `path` for a slot: the bytes and the file name; a notice says when
/// it cannot be read.
fn read(ctx: &egui::Context, path: &Path) -> Option<(Vec<u8>, String)> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    match std::fs::read(path) {
        Ok(bytes) => Some((bytes, name)),
        Err(e) => {
            tracing::warn!("chosen file: {e}");
            notice(ctx, Notice::Failed(texts::file_cannot_open().into()));
            None
        }
    }
}

/// Takes the path the window's picker was given, or `None`.
type Done = Box<dyn FnOnce(Option<PathBuf>) + Send>;

/// A choice that ended in the window: its picker's state.
struct InApp {
    title: String,
    /// The path field.
    path: String,
    /// The file last clicked in the list, while the field still names it:
    /// its path as it is, also where it is no valid text.
    clicked: Option<PathBuf>,
    error: Option<String>,
    browser: Browser,
    done: Option<Done>,
}

fn in_app_id() -> egui::Id {
    egui::Id::unique("gelabber-file-path-field")
}

/// One entry of a folder the window's picker lists.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    name: String,
    path: PathBuf,
    /// A file's size; `None` for a folder.
    size: Option<u64>,
}

/// A folder's entries, as the thread reading them left them.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Listing {
    Loading,
    Read(Vec<Entry>),
    Unreadable,
}

/// The folder the window's picker shows. It is read on a thread: a folder
/// on a network mount must not stop the window.
struct Browser {
    folder: PathBuf,
    listing: Arc<Mutex<Listing>>,
}

impl Browser {
    fn at(ctx: &egui::Context, folder: PathBuf) -> Self {
        let listing = Arc::new(Mutex::new(Listing::Loading));
        let (out, ctx, dir) = (listing.clone(), ctx.clone(), folder.clone());
        let read = move || {
            *out.lock() = list(&dir).map_or(Listing::Unreadable, Listing::Read);
            ctx.request_repaint();
        };
        if let Err(e) = std::thread::Builder::new()
            .name("gelabber-list-folder".into())
            .spawn(read)
        {
            tracing::warn!("list a folder: no thread: {e}");
            *listing.lock() = Listing::Unreadable;
        }
        Self { folder, listing }
    }
}

/// The entries of `folder` that are not hidden: folders first, then files,
/// each by name regardless of case. A link counts as what it points to.
fn list(folder: &Path) -> std::io::Result<Vec<Entry>> {
    let mut entries: Vec<Entry> = std::fs::read_dir(folder)?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            let meta = std::fs::metadata(&path).ok()?;
            let size = (!meta.is_dir()).then_some(meta.len());
            (!hidden(&name, &meta)).then_some(Entry { name, path, size })
        })
        .collect();
    entries.sort_by_cached_key(|e| (e.size.is_some(), e.name.to_lowercase()));
    Ok(entries)
}

/// Hidden: a leading dot (also on Windows, where a home folder holds
/// `.ssh` and `.cargo`), and on Windows the hidden attribute.
fn hidden(name: &str, meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    let attribute = {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
        meta.file_attributes() & FILE_ATTRIBUTE_HIDDEN != 0
    };
    #[cfg(not(windows))]
    let attribute = {
        let _ = meta;
        false
    };
    attribute || name.starts_with('.')
}

/// Where the window's picker starts.
fn start_dir(choosers: &Choosers) -> PathBuf {
    choosers
        .start
        .clone()
        .or_else(home)
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from(std::path::MAIN_SEPARATOR_STR))
}

/// Why the window picks and no dialog of the system does.
fn no_dialog() -> &'static str {
    if cfg!(windows) {
        texts::file_no_dialog_windows()
    } else if cfg!(target_os = "macos") {
        texts::file_no_dialog_macos()
    } else {
        texts::file_no_dialog_linux()
    }
}

/// Asks off the UI thread; `done` gets the paths (empty when none), from the
/// chooser or from the window's picker.
fn open(ctx: &egui::Context, request: Request, done: impl FnOnce(Vec<PathBuf>) + Send + 'static) {
    let ctx = ctx.clone();
    let choosers = choosers(&ctx);
    std::thread::spawn(move || {
        match choose(&choosers, &request) {
            Choice::Chosen(paths) => done(paths),
            Choice::Cancelled => done(Vec::new()),
            Choice::InApp => {
                let field = InApp {
                    title: request.title,
                    path: String::new(),
                    clicked: None,
                    error: None,
                    browser: Browser::at(&ctx, start_dir(&choosers)),
                    done: Some(Box::new(move |path| done(path.into_iter().collect()))),
                };
                ctx.data_mut(|d| d.insert_temp(in_app_id(), Arc::new(Mutex::new(Some(field)))));
            }
        }
        ctx.request_repaint();
    });
}

/// Opens the file chooser for one file; `slot` fills with the file, or `None`.
pub fn pick(ctx: &egui::Context, title: &str, filter: &[&str], slot: Picked) {
    let request = Request::new(title, filter, Mode::Open);
    let reading = ctx.clone();
    open(ctx, request, move |paths| {
        *slot.lock() = Some(paths.first().and_then(|p| read(&reading, p)));
    });
}

/// Opens the file chooser for any number of files: any file, or only
/// pictures (#574).
pub fn pick_many(ctx: &egui::Context, title: &str) -> PickedMany {
    let slot: PickedMany = Arc::default();
    let out = slot.clone();
    open(ctx, attach_request(title), move |paths| {
        *out.lock() = Some(paths);
    });
    slot
}

fn attach_request(title: &str) -> Request {
    Request {
        title: title.to_owned(),
        filters: vec![
            (texts_chat::composer_filter_all().to_owned(), owned(&["*"])),
            (
                texts_chat::composer_filter_pictures().to_owned(),
                owned(PICTURES),
            ),
        ],
        mode: Mode::OpenMany,
    }
}

type Shared = Arc<Mutex<Option<InApp>>>;

/// What was done in the picker's list.
enum Act {
    Enter(PathBuf),
    Click(PathBuf),
    /// A double click on a file.
    Open(PathBuf),
}

/// A row of the list.
const ROW: f32 = 30.0;
/// The list's height: ten rows.
const LIST: f32 = 10.0 * ROW;

/// The window's picker, when a choice fell through to it: why, the
/// folder with "Hoch", its entries, the path field. The app calls it every
/// frame.
pub fn show_in_app(ctx: &egui::Context) {
    let Some(shared) = ctx.data(|d| d.get_temp::<Shared>(in_app_id())) else {
        return;
    };
    let mut guard = shared.lock();
    let Some(field) = guard.as_mut() else {
        drop(guard);
        ctx.data_mut(|d| d.remove::<Shared>(in_app_id()));
        return;
    };
    let (cancel, submit) = (std::cell::Cell::new(false), std::cell::Cell::new(false));
    let title = field.title.clone();
    let error = field.error.clone();
    let folder = field.browser.folder.clone();
    let listing = field.browser.listing.lock().clone();
    let clicked = field.clicked.clone();
    let path = &mut field.path;
    let placeholder = if cfg!(windows) {
        texts::file_path_placeholder_windows()
    } else {
        texts::file_path_placeholder()
    };
    let output = crate::widgets::Modal::new("file-path", &title)
        .width(crate::widgets::ModalWidth::Wide)
        .show(
            ctx,
            |ui| {
                let reason = crate::screens::settings::controls::hint(ui, no_dialog());
                let reason = ui.interact(
                    reason,
                    egui::Id::unique("gelabber-file-picker-reason"),
                    egui::Sense::hover(),
                );
                crate::widgets::announce(&reason, egui::Role::Label, no_dialog());
                ui.add_space(12.0);
                let mut act = folder_row(ui, &folder);
                ui.add_space(8.0);
                act = act.or(entries(ui, &listing, clicked.as_deref()));
                ui.add_space(12.0);
                let input = crate::widgets::TextField::new("file-path", path)
                    .label(texts::file_path_label())
                    .placeholder(placeholder)
                    .autofocus(true)
                    .error(error.as_deref())
                    .show(ui);
                if input.submitted {
                    submit.set(true);
                }
                (input.response.changed(), act)
            },
            Some(&mut |ui: &mut egui::Ui| {
                crate::screens::shell::overlays::row(ui, 36.0, 8.0, |ui| {
                    if ui
                        .add(crate::widgets::Button::new(gelabber_i18n::common::cancel()).ghost())
                        .clicked()
                    {
                        cancel.set(true);
                    }
                    if ui
                        .add(crate::widgets::Button::new(texts::file_open()).primary())
                        .clicked()
                    {
                        submit.set(true);
                    }
                });
            }),
        );
    let (changed, act) = output.inner;
    if changed {
        field.error = None;
        field.clicked = None;
    }
    let mut done = None;
    match act {
        Some(Act::Enter(folder)) => enter(ctx, field, folder),
        Some(Act::Click(file)) => {
            field.path = file.display().to_string();
            field.clicked = Some(file);
            field.error = None;
        }
        Some(Act::Open(file)) => done = opens(field, file).map(Some),
        None => {}
    }
    if output.close_requested || cancel.get() {
        done = Some(None);
    } else if submit.get() {
        done = match typed(field) {
            Typed::File(file) => opens(field, file).map(Some),
            Typed::Folder(folder) => {
                enter(ctx, field, folder);
                None
            }
        };
    }
    if let Some(result) = done {
        if let Some(finish) = field.done.take() {
            finish(result);
        }
        *guard = None;
    }
}

/// Shows `folder` in the list, from the top; the field starts empty.
fn enter(ctx: &egui::Context, field: &mut InApp, folder: PathBuf) {
    field.browser = Browser::at(ctx, folder);
    field.path.clear();
    field.clicked = None;
    field.error = None;
}

/// "Hoch" and the folder shown.
fn folder_row(ui: &mut egui::Ui, folder: &Path) -> Option<Act> {
    let c = crate::theme::Theme::of(ui.ctx()).c;
    let parent = folder.parent().map(Path::to_path_buf);
    let mut act = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let up = crate::widgets::Button::new(texts::file_up())
            .small()
            .disabled(parent.is_none());
        if ui.add(up).clicked() {
            act = parent.map(Act::Enter);
        }
        let shown = folder.display().to_string();
        let text = crate::text::Block::single(ui, &shown, crate::text::UI, c.muted);
        let (rect, response) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 28.0), egui::Sense::hover());
        // The folder's end is what tells it apart.
        let left = (rect.right() - text.width()).min(rect.left());
        text.paint(
            &ui.painter().with_clip_rect(rect),
            egui::pos2(left, rect.center().y - text.height() / 2.0),
        );
        crate::widgets::announce(&response, egui::Role::Label, &shown);
    });
    act
}

/// The folder's entries, or why there are none.
fn entries(ui: &mut egui::Ui, listing: &Listing, clicked: Option<&Path>) -> Option<Act> {
    let theme = crate::theme::Theme::of(ui.ctx());
    let c = theme.c;
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), LIST), egui::Sense::hover());
    ui.painter().rect_stroke(
        rect,
        crate::theme::corner(theme.radius.sm),
        crate::widgets::line(ui.ctx(), c.border),
        egui::StrokeKind::Inside,
    );
    let inner = rect.shrink(1.0);
    let note = match listing {
        Listing::Loading => Some(gelabber_i18n::common::loading()),
        Listing::Unreadable => Some(texts::file_folder_unreadable()),
        Listing::Read(entries) if entries.is_empty() => Some(texts::file_folder_empty()),
        Listing::Read(_) => None,
    };
    if let Some(note) = note {
        let mut child =
            ui.new_child(egui::UiBuilder::new().max_rect(inner.shrink2(egui::vec2(12.0, 10.0))));
        let shown = crate::screens::settings::controls::hint(&mut child, note);
        let shown = child.interact(
            shown,
            egui::Id::unique("gelabber-file-picker-note"),
            egui::Sense::hover(),
        );
        crate::widgets::announce(&shown, egui::Role::Label, note);
        return None;
    }
    let Listing::Read(entries) = listing else {
        return None;
    };
    let mut act = None;
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
    egui::ScrollArea::vertical()
        .id_salt("gelabber-file-list")
        .auto_shrink([false, false])
        .show_rows(&mut child, ROW, entries.len(), |ui, rows| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for entry in &entries[rows] {
                let selected = entry.size.is_some() && clicked == Some(entry.path.as_path());
                let response = entry_row(ui, entry, selected);
                let path = || entry.path.clone();
                if entry.size.is_none() && response.clicked() {
                    act = Some(Act::Enter(path()));
                } else if response.double_clicked() {
                    act = Some(Act::Open(path()));
                } else if response.clicked() {
                    act = Some(Act::Click(path()));
                }
            }
        });
    act
}

/// One entry: a folder with a chevron, a file with its size.
fn entry_row(ui: &mut egui::Ui, entry: &Entry, selected: bool) -> egui::Response {
    let theme = crate::theme::Theme::of(ui.ctx());
    let c = theme.c;
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW), egui::Sense::click());
    crate::widgets::announce(&response, egui::Role::Button, &entry.name);
    let fill = if selected {
        c.selected
    } else if response.hovered() {
        c.hover
    } else {
        egui::Color32::TRANSPARENT
    };
    let row = rect.shrink2(egui::vec2(4.0, 1.0));
    ui.painter()
        .rect_filled(row, crate::theme::corner(theme.radius.sm), fill);
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring_edge(ui.painter(), row, 5.0, &theme);
    }
    let mut right = row.right() - 10.0;
    match entry.size {
        None => {
            right -= 14.0;
            crate::icons::paint_turned(
                ui.painter(),
                crate::icons::Icon::Chevron,
                egui::pos2(right, row.center().y - 7.0),
                14.0,
                c.muted,
                3,
            );
        }
        Some(size) => {
            let size = crate::rules::format_size(size);
            let size = crate::text::Block::single(ui, &size, crate::text::META, c.muted);
            right -= size.width();
            size.paint(
                ui.painter(),
                egui::pos2(right, row.center().y - size.height() / 2.0),
            );
        }
    }
    let weight = if entry.size.is_none() { 600.0 } else { 400.0 };
    let name = crate::text::Block::single(ui, &entry.name, crate::text::UI.weight(weight), c.text);
    let clip = egui::Rect::from_min_max(row.min, egui::pos2(right - 10.0, row.max.y));
    name.paint(
        &ui.painter().with_clip_rect(clip.intersect(ui.clip_rect())),
        egui::pos2(row.left() + 8.0, row.center().y - name.height() / 2.0),
    );
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response
}

/// What the path field names.
enum Typed {
    File(PathBuf),
    /// A folder: the list goes there.
    Folder(PathBuf),
}

fn typed(field: &InApp) -> Typed {
    if let Some(clicked) = &field.clicked {
        return Typed::File(clicked.clone());
    }
    let typed = field.path.trim();
    let path = typed
        .strip_prefix("~/")
        .and_then(|rest| home().map(|h| h.join(rest)))
        .unwrap_or_else(|| PathBuf::from(typed));
    if !typed.is_empty() && path.is_dir() {
        Typed::Folder(path)
    } else {
        Typed::File(path)
    }
}

/// `path` when it is a file that opens, else the field's error.
fn opens(field: &mut InApp, path: PathBuf) -> Option<PathBuf> {
    if path.is_file() && std::fs::File::open(&path).is_ok() {
        Some(path)
    } else {
        field.error = Some(texts::file_cannot_open().into());
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nothing() -> Choosers {
        Choosers {
            bus: None,
            portal: false,
            native: false,
            osascript: "gelabber-test-no-osascript".into(),
            zenity: "gelabber-test-no-zenity".into(),
            kdialog: "gelabber-test-no-kdialog".into(),
            downloads: None,
            start: None,
        }
    }

    fn image(mode: Mode) -> Request {
        Request::new("Bild", &["*.png"], mode)
    }

    /// GEL-843: a camera's `IMG_0001.JPG` shows in every picker, also where
    /// the chooser tells upper from lower case.
    #[test]
    fn pictures_with_an_upper_case_ending_can_be_chosen() {
        let pictures = &crate::screens::settings::controls::IMAGE_FILTER;
        let feedback = &crate::screens::feedback::dialog::FILTER;
        let mut asked = attach_request("Datei anhängen");
        // Its first filter takes any file.
        asked.filters.remove(0);
        for request in [
            Request::new("Bild", pictures, Mode::Open),
            Request::new("Bild", feedback, Mode::Open),
            asked,
        ] {
            let programs = programs(&nothing(), &request);
            let zenity = &programs
                .iter()
                .find(|(p, _)| p.contains("zenity"))
                .unwrap()
                .1;
            let filter = zenity
                .iter()
                .find(|a| a.starts_with("--file-filter="))
                .unwrap();
            let shown: Vec<&str> = filter.split(' ').collect();
            for ending in ["*.jpg", "*.JPG", "*.JPEG", "*.png", "*.PNG", "*.WEBP"] {
                let times = shown.iter().filter(|p| **p == ending).count();
                assert_eq!(times, 1, "{ending} in {filter}");
            }
        }
    }

    /// Without a portal on the bus and without the programs: the window.
    #[test]
    fn without_choosers_the_window_asks() {
        #[cfg(target_os = "linux")]
        {
            let Some((_daemon, address)) = crate::platform::testing::private_bus("files-none")
            else {
                return gelabber_testing::missing("dbus-daemon");
            };
            let choosers = Choosers {
                bus: Some(address),
                portal: true,
                ..nothing()
            };
            assert_eq!(choose(&choosers, &image(Mode::Open)), Choice::InApp);
        }
        assert_eq!(choose(&nothing(), &image(Mode::Open)), Choice::InApp);
        // A program that ran and found nothing chosen: cancelled, no field.
        let cancelled = Choosers {
            zenity: "false".into(),
            ..nothing()
        };
        assert_eq!(choose(&cancelled, &image(Mode::Open)), Choice::Cancelled);
        // One that failed otherwise (here grep on zenity's options, exit 2
        // with GNU and BSD grep alike; BSD ls exits 1): the next chooser,
        // and at the end the window.
        let broken = Choosers {
            zenity: "grep".into(),
            ..nothing()
        };
        assert_eq!(choose(&broken, &image(Mode::Open)), Choice::InApp);
        let chosen = Choosers {
            zenity: "echo".into(),
            ..nothing()
        };
        assert!(matches!(
            choose(&chosen, &image(Mode::Open)),
            Choice::Chosen(_)
        ));
    }

    /// A program that prints `lines` and exits 0, as a chooser does.
    ///
    /// A shell writes it, not the test process: a file this process holds
    /// open for writing is also open in every child that another test
    /// spawns meanwhile, until that child execs, and running the program
    /// then fails with "Text file busy", which `choose` takes for a
    /// missing chooser (GEL-499).
    #[cfg(unix)]
    fn chooser_printing(dir: &Path, lines: &str) -> String {
        let program = dir.join("chooser");
        let written = std::process::Command::new("/bin/sh")
            .args(["-c", r#"printf '%s' "$1" > "$2" && chmod 755 "$2""#, "sh"])
            .arg(format!("#!/bin/sh\nprintf '{lines}'\n"))
            .arg(&program)
            .status()
            .unwrap();
        assert!(written.success(), "{written}");
        program.to_string_lossy().into_owned()
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "gelabber-files-{name}-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// "Datei anhängen" takes every file the chooser names.
    #[cfg(unix)]
    #[test]
    fn many_files_come_back_from_the_chooser() {
        let dir = temp("many");
        let chosen = Choosers {
            zenity: chooser_printing(&dir, "/tmp/a.txt\\n/tmp/b c.png\\n"),
            ..nothing()
        };
        assert_eq!(
            choose(
                &chosen,
                &Request::new("Datei anhängen", &[], Mode::OpenMany)
            ),
            Choice::Chosen(vec!["/tmp/a.txt".into(), "/tmp/b c.png".into()])
        );
        // One file asked for: the first only.
        assert_eq!(
            choose(&chosen, &image(Mode::Open)),
            Choice::Chosen(vec!["/tmp/a.txt".into()])
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A drive that is gone or a file without the right to read it: said,
    /// not taken for a cancelled choice.
    #[cfg(unix)]
    #[test]
    fn a_chosen_file_that_cannot_be_read_is_said() {
        let dir = temp("unreadable");
        let gone = dir.join("weg.png").display().to_string();
        let ctx = egui::Context::default();
        set_choosers(
            &ctx,
            Choosers {
                zenity: chooser_printing(&dir, &format!("{gone}\\n")),
                ..nothing()
            },
        );
        let slot: Picked = Arc::default();
        pick(&ctx, "Bild hochladen", &["*.png"], slot.clone());
        crate::app::testkit::eventually("the choice", || slot.lock().is_some());
        assert_eq!(slot.lock().take(), Some(None));
        let _ = std::fs::remove_dir_all(&dir);
        let said = Notice::Failed("Diese Datei lässt sich nicht öffnen.".into());
        assert_eq!(take_notices(&ctx), [said]);
    }

    fn saved(ctx: &egui::Context) -> Vec<Notice> {
        loop {
            let notices = take_notices(ctx);
            if !notices.is_empty() {
                return notices;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    /// Without a dialog the file goes to Downloads under a name not taken,
    /// and a toast says where; one that cannot be written says why.
    #[test]
    fn a_save_without_a_dialog_lands_in_downloads_and_says_so() {
        let dir = temp("save");
        std::fs::write(dir.join("theme.json"), b"old").unwrap();
        let ctx = egui::Context::default();
        set_choosers(
            &ctx,
            Choosers {
                downloads: Some(dir.clone()),
                ..nothing()
            },
        );
        save(&ctx, "Theme exportieren", "theme.json", b"new".to_vec());
        let target = dir.join("theme (2).json");
        assert_eq!(saved(&ctx), vec![Notice::Saved(target.clone())]);
        assert_eq!(std::fs::read(&target).unwrap(), b"new");
        assert_eq!(std::fs::read(dir.join("theme.json")).unwrap(), b"old");
        // Written beside it and renamed: nothing else is left.
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
        set_choosers(
            &ctx,
            Choosers {
                downloads: Some(dir.join("fehlt")),
                ..nothing()
            },
        );
        save(&ctx, "Theme exportieren", "theme.json", b"new".to_vec());
        let notices = saved(&ctx);
        assert!(
            matches!(&notices[..], [Notice::Failed(text)] if text.starts_with("Datei nicht gespeichert.")),
            "{notices:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A suggested name is only a name: a path in it stays out of the folder.
    #[test]
    fn a_save_never_leaves_the_folder_by_its_name() {
        let dir = temp("save-name");
        let inner = dir.join("downloads");
        std::fs::create_dir_all(&inner).unwrap();
        let ctx = egui::Context::default();
        set_choosers(
            &ctx,
            Choosers {
                downloads: Some(inner.clone()),
                ..nothing()
            },
        );
        save(&ctx, "Export", "../evil.json", b"x".to_vec());
        let target = inner.join("evil.json");
        assert_eq!(saved(&ctx), vec![Notice::Saved(target.clone())]);
        assert!(!dir.join("evil.json").exists());
        for bad in ["..", "", "/"] {
            save(&ctx, "Export", bad, b"x".to_vec());
            let notices = saved(&ctx);
            assert!(
                matches!(&notices[..], [Notice::Failed(_)]),
                "{bad:?}: {notices:?}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The chooser's place is where the file goes.
    #[cfg(unix)]
    #[test]
    fn a_save_goes_where_the_dialog_says() {
        let dir = temp("save-dialog");
        let target = dir.join("diagnose.json");
        let ctx = egui::Context::default();
        set_choosers(
            &ctx,
            Choosers {
                zenity: chooser_printing(&dir, &format!("{}\\n", target.display())),
                downloads: Some(dir.join("nicht hier")),
                ..nothing()
            },
        );
        save(&ctx, "Diagnose speichern", "diagnose.json", b"{}".to_vec());
        assert_eq!(saved(&ctx), vec![Notice::Saved(target.clone())]);
        assert_eq!(std::fs::read(&target).unwrap(), b"{}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The portal comes first and its answer is the file.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_portal_answers_first() {
        use std::collections::HashMap;
        use zbus::zvariant::{OwnedValue, Value};
        struct Fake;
        #[zbus::interface(name = "org.freedesktop.portal.FileChooser")]
        impl Fake {
            async fn open_file(
                &self,
                #[zbus(header)] header: zbus::message::Header<'_>,
                #[zbus(connection)] conn: &zbus::Connection,
                _parent: String,
                _title: String,
                options: HashMap<String, OwnedValue>,
            ) -> zbus::zvariant::OwnedObjectPath {
                let sender = header.sender().unwrap().to_string();
                let token = String::try_from(options["handle_token"].try_clone().unwrap()).unwrap();
                let path = format!(
                    "/org/freedesktop/portal/desktop/request/{}/{token}",
                    sender.trim_start_matches(':').replace('.', "_")
                );
                let results =
                    HashMap::from([("uris", Value::from(vec!["file:///tmp/gelabber%20bild.png"]))]);
                conn.emit_signal(
                    Some(sender.as_str()),
                    path.as_str(),
                    "org.freedesktop.portal.Request",
                    "Response",
                    &(0u32, results),
                )
                .await
                .unwrap();
                zbus::zvariant::ObjectPath::try_from(path).unwrap().into()
            }
        }
        let Some((_daemon, address)) = crate::platform::testing::private_bus("files-portal") else {
            return gelabber_testing::missing("dbus-daemon");
        };
        let _service = zbus::blocking::connection::Builder::address(address.as_str())
            .unwrap()
            .name("org.freedesktop.portal.Desktop")
            .unwrap()
            .serve_at("/org/freedesktop/portal/desktop", Fake)
            .unwrap()
            .build()
            .unwrap();
        let choosers = Choosers {
            bus: Some(address),
            portal: true,
            ..nothing()
        };
        assert_eq!(
            choose(&choosers, &image(Mode::Open)),
            Choice::Chosen(vec!["/tmp/gelabber bild.png".into()])
        );
    }

    /// Steps `harness` until `label` is there.
    fn shown(harness: &mut egui_kittest::Harness<'_>, label: &str) {
        use egui_kittest::kittest::Queryable;
        crate::app::testkit::eventually(label, || {
            harness.step();
            harness.query_by_label(label).is_some()
        });
    }

    /// GEL-267: without a dialog of the system the window's picker says
    /// why, lists the start folder (folders first, by name regardless of
    /// case, nothing hidden, files with their size), enters a folder, goes
    /// up again and picks a file from the list.
    #[test]
    fn the_window_lists_folders_to_pick_from() {
        use egui_kittest::kittest::{NodeT, Queryable};
        let dir = temp("browse");
        std::fs::create_dir_all(dir.join("Fotos")).unwrap();
        std::fs::create_dir_all(dir.join("akten")).unwrap();
        std::fs::write(dir.join("Fotos").join("urlaub.png"), b"png").unwrap();
        std::fs::write(dir.join("zettel.txt"), vec![b'x'; 3000]).unwrap();
        std::fs::write(dir.join("Bericht.pdf"), b"pdf").unwrap();
        std::fs::write(dir.join(".versteckt"), b"geheim").unwrap();
        // Windows hides by an attribute too.
        #[cfg(windows)]
        {
            std::fs::write(dir.join("privat.txt"), b"geheim").unwrap();
            let marked = std::process::Command::new("attrib")
                .arg("+h")
                .arg(dir.join("privat.txt"))
                .status()
                .unwrap();
            assert!(marked.success(), "{marked}");
        }
        let slot: Picked = Arc::default();
        let shared = slot.clone();
        let mut asked = false;
        let start = dir.clone();
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(1280.0, 800.0))
            .with_context_setup(move |ctx| {
                crate::fonts::install(ctx);
                set_choosers(
                    ctx,
                    Choosers {
                        start: Some(start.clone()),
                        ..nothing()
                    },
                );
            })
            .build_ui(move |ui| {
                if !asked {
                    asked = true;
                    pick(ui.ctx(), "Datei anhängen", &[], shared.clone());
                }
                show_in_app(ui.ctx());
            });
        shown(&mut harness, "zettel.txt");
        harness.get_by_label(no_dialog());
        let top = |harness: &egui_kittest::Harness<'_>, label: &str| {
            harness.get_by_label(label).rect().top()
        };
        let order = ["akten", "Fotos", "Bericht.pdf", "zettel.txt"];
        let tops: Vec<f32> = order.iter().map(|l| top(&harness, l)).collect();
        assert!(tops.is_sorted(), "{order:?} at {tops:?}");
        assert!(harness.query_by_label(".versteckt").is_none());
        #[cfg(windows)]
        assert!(harness.query_by_label("privat.txt").is_none());
        assert!(
            harness
                .output()
                .shapes
                .iter()
                .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "3 KB")),
            "the size of zettel.txt"
        );
        harness.get_by_label("Fotos").click();
        shown(&mut harness, "urlaub.png");
        assert!(harness.query_by_label("zettel.txt").is_none());
        harness.get_by_label("Hoch").click();
        shown(&mut harness, "zettel.txt");
        harness.get_by_label("zettel.txt").click();
        harness.run_steps(2);
        let field = harness
            .query_all_by_label("Dateipfad")
            .find(|n| n.accesskit_node().role() == egui::accesskit::Role::TextInput)
            .unwrap();
        assert_eq!(
            field.accesskit_node().value().as_deref(),
            Some(dir.join("zettel.txt").display().to_string().as_str())
        );
        harness.get_by_label("Öffnen").click();
        harness.run_steps(3);
        let picked = slot.lock().clone();
        let _ = std::fs::remove_dir_all(&dir);
        let (bytes, name) = picked.flatten().expect("the file");
        assert_eq!((bytes.len(), name.as_str()), (3000, "zettel.txt"));
        assert!(harness.query_by_label("Dateipfad").is_none());
    }

    /// A folder typed into the field is entered; a file in the list opens
    /// with a double click.
    #[test]
    fn a_typed_folder_is_entered_and_a_double_click_opens() {
        use egui_kittest::kittest::{NodeT, Queryable};
        let dir = temp("browse-typed");
        std::fs::create_dir_all(dir.join("Fotos")).unwrap();
        std::fs::write(dir.join("Fotos").join("urlaub.png"), b"png").unwrap();
        let slot: Picked = Arc::default();
        let shared = slot.clone();
        let mut asked = false;
        let start = dir.clone();
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(1280.0, 800.0))
            // A frame per step, as in the app: two clicks a step apart are
            // a double click.
            .with_step_dt(1.0 / 60.0)
            .with_context_setup(move |ctx| {
                crate::fonts::install(ctx);
                set_choosers(
                    ctx,
                    Choosers {
                        start: Some(start.clone()),
                        ..nothing()
                    },
                );
            })
            .build_ui(move |ui| {
                if !asked {
                    asked = true;
                    pick(ui.ctx(), "Bild hochladen", &[], shared.clone());
                }
                show_in_app(ui.ctx());
            });
        shown(&mut harness, "Fotos");
        harness
            .query_all_by_label("Dateipfad")
            .find(|n| n.accesskit_node().role() == egui::accesskit::Role::TextInput)
            .unwrap()
            .focus();
        harness.step();
        harness
            .query_all_by_label("Dateipfad")
            .find(|n| n.accesskit_node().role() == egui::accesskit::Role::TextInput)
            .unwrap()
            .type_text(dir.join("Fotos").to_str().unwrap());
        harness.step();
        harness.get_by_label("Öffnen").click();
        shown(&mut harness, "urlaub.png");
        assert!(slot.lock().is_none(), "nothing picked yet");
        // Long enough after the click on "Öffnen" not to make a third.
        harness.run_steps(30);
        let row = harness.get_by_label("urlaub.png").rect().center();
        crate::app::testkit::press_at(&mut harness, row);
        crate::app::testkit::press_at(&mut harness, row);
        harness.run_steps(3);
        let picked = slot.lock().clone();
        let _ = std::fs::remove_dir_all(&dir);
        let (bytes, name) = picked.flatten().expect("the file");
        assert_eq!((bytes, name.as_str()), (b"png".to_vec(), "urlaub.png"));
    }

    /// The in-app field: it appears, takes a path and fills the slot.
    #[test]
    fn the_window_asks_for_a_path() {
        use egui_kittest::kittest::{NodeT, Queryable};
        let file = std::env::temp_dir().join(format!("gelabber-pick-{}.png", std::process::id()));
        std::fs::write(&file, b"png").unwrap();
        let slot: Picked = Arc::default();
        let shared = slot.clone();
        let mut asked = false;
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(1280.0, 800.0))
            .with_context_setup(|ctx| {
                crate::fonts::install(ctx);
                set_choosers(ctx, nothing());
            })
            .build_ui(move |ui| {
                if !asked {
                    asked = true;
                    pick(ui.ctx(), "Bild hochladen", &["*.png"], shared.clone());
                }
                show_in_app(ui.ctx());
            });
        while harness.query_by_label("Dateipfad").is_none() {
            harness.step();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let field = harness
            .query_all_by_label("Dateipfad")
            .find(|n| n.accesskit_node().role() == egui::accesskit::Role::TextInput)
            .unwrap();
        field.focus();
        harness.step();
        harness
            .query_all_by_label("Dateipfad")
            .find(|n| n.accesskit_node().role() == egui::accesskit::Role::TextInput)
            .unwrap()
            .type_text(file.to_str().unwrap());
        harness.step();
        harness.get_by_label("Öffnen").click();
        harness.run_steps(3);
        let picked = slot.lock().clone();
        let _ = std::fs::remove_file(&file);
        let (bytes, name) = picked.flatten().expect("the file");
        assert_eq!(bytes, b"png");
        assert!(name.starts_with("gelabber-pick-"));
        assert!(harness.query_by_label("Dateipfad").is_none());
    }
}
