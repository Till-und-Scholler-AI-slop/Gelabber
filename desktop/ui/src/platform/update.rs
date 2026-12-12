//! Updates as the Tauri app (up to 0.8) did them: shortly after the start
//! and every six hours the manifest of the latest release is read, and a
//! newer version shows the notice of its `BANNER` ([`Notice`];
//! desktop/parity/reference/update-banner.js). Never during a call
//! ([`CallLock`]).
//!
//! What the notice offers depends on how the app was installed ([`Install`]):
//! the Windows setup downloads the installer named in the manifest, checks its
//! minisign signature by `desktop/packaging/updater.pub` made for the announced
//! version ([`verify`], `requireSignedVersion`) and runs it passively with
//! `/UPDATE` once the app has ended ([`run_pending`]), as the updater plugin
//! does with `installMode: passive`. The tarball links the release page; the
//! pacman package says that pacman updates it.
//!
//! The manifest is this app's own, `latest-native.json`, which
//! desktop-release.yml attaches to each release. Releases since 0.14 carry no
//! `latest.json` for the Tauri app any more.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use egui::{Color32, Context, CornerRadius, Id, Rect, Sense, Stroke, StrokeKind, Vec2, pos2};
use gelabber_client::Client;
use gelabber_client::network::{self, NetworkFault};
use gelabber_i18n::app as texts;
use parking_lot::Mutex;
use serde::Deserialize;

use crate::text::{Block, TextStyle};
use crate::whats_new::Localized;

pub(crate) const REPOSITORY: &str = "https://github.com/Till-und-Scholler-AI-slop/Gelabber";
/// The native app's manifest; `latest.json` is the Tauri apps'.
pub const MANIFEST: &str = "latest-native.json";
/// `releases/latest` leaves pre-releases out, as for the Tauri app.
const ENDPOINT: &str = "https://github.com/Till-und-Scholler-AI-slop/Gelabber/releases/latest/download/latest-native.json";
/// The Arch package's folder (desktop/packaging/arch/native/PKGBUILD).
const PACMAN_DIR: &str = "/opt/gelabber";
/// The Tauri package's name, taken over so that `pacman -Syu` upgrades it.
const PACMAN_PACKAGE: &str = "gelabber-desktop";

/// The newest release's page: where an app the server no longer supports
/// gets the new version (`screens::auth::update_required`).
pub fn latest_release_page() -> String {
    format!("{REPOSITORY}/releases/latest")
}

/// Where "Update herunterladen" leads: the release page of `version` (as
/// [`newer`] reports it, without `v`).
pub fn release_page(version: &str) -> String {
    format!(
        "{REPOSITORY}/releases/tag/v{}",
        version.trim_start_matches('v')
    )
}

pub const FIRST_CHECK: Duration = Duration::from_secs(15);
pub const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
/// After a failed check (offline, a release without its files yet).
pub const RETRY_AFTER: Duration = Duration::from_secs(15 * 60);
/// No installer of ours comes near it; an endless body stops here.
const MAX_DOWNLOAD: u64 = 512 << 20;
/// How long after a call (or the microphone test) the app still counts as
/// in one, as media.rs `BUSY_AFTER`: a quick rejoin is not cut off.
pub const BUSY_AFTER: Duration = Duration::from_secs(60);
/// The Tauri app's refusal of an install during a call.
pub fn in_call() -> &'static str {
    gelabber_i18n::app::update_in_call()
}

/// The releases' key, or the build's own (`GELABBER_UPDATER_PUBKEY`, CI
/// test builds); the 0.8 Tauri apps check their updates with the same key.
const PUBKEY: &str = match option_env!("GELABBER_UPDATER_PUBKEY") {
    Some(key) => key,
    None => include_str!("../../../packaging/updater.pub"),
};

pub fn pubkey() -> &'static str {
    PUBKEY.trim()
}

/// The manifest as desktop-release.yml writes it (the Tauri app's format).
/// Keys it does not know are left alone: the apps up to 0.17 read `notes`,
/// which the release never wrote.
#[derive(Clone, Debug, Deserialize)]
pub struct Latest {
    pub version: String,
    /// What is new for members in this version (GEL-286); absent when the
    /// release has no text for them.
    #[serde(rename = "whatsNew", default, deserialize_with = "whats_new")]
    pub whats_new: Option<Localized>,
    #[serde(default)]
    pub platforms: std::collections::HashMap<String, Platform>,
}

/// `whatsNew` with both languages, else none: a text that does not parse
/// costs the text, not the update.
fn whats_new<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Localized>, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value::<Localized>(value)
        .ok()
        .filter(|t| !t.de.trim().is_empty() && !t.en.trim().is_empty()))
}

#[derive(Clone, Debug, Deserialize)]
pub struct Platform {
    pub signature: String,
    pub url: String,
}

/// An update the check found.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub version: String,
    /// The version's text for members, shown with the offer.
    pub whats_new: Option<Localized>,
    /// The signed package for this system (url, signature), when the
    /// release has one.
    pub package: Option<(String, String)>,
}

/// Tauri's platform key: `linux-x86_64`, `windows-x86_64`, `darwin-aarch64`.
pub fn target() -> String {
    let os = match std::env::consts::OS {
        "macos" => "darwin",
        other => other,
    };
    format!("{os}-{}", std::env::consts::ARCH)
}

/// The newer version in `latest`, if any; `current` is this build's.
pub fn newer(latest: &Latest, current: &str, target: &str) -> Option<Found> {
    let parse = |v: &str| semver::Version::parse(v.trim().trim_start_matches('v')).ok();
    let (next, now) = (parse(&latest.version)?, parse(current)?);
    if next <= now {
        return None;
    }
    Some(Found {
        version: next.to_string(),
        whats_new: latest.whats_new.clone(),
        package: latest
            .platforms
            .get(target)
            .map(|p| (p.url.clone(), p.signature.clone())),
    })
}

/// The endpoint, or `GELABBER_UPDATE_ENDPOINT` to try a test release.
pub fn endpoint() -> String {
    std::env::var("GELABBER_UPDATE_ENDPOINT")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| ENDPOINT.to_owned())
}

/// Why a check or a download failed: the sentence people read, and what
/// the system said, for the Details line and the log (GEL-540). Only the
/// constructors make one, so the sentence is always a translated one
/// (GEL-270).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    text: String,
    detail: Option<String>,
}

impl Problem {
    fn new(text: &str, detail: String) -> Self {
        Self {
            text: text.to_owned(),
            detail: Some(detail),
        }
    }

    /// A request that got no answer.
    fn network(error: &reqwest::Error) -> Self {
        Self {
            text: NetworkFault::of(error).text().to_owned(),
            detail: Some(network::detail(error)),
        }
    }

    /// An error answer of the update server to the manifest.
    fn answered(file: &str, status: reqwest::StatusCode) -> Self {
        Self::new(texts::update_server_error(), format!("{file}: {status}"))
    }

    /// An error answer to the download of the update.
    fn rejected(file: &str, status: reqwest::StatusCode) -> Self {
        Self::new(
            texts::update_download_rejected(),
            format!("{file}: {status}"),
        )
    }

    /// A download over `cap` bytes.
    fn too_large(file: &str, cap: u64) -> Self {
        Self::new(texts::update_too_large(), format!("{file}: > {cap} bytes"))
    }

    /// A download whose signature does not hold, and why ([`verify`]).
    fn bad_signature(why: String) -> Self {
        Self::new(texts::update_bad_signature(), why)
    }

    /// The download could not be written to `path`.
    fn not_stored(path: &Path, error: &std::io::Error) -> Self {
        Self::new(
            texts::update_not_stored(),
            format!("{}: {error}", path.display()),
        )
    }

    /// The thread, runtime or HTTP client of a check or download.
    fn not_started(error: &dyn std::fmt::Display) -> Self {
        Self::new(texts::update_not_started(), error.to_string())
    }

    /// The automatic check could not be switched in update.json.
    fn setting_not_saved(error: String) -> Self {
        Self::new(gelabber_i18n::settings::app_setting_failed(), error)
    }
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.detail {
            Some(detail) => write!(f, "{} ({detail})", self.text),
            None => f.write_str(&self.text),
        }
    }
}

/// One check over HTTPS.
pub async fn check(http: reqwest::Client) -> Result<Option<Found>, Problem> {
    let response = http
        .get(endpoint())
        .timeout(Duration::from_secs(60))
        .send()
        .await
        .map_err(|e| Problem::network(&e))?;
    if !response.status().is_success() {
        return Err(Problem::answered(MANIFEST, response.status()));
    }
    let bytes = response.bytes().await.map_err(|e| Problem::network(&e))?;
    let latest: Latest = serde_json::from_slice(&bytes).map_err(|e| Problem {
        text: texts::update_unreadable().to_owned(),
        detail: Some(format!("{MANIFEST}: {e}")),
    })?;
    Ok(newer(&latest, env!("CARGO_PKG_VERSION"), &target()))
}

/// The updater plugin's check of a package (`verify_signature` with
/// `requireSignedVersion`): `signature` and `pubkey` as `tauri signer`
/// writes them (base64 of minisign's text), signed for `version`.
pub fn verify(data: &[u8], signature: &str, pubkey: &str, version: &str) -> Result<(), String> {
    use base64::Engine;
    let decode = |text: &str| {
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(text.trim())
            .map_err(|e| e.to_string())?;
        String::from_utf8(bytes).map_err(|e| e.to_string())
    };
    let key = minisign_verify::PublicKey::decode(&decode(pubkey)?).map_err(|e| e.to_string())?;
    let signature =
        minisign_verify::Signature::decode(&decode(signature)?).map_err(|e| e.to_string())?;
    key.verify(data, &signature, true)
        .map_err(|e| e.to_string())?;
    let signed = signature
        .trusted_comment()
        .split('\t')
        .find_map(|field| field.strip_prefix("version:"))
        .ok_or_else(texts::update_signed_without_version)?;
    (signed.trim_start_matches('v') == version.trim_start_matches('v'))
        .then_some(())
        .ok_or_else(|| texts::update_signed_for(signed, version))
}

/// `auto_check` of the Tauri app's `update.json`, on unless switched off.
pub fn auto_check() -> bool {
    super::paths::read_json("update.json")
        .get("autoCheck")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(true)
}

/// Switches the automatic check, in the Tauri app's `update.json`.
pub fn set_auto_check(enabled: bool) -> Result<(), String> {
    super::paths::write_json(
        "update.json",
        &serde_json::json!({ "autoCheck": enabled }),
        false,
    )
    .map_err(|e| e.to_string())
}

/// What Settings › App and the setup screen show of the updates, as the
/// Tauri page's `update_state`. The setup screen shows its section only
/// where the app installs updates itself (`installs`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SetupView {
    pub current: String,
    pub auto_check: bool,
    pub checking: bool,
    pub available: Option<String>,
    /// A check got an answer or failed.
    pub checked: bool,
    pub error: Option<String>,
    /// What the system said about the last failure, for the Details line
    /// under [`Self::status`].
    pub detail: Option<String>,
    /// The Windows setup: the app downloads and installs updates itself.
    pub installs: bool,
    /// The update found: what it offers and how far its install is, also
    /// after "Später".
    pub notice: Option<Notice>,
    /// A call holds the app ([`CallLock`]): no install starts, and the
    /// notice and the user menu's entry wait for its end.
    pub in_call: bool,
}

impl SetupView {
    /// setup.js `showUpdates`.
    pub fn line(&self) -> String {
        let mut line = texts::update_line_installed(&self.current);
        if self.checking {
            line += texts::update_line_checking();
        } else if let Some(available) = &self.available {
            line += &texts::update_line_available(available);
        } else if self.checked && self.error.is_none() {
            // After a failed check nothing says this is the latest.
            line += texts::update_line_latest();
        }
        if let Some(error) = &self.error {
            line += &texts::update_line_error(error);
        }
        line
    }

    /// The status line: [`Self::line`], or how far an install is.
    pub fn status(&self) -> String {
        match self.notice.as_ref().map(|n| (n, &n.phase)) {
            Some((_, Phase::Offer)) | None => self.line(),
            Some((_, Phase::Failed(reason))) => format!("{} {reason}", self.line()),
            Some((notice, _)) => notice.text(),
        }
    }

    /// An install that can start now: "Update installieren" works.
    pub fn can_install(&self) -> bool {
        self.notice
            .as_ref()
            .is_some_and(|n| n.offer == Offer::Restart && n.enabled())
    }

    /// The update found while it waits for a click, also after "Später":
    /// the install or the release page; not pacman's, which the app does
    /// not install, nor while an install is at work or a call holds the
    /// app (a click then would only fail, unseen).
    pub fn waiting(&self) -> Option<&Notice> {
        self.notice
            .as_ref()
            .filter(|n| !self.in_call && n.offer.action().is_some() && n.enabled())
    }

    /// An install at work (downloading, then installing).
    pub fn installing(&self) -> bool {
        self.notice
            .as_ref()
            .is_some_and(|n| n.offer == Offer::Restart && !n.enabled())
    }
}

/// What the update controls (Settings › App, the setup screen) ask of the
/// [`Updater`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupAsk {
    AutoCheck(bool),
    CheckNow,
    /// "Update installieren": download, check and install the update found.
    Install,
}

fn setup_view_id() -> Id {
    Id::unique("gelabber-update-setup-view")
}

fn setup_ask_id() -> Id {
    Id::unique("gelabber-update-setup-ask")
}

/// Each pass: what the setup section shows; `None` hides it.
pub fn show_setup(ctx: &Context, view: Option<SetupView>) {
    ctx.data_mut(|d| d.insert_temp(setup_view_id(), view));
}

pub fn setup_view(ctx: &Context) -> Option<SetupView> {
    ctx.data(|d| d.get_temp::<Option<SetupView>>(setup_view_id()))
        .flatten()
}

/// A click in the setup section, for the next pass of the [`Updater`].
pub fn ask(ctx: &Context, ask: SetupAsk) {
    ctx.data_mut(|d| d.insert_temp(setup_ask_id(), Some(ask)));
    ctx.request_repaint();
}

pub(crate) fn take_ask(ctx: &Context) -> Option<SetupAsk> {
    ctx.data_mut(|d| d.remove_temp::<Option<SetupAsk>>(setup_ask_id()))
        .flatten()
}

/// Whether the next automatic check is due; a clock that went back counts.
pub fn due(last: Option<SystemTime>, now: SystemTime) -> bool {
    last.is_none_or(|last| {
        now.duration_since(last)
            .is_ok_and(|since| since >= CHECK_EVERY)
    }) || last.is_some_and(|last| last > now)
}

/// How this copy of the app was installed, which decides what the notice offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Install {
    /// The Windows setup (installer.nsi, or the Tauri app's that it
    /// replaces): its uninstaller is next to the binary in `dir`.
    Setup { dir: PathBuf },
    /// The Arch package in [`PACMAN_DIR`].
    Pacman,
    /// Anything else (the tarball, a copied binary): the release page.
    Manual,
}

impl Install {
    /// This process's.
    pub fn current() -> Self {
        match std::env::current_exe() {
            Ok(exe) => Self::of(std::env::consts::OS, &exe, |p| p.is_file()),
            Err(_) => Self::Manual,
        }
    }

    /// For the binary `exe` on `os`; `exists` looks for the uninstaller.
    pub fn of(os: &str, exe: &Path, exists: impl Fn(&Path) -> bool) -> Self {
        let dir = exe.parent().map(Path::to_path_buf).unwrap_or_default();
        match os {
            "windows" if exists(&dir.join("uninstall.exe")) => Self::Setup { dir },
            "linux" if exe.starts_with(PACMAN_DIR) => Self::Pacman,
            _ => Self::Manual,
        }
    }
}

/// The HTTP client of a download: no limit for the whole (a big installer on
/// a slow line), but it must not stall (the Tauri app's `configure_client`).
pub fn download_client() -> Result<reqwest::Client, Problem> {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(30))
        .read_timeout(Duration::from_secs(60))
        .user_agent(concat!("Gelabber-Desktop/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| Problem::not_started(&e))
}

/// The file name of a download: the URL's last segment when it is a plain
/// name, so nothing lands outside `dir`.
fn file_name(url: &str) -> String {
    let name = url
        .split(['?', '#'])
        .next()
        .and_then(|path| path.rsplit('/').next())
        .unwrap_or_default();
    let plain = !name.is_empty()
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c));
    if plain {
        name.to_owned()
    } else {
        "gelabber-setup.exe".to_owned()
    }
}

/// Downloads `url` into `dir` and keeps it only when its signature holds
/// for `pubkey` and `version`; `progress` hears the bytes so far and the
/// size when the server says it.
pub async fn download(
    http: &reqwest::Client,
    url: &str,
    signature: &str,
    pubkey: &str,
    version: &str,
    dir: &Path,
    progress: impl Fn(u64, Option<u64>),
) -> Result<PathBuf, Problem> {
    download_capped(
        http,
        url,
        signature,
        pubkey,
        version,
        dir,
        MAX_DOWNLOAD,
        progress,
    )
    .await
}

/// [`download`] with at most `cap` bytes.
#[allow(clippy::too_many_arguments)]
async fn download_capped(
    http: &reqwest::Client,
    url: &str,
    signature: &str,
    pubkey: &str,
    version: &str,
    dir: &Path,
    cap: u64,
    progress: impl Fn(u64, Option<u64>),
) -> Result<PathBuf, Problem> {
    let mut response = http
        .get(url)
        .send()
        .await
        .map_err(|e| Problem::network(&e))?;
    if !response.status().is_success() {
        return Err(Problem::rejected(&file_name(url), response.status()));
    }
    let too_big = || Problem::too_large(&file_name(url), cap);
    let total = response.content_length();
    if total.is_some_and(|total| total > cap) {
        return Err(too_big());
    }
    let mut bytes = Vec::with_capacity(total.unwrap_or(0) as usize);
    progress(0, total);
    while let Some(chunk) = response.chunk().await.map_err(|e| Problem::network(&e))? {
        if bytes.len() as u64 + chunk.len() as u64 > cap {
            return Err(too_big());
        }
        bytes.extend_from_slice(&chunk);
        progress(bytes.len() as u64, total);
    }
    verify(&bytes, signature, pubkey, version).map_err(Problem::bad_signature)?;
    std::fs::create_dir_all(dir).map_err(|e| Problem::not_stored(dir, &e))?;
    let path = dir.join(file_name(url));
    std::fs::write(&path, &bytes).map_err(|e| Problem::not_stored(&path, &e))?;
    Ok(path)
}

/// A folder of its own per version in the temporary directory, as the
/// updater plugin's `<app>-<version>-updater-…`.
fn download_dir(version: &str) -> PathBuf {
    std::env::temp_dir().join(format!("gelabber-{version}-updater-{}", std::process::id()))
}

/// Removes the [`download_dir`]s in `root` older than `age`: the setup ran
/// from there, or a call refused it and the app ended.
fn clean_downloads(root: &Path, age: Duration) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let ours = name.starts_with("gelabber-") && name.contains("-updater-");
        let old = entry
            .metadata()
            .ok()
            .filter(std::fs::Metadata::is_dir)
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|elapsed| elapsed >= age);
        if ours
            && old
            && let Err(e) = std::fs::remove_dir_all(entry.path())
        {
            tracing::info!("update: {}: {e}", entry.path().display());
        }
    }
}

/// The Tauri updater's quoting of an argument for `/ARGS`: also a `/`, so
/// that NSIS does not take it for one of its own options.
fn nsis_arg(arg: &str) -> String {
    let quote = arg.is_empty() || arg.contains([' ', '\t', '/']);
    let mut out = String::new();
    if quote {
        out.push('"');
    }
    let mut backslashes = 0;
    for c in arg.chars() {
        if c == '\\' {
            backslashes += 1;
        } else {
            if c == '"' {
                out.extend(std::iter::repeat_n('\\', backslashes + 1));
            }
            backslashes = 0;
        }
        out.push(c);
    }
    if quote {
        out.extend(std::iter::repeat_n('\\', backslashes));
        out.push('"');
    }
    out
}

/// The setup's command line (installer.nsi's head): passive (`/P`), the
/// shortcuts kept (`/UPDATE`), the app started again (`/R`) with the
/// arguments it had, into the folder it runs from (`/D=`, last and unquoted).
pub fn installer_parameters(app_args: &[String], dir: &Path) -> String {
    let mut parts = vec![
        "/P".to_owned(),
        "/UPDATE".into(),
        "/R".into(),
        "/ARGS".into(),
    ];
    parts.extend(app_args.iter().map(|a| nsis_arg(a)));
    parts.push(format!("/D={}", dir.display()));
    parts.join(" ")
}

/// The installer to run once the app has ended, and the folder it installs to.
static PENDING: Mutex<Option<(PathBuf, PathBuf)>> = Mutex::new(None);

/// After the window closed (main.rs): runs the installer an accepted update
/// left, which replaces the binary and starts the new version. `Ok(false)`
/// when there is none.
pub fn run_pending() -> Result<bool, String> {
    let Some((installer, dir)) = PENDING.lock().take() else {
        return Ok(false);
    };
    // args() would panic on an argument that is no Unicode.
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let parameters = installer_parameters(&args, &dir);
    tracing::info!("update: {} {parameters}", installer.display());
    start_installer(&installer, &parameters).map(|()| true)
}

/// ShellExecuteW, as the updater plugin starts it, so that Windows may ask
/// for rights when a setup needs them.
#[cfg(windows)]
fn start_installer(installer: &Path, parameters: &str) -> Result<(), String> {
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOW};
    let wide = |text: &std::ffi::OsStr| {
        use std::os::windows::ffi::OsStrExt;
        text.encode_wide().chain([0]).collect::<Vec<u16>>()
    };
    let verb = wide("open".as_ref());
    let file = wide(installer.as_os_str());
    let parameters = wide(parameters.as_ref());
    // SAFETY: NUL-terminated UTF-16 strings that outlive the call.
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            parameters.as_ptr(),
            std::ptr::null(),
            SW_SHOW,
        )
    };
    // Values up to 32 are errors.
    if result as isize <= 32 {
        return Err(format!("ShellExecuteW: {}", result as isize)); // i18n-ok
    }
    Ok(())
}

#[cfg(not(windows))]
fn start_installer(installer: &Path, _parameters: &str) -> Result<(), String> {
    Err(format!(
        "{}: only the Windows setup installs", // i18n-ok
        installer.display()
    ))
}

/// Whether the app is in a call: the Tauri app's `Media::busy` (a transport
/// or a source, or one less than [`BUSY_AFTER`] ago). Restarting would end it.
#[derive(Debug, Default)]
pub struct CallLock {
    last_busy: Option<Instant>,
}

impl CallLock {
    /// `busy`: a call or the microphone test right now.
    pub fn locked(&mut self, busy: bool, now: Instant) -> bool {
        if busy {
            self.last_busy = Some(now);
        }
        self.last_busy
            .is_some_and(|last| now.saturating_duration_since(last) < BUSY_AFTER)
    }
}

/// A call or the microphone test holds the devices.
pub fn call_busy(call: &gelabber_call::Call) -> bool {
    use gelabber_call::{CallStatus, MicTestPhase};
    let in_call = call.with_state(|s| {
        s.channel.is_some()
            || matches!(
                s.status,
                CallStatus::Connecting | CallStatus::Connected | CallStatus::Reconnecting
            )
    });
    in_call
        || matches!(
            call.mic_test().phase,
            MicTestPhase::Pending | MicTestPhase::Active
        )
}

/// What the notice's main button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Offer {
    /// "Update installieren": download, check and install (the Windows setup).
    Restart,
    /// "Update herunterladen": the release page.
    Download,
    /// Only "Später": pacman updates the package.
    PackageManager,
}

impl Offer {
    /// What the click does, by one name wherever it is offered (GEL-270);
    /// pacman's update has none.
    pub fn action(self) -> Option<&'static str> {
        match self {
            Self::Restart => Some(texts::update_install()),
            Self::Download => Some(texts::update_download()),
            Self::PackageManager => None,
        }
    }

    pub fn for_install(install: &Install, found: &Found) -> Self {
        match install {
            Install::Setup { .. } if found.package.is_some() => Self::Restart,
            Install::Pacman => Self::PackageManager,
            _ => Self::Download,
        }
    }
}

/// Where an accepted update is.
#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    /// Offered; the buttons work.
    Offer,
    Downloading {
        downloaded: u64,
        total: Option<u64>,
    },
    /// Downloaded and checked; installs once no call holds the app.
    Ready,
    Installing,
    /// The last try failed, why; the buttons work again.
    Failed(String),
}

/// A click in the notice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Click {
    Restart,
    Download,
    Later,
}

/// The update notice of the Tauri app (its `BANNER`, kept as
/// desktop/parity/reference/update-banner.js), with its texts, buttons and look.
#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    pub version: String,
    pub offer: Offer,
    pub phase: Phase,
    /// The version's text for members ([`Found::whats_new`]).
    pub whats_new: Option<Localized>,
}

/// The shell header's height: the notice sits below it, clear of the
/// channel title and the search.
const HEADER: f32 = 52.0;
/// Disabled buttons while the update is at work: dimmed, as `opacity: .5`.
const DIMMED: f32 = 0.5;
/// What is new under the offer's line: a size smaller, muted.
const DETAIL: TextStyle = TextStyle::new(13.0, 400.0, 1.45);
const DETAIL_GAP: f32 = 4.0;
/// The text wraps at this width at least, however short the line.
const DETAIL_WIDTH: f32 = 420.0;

impl Notice {
    pub fn new(version: &str, offer: Offer) -> Self {
        Self {
            version: version.to_owned(),
            offer,
            phase: Phase::Offer,
            whats_new: None,
        }
    }

    /// What is new in the version, in the interface's language, under the
    /// line while it is offered (GEL-286); not while it installs.
    pub fn detail(&self) -> Option<&str> {
        let text = self.whats_new.as_ref()?;
        matches!(self.phase, Phase::Offer).then(|| text.current())
    }

    /// The line, as the BANNER's `show` and `progress` write it.
    pub fn text(&self) -> String {
        match &self.phase {
            Phase::Offer => match self.offer {
                Offer::Restart => texts::update_offer_restart(&self.version),
                Offer::Download => texts::update_offer_download(&self.version),
                Offer::PackageManager => {
                    texts::update_offer_package_manager(&self.version, PACMAN_PACKAGE)
                }
            },
            Phase::Downloading { downloaded, total } => {
                let percent = total
                    .filter(|t| *t > 0)
                    .map(|t| {
                        let n = (100 * downloaded / t).to_string();
                        format!(" {}", gelabber_i18n::diagnostics::percent(&n))
                    })
                    .unwrap_or_default();
                texts::update_downloading(&percent)
            }
            Phase::Ready | Phase::Installing => texts::update_installing().to_owned(),
            Phase::Failed(reason) => reason.clone(),
        }
    }

    /// The buttons, the primary first.
    pub fn buttons(&self) -> Vec<(&'static str, Click)> {
        let click = match self.offer {
            Offer::Restart => Click::Restart,
            Offer::Download => Click::Download,
            Offer::PackageManager => Click::Later,
        };
        let primary = self.offer.action().map(|action| (action, click));
        primary
            .into_iter()
            .chain([(texts::update_later(), Click::Later)])
            .collect()
    }

    /// Off while the update is at work, as the BANNER disables them.
    pub fn enabled(&self) -> bool {
        matches!(self.phase, Phase::Offer | Phase::Failed(_))
    }

    /// How much of the download is in, 0 to 1; `None` before the size is
    /// known and outside the download.
    pub fn progress(&self) -> Option<f32> {
        match self.phase {
            Phase::Downloading {
                downloaded,
                total: Some(total),
            } if total > 0 => Some((downloaded as f32 / total as f32).clamp(0.0, 1.0)),
            Phase::Ready | Phase::Installing => Some(1.0),
            _ => None,
        }
    }

    /// Over everything at the top centre, below the header and clear of the
    /// composer and the call dock ([`paint_notice`]).
    pub fn paint(&self, ctx: &Context) -> Option<Click> {
        let buttons = self.buttons();
        let labels: Vec<NoticeButton> = buttons
            .iter()
            .enumerate()
            .map(|(i, (label, click))| NoticeButton {
                label,
                primary: i == 0 && *click != Click::Later,
                external: *click == Click::Download,
            })
            .collect();
        paint_notice(
            ctx,
            "gelabber-update-notice",
            HEADER + 8.0,
            &self.text(),
            self.progress()
                .map(Under::Progress)
                .or_else(|| self.detail().map(Under::Text)),
            &labels,
            self.enabled(),
        )
        .map(|i| buttons[i].1)
    }
}

/// What [`paint_notice`] shows under its line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Under<'a> {
    /// A thin bar: how much of the download is in, 0 to 1.
    Progress(f32),
    /// More text, muted and wrapped: what is new in the version offered.
    Text(&'a str),
}

/// A button of [`paint_notice`].
pub struct NoticeButton<'a> {
    pub label: &'a str,
    pub primary: bool,
    /// Opens the browser: the mark after the label (GEL-270).
    pub external: bool,
}

/// The BANNER's box (14px/1.4, padding 10px 12px, gap 10px) in the theme's
/// colours, centred at `top`: a line of `text`, optionally something
/// [`Under`] it, and `buttons`. Returns the index of the button clicked. The update notice and the version notice
/// (`screens::shell::version_notice`) share it.
pub fn paint_notice(
    ctx: &Context,
    key: &'static str,
    top: f32,
    text: &str,
    under: Option<Under>,
    buttons: &[NoticeButton],
    enabled: bool,
) -> Option<usize> {
    let theme = crate::theme::Theme::of(ctx);
    let c = theme.c;
    let style = TextStyle::new(14.0, 400.0, 1.4);
    // While at work the buttons stay, dimmed, so the box keeps its place.
    let dim = |color: Color32| {
        if enabled {
            color
        } else {
            color.gamma_multiply(DIMMED)
        }
    };
    let mut clicked = None;
    egui::Area::new(Id::unique(key))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, top))
        .constrain(false)
        .show(ctx, |ui| {
            let (pad_x, pad_y, gap, line) = (12.0, 10.0, 10.0, style.line_px());
            let buttons: Vec<(Block, usize, &NoticeButton)> = buttons
                .iter()
                .enumerate()
                .map(|(i, button)| {
                    let (weight, ink) = if button.primary {
                        (600.0, c.accent_ink)
                    } else {
                        (400.0, c.text)
                    };
                    let block = Block::single(ui, button.label, style.weight(weight), dim(ink));
                    (block, i, button)
                })
                .collect();
            // The label, and the browser's mark after it.
            let content_w = |block: &Block, button: &NoticeButton| {
                let mark = if button.external {
                    crate::widgets::external::ROOM
                } else {
                    0.0
                };
                block.width() + mark
            };
            // padding 6px 12px; the secondary button's 1px border.
            let button_size = |block: &Block, button: &NoticeButton| {
                let border = if button.primary { 0.0 } else { 2.0 };
                Vec2::new(
                    content_w(block, button) + 24.0 + border,
                    line + 12.0 + border,
                )
            };
            let buttons_w: f32 = buttons
                .iter()
                .map(|(b, _, button)| button_size(b, button).x + gap)
                .sum();
            // max-width: calc(100vw - 32px); the text wraps first.
            let screen = ctx.content_rect();
            let room = (screen.width() - 32.0 - 2.0 * (pad_x + 1.0) - buttons_w).max(40.0);
            let mut block = Block::single(ui, text, style, c.text);
            if block.width() > room {
                block = Block::wrapped(ui, text, style, c.text, room);
            }
            // As wide as the line, and at least a readable measure.
            let detail = match under {
                Some(Under::Text(detail)) => {
                    let width = block.width().max(DETAIL_WIDTH).min(room);
                    Some(Block::wrapped(ui, detail, DETAIL, c.muted, width))
                }
                _ => None,
            };
            let text_w = detail
                .as_ref()
                .map_or(block.width(), |d| d.width().max(block.width()));
            let text_h = block.height() + detail.as_ref().map_or(0.0, |d| DETAIL_GAP + d.height());
            let row_h = buttons
                .iter()
                .map(|(b, _, button)| button_size(b, button).y)
                .fold(text_h, f32::max);
            let size = Vec2::new(
                text_w + buttons_w + 2.0 * (pad_x + 1.0),
                row_h + 2.0 * (pad_y + 1.0),
            );
            let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
            let said = match under {
                Some(Under::Text(detail)) => format!("{text} {detail}"),
                _ => text.to_owned(),
            };
            crate::widgets::announce(&response, egui::Role::Status, &said);
            crate::screens::shell::top_notices::report(ctx, key, rect);
            let painter = ui.painter();
            // box-shadow: 0 6px 24px rgba(0,0,0,.35).
            painter.add(
                egui::Shadow {
                    offset: [0, 6],
                    blur: 24,
                    spread: 0,
                    color: Color32::from_black_alpha(89),
                }
                .as_shape(rect, CornerRadius::same(12)),
            );
            painter.rect(
                rect,
                CornerRadius::same(12),
                c.panel,
                Stroke::new(1.0, c.border),
                StrokeKind::Inside,
            );
            let middle = rect.top() + 1.0 + pad_y + row_h / 2.0;
            let mut x = rect.left() + 1.0 + pad_x;
            let text_top = middle - text_h / 2.0;
            block.paint(painter, pos2(x, text_top));
            if let Some(detail) = &detail {
                detail.paint(painter, pos2(x, text_top + block.height() + DETAIL_GAP));
            }
            // A thin bar under the line while the download runs.
            if let Some(Under::Progress(done)) = under {
                let track = Rect::from_min_size(
                    pos2(
                        x,
                        (text_top + block.height() + 3.0).min(rect.bottom() - 4.0),
                    ),
                    Vec2::new(block.width(), 3.0),
                );
                painter.rect_filled(track, CornerRadius::same(2), c.border);
                let mut bar = track;
                bar.set_width(track.width() * done);
                painter.rect_filled(bar, CornerRadius::same(2), c.accent);
            }
            x += text_w;
            for (label, click, look) in &buttons {
                x += gap;
                let size = button_size(label, look);
                let button = Rect::from_min_size(pos2(x, middle - size.y / 2.0), size);
                let (fill, stroke) = if look.primary {
                    (dim(c.accent), Stroke::NONE)
                } else {
                    (Color32::TRANSPARENT, Stroke::new(1.0, dim(c.border_strong)))
                };
                painter.rect(
                    button,
                    CornerRadius::same(8),
                    fill,
                    stroke,
                    StrokeKind::Inside,
                );
                let inner = button.center();
                let left = inner.x - content_w(label, look) / 2.0;
                label.paint(painter, pos2(left, inner.y - line / 2.0));
                let name = label.galley.text().to_owned();
                let response = ui.interact(button, Id::unique((key, *click)), Sense::click());
                response
                    .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, &name));
                if look.external {
                    let right = left + content_w(label, look);
                    let ink = if look.primary { c.accent_ink } else { c.text };
                    crate::widgets::external::mark(painter, &response, right, inner.y, dim(ink));
                }
                if response.hovered() && enabled {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if response.clicked() && enabled {
                    clicked = Some(*click);
                }
                x += size.x;
            }
        });
    clicked
}

type Slot<T> = Arc<Mutex<Option<T>>>;
type Wake = Arc<dyn Fn() + Send + Sync>;

/// The checks, the notice and an accepted install of the running app
/// (Platform owns one).
pub struct Updater {
    install: Install,
    /// When to look next.
    next: Instant,
    /// The last check that got an answer.
    last: Option<SystemTime>,
    /// When the last check failed, unless one answered since.
    failed: Option<Instant>,
    checking: Option<Slot<Result<Option<Found>, Problem>>>,
    found: Option<Found>,
    /// "Später": no notice for this version until the next start.
    dismissed: Option<String>,
    phase: Phase,
    progress: Arc<Mutex<(u64, Option<u64>)>>,
    downloading: Option<Slot<Result<PathBuf, Problem>>>,
    ready: Option<PathBuf>,
    /// "Update installieren" was clicked; the next tick starts the download.
    requested: bool,
    lock: CallLock,
    locked: bool,
    /// The key a download must be signed with: [`pubkey`], a test's own.
    key: &'static str,
    /// Why the last check failed, for the setup section.
    error: Option<String>,
    /// What the system said about the last failed check or download, for
    /// the Details line.
    detail: Option<String>,
    /// `auto_check`, read once and then as the setup section switches it.
    auto: Option<bool>,
}

impl Default for Updater {
    fn default() -> Self {
        Self::new(Install::current())
    }
}

impl Updater {
    pub fn new(install: Install) -> Self {
        Self {
            install,
            next: Instant::now(),
            last: None,
            failed: None,
            checking: None,
            found: None,
            dismissed: None,
            phase: Phase::Offer,
            progress: Arc::default(),
            downloading: None,
            ready: None,
            requested: false,
            lock: CallLock::default(),
            locked: false,
            key: pubkey(),
            error: None,
            detail: None,
            auto: None,
        }
    }

    /// Whether this copy installs updates itself, which the Tauri app's
    /// `unsupported` tells: the Windows setup with a key in the build.
    fn updates_itself(&self) -> bool {
        matches!(self.install, Install::Setup { .. }) && !self.key.trim().is_empty()
    }

    /// Each pass, the setup screen's too: the clicks of the update controls
    /// (Settings › App, the setup screen), then what they show
    /// ([`show_setup`]).
    pub fn setup(&mut self, ctx: &Context) {
        self.take_check();
        match take_ask(ctx) {
            Some(SetupAsk::AutoCheck(enabled)) => match set_auto_check(enabled) {
                Ok(()) => self.auto = Some(enabled),
                Err(e) => self.report(Problem::setting_not_saved(e)),
            },
            Some(SetupAsk::CheckNow) if self.checking.is_none() && self.at_rest() => {
                let wake = ctx.clone();
                self.start_check(Arc::new(move || wake.request_repaint()));
            }
            Some(SetupAsk::Install)
                if self.at_rest()
                    && self
                        .found
                        .as_ref()
                        .map(|f| Offer::for_install(&self.install, f))
                        == Some(Offer::Restart) =>
            {
                // As "Update installieren" in the notice, which shows how far it is.
                self.requested = true;
                self.dismissed = None;
                ctx.request_repaint();
            }
            _ => {}
        }
        let auto = *self.auto.get_or_insert_with(auto_check);
        let notice = self.found.as_ref().map(|found| Notice {
            version: found.version.clone(),
            offer: Offer::for_install(&self.install, found),
            phase: self.phase.clone(),
            whats_new: found.whats_new.clone(),
        });
        show_setup(
            ctx,
            Some(SetupView {
                current: env!("CARGO_PKG_VERSION").to_owned(),
                auto_check: auto,
                checking: self.checking.is_some(),
                available: self.found.as_ref().map(|f| f.version.clone()),
                checked: self.last.is_some() || self.failed.is_some(),
                error: self.error.clone(),
                detail: self.detail.clone(),
                installs: self.updates_itself(),
                notice,
                in_call: self.locked,
            }),
        );
    }

    /// The first look, [`FIRST_CHECK`] after `now`.
    pub fn start(&mut self, now: Instant) {
        self.next = now + FIRST_CHECK;
        // A day old: another profile's app may be downloading right now.
        let _ = std::thread::Builder::new()
            .name("gelabber-update-clean".into())
            .spawn(|| clean_downloads(&std::env::temp_dir(), Duration::from_secs(24 * 60 * 60)));
    }

    /// Every pass with the app: checks when due, runs an accepted update and
    /// says when the app is to end for its installer. `busy`: [`call_busy`].
    pub fn tick(&mut self, client: &Client, now: Instant, busy: bool) -> bool {
        let repaint = client.clone();
        let wake: Wake = Arc::new(move || repaint.repaint());
        if self.advance(&wake, busy) {
            return true;
        }
        if self.checking.is_none() && self.at_rest() && now >= self.next {
            self.next = now + Duration::from_secs(60);
            if auto_check() && self.wants_check(SystemTime::now(), now) {
                self.start_check(wake);
            }
        }
        false
    }

    /// Six hours after the last answer, [`RETRY_AFTER`] after a failure.
    fn wants_check(&self, wall: SystemTime, now: Instant) -> bool {
        due(self.last, wall)
            && self
                .failed
                .is_none_or(|failed| now.saturating_duration_since(failed) >= RETRY_AFTER)
    }

    /// Every pass of the setup screen: no app and no call there, so an
    /// install asked for ("Update installieren") runs at once; true when the
    /// app is to end for its installer.
    pub fn tick_setup(&mut self, ctx: &Context) -> bool {
        // The way to setup left the call: its minute after does not hold.
        self.lock = CallLock::default();
        let repaint = ctx.clone();
        self.advance(
            &(Arc::new(move || repaint.request_repaint()) as Wake),
            false,
        )
    }

    /// An accepted update: downloads it, and once it is checked hands the
    /// installer to main.rs ([`PENDING`]) unless a call holds the app.
    fn advance(&mut self, wake: &Wake, busy: bool) -> bool {
        self.locked = self.lock.locked(busy, Instant::now());
        self.take_check();
        self.take_download();
        if self.requested {
            self.requested = false;
            if self.locked {
                self.phase = Phase::Failed(in_call().into());
            } else if self.ready.is_some() {
                // The installer refused by a call is not loaded again.
                self.phase = Phase::Ready;
            } else {
                self.start_download(wake.clone());
            }
        }
        if self.phase == Phase::Ready
            && let (Some(installer), Install::Setup { dir }) = (self.ready.clone(), &self.install)
        {
            // A call that began during the download refuses, as in the Tauri
            // app: the installer stays for the next "Update installieren".
            if self.locked {
                self.phase = Phase::Failed(in_call().into());
            } else {
                *PENDING.lock() = Some((installer, dir.clone()));
                self.phase = Phase::Installing;
                return true;
            }
        }
        false
    }

    /// One check on its own thread, so the setup screen can ask without a
    /// server's client; `wake` repaints when the answer is in.
    fn start_check(&mut self, wake: Wake) {
        let slot: Slot<_> = Arc::default();
        self.checking = Some(slot.clone());
        let spawned = std::thread::Builder::new()
            .name("gelabber-update".into())
            .spawn(move || {
                let result = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|e| Problem::not_started(&e))
                    .and_then(|runtime| runtime.block_on(check(download_client()?)));
                *slot.lock() = Some(result);
                wake();
            });
        if let Err(e) = spawned {
            self.checking = None;
            self.report(Problem::not_started(&e));
        }
    }

    /// A failure for the setup section's line: the sentence, and what the
    /// system said for the Details line and the log.
    fn report(&mut self, problem: Problem) {
        tracing::warn!("update check: {problem}");
        self.error = Some(problem.text);
        self.detail = problem.detail;
    }

    /// A download that failed: the notice says why, Details what the
    /// system said.
    fn download_failed(&mut self, problem: Problem) {
        tracing::warn!("update: {problem}");
        self.phase = Phase::Failed(problem.text);
        self.detail = problem.detail;
    }

    /// No accepted update at work: a check may replace what was found.
    fn at_rest(&self) -> bool {
        matches!(self.phase, Phase::Offer | Phase::Failed(_))
    }

    fn take_check(&mut self) {
        let Some(result) = self.checking.as_ref().and_then(|s| s.lock().take()) else {
            return;
        };
        self.checking = None;
        match result {
            Ok(found) => {
                self.last = Some(SystemTime::now());
                self.failed = None;
                if found.as_ref().map(|f| &f.version) != self.found.as_ref().map(|f| &f.version) {
                    self.phase = Phase::Offer;
                    self.ready = None;
                }
                self.found = found;
            }
            Err(e) => {
                self.failed = Some(Instant::now());
                self.report(e);
                return;
            }
        }
        self.error = None;
        self.detail = None;
    }

    /// The download on its own thread, like [`Self::start_check`], so the
    /// setup screen can install without a server's client.
    fn start_download(&mut self, wake: Wake) {
        let Some(Found {
            version,
            package: Some((url, signature)),
            ..
        }) = self.found.clone()
        else {
            return;
        };
        *self.progress.lock() = (0, None);
        self.detail = None;
        self.phase = Phase::Downloading {
            downloaded: 0,
            total: None,
        };
        let slot: Slot<_> = Arc::default();
        self.downloading = Some(slot.clone());
        let progress = self.progress.clone();
        let key = self.key;
        let spawned = std::thread::Builder::new()
            .name("gelabber-update-download".into())
            .spawn(move || {
                let fetch = async {
                    let http = download_client()?;
                    download(
                        &http,
                        &url,
                        &signature,
                        key,
                        &version,
                        &download_dir(&version),
                        |done, total| {
                            *progress.lock() = (done, total);
                            wake();
                        },
                    )
                    .await
                };
                let result = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|e| Problem::not_started(&e))
                    .and_then(|runtime| runtime.block_on(fetch));
                *slot.lock() = Some(result);
                wake();
            });
        if let Err(e) = spawned {
            self.downloading = None;
            self.download_failed(Problem::not_started(&e));
        }
    }

    fn take_download(&mut self) {
        if let Phase::Downloading { .. } = self.phase {
            let (downloaded, total) = *self.progress.lock();
            self.phase = Phase::Downloading { downloaded, total };
        }
        let Some(result) = self.downloading.as_ref().and_then(|s| s.lock().take()) else {
            return;
        };
        self.downloading = None;
        match result {
            Ok(installer) => {
                self.ready = Some(installer);
                self.phase = Phase::Ready;
            }
            Err(e) => self.download_failed(e),
        }
    }

    /// The notice as it stands, `None` while there is none to show.
    pub fn notice(&self) -> Option<Notice> {
        let found = self.found.as_ref()?;
        // Not over a call, as the Tauri app's notice; nor once put away.
        if self.locked || self.dismissed.as_deref() == Some(found.version.as_str()) {
            return None;
        }
        Some(Notice {
            version: found.version.clone(),
            offer: Offer::for_install(&self.install, found),
            phase: self.phase.clone(),
            whats_new: found.whats_new.clone(),
        })
    }

    pub fn paint(&mut self, ctx: &Context) {
        let Some(notice) = self.notice() else { return };
        match notice.paint(ctx) {
            Some(Click::Later) => self.dismissed = Some(notice.version),
            Some(Click::Download) => {
                super::open_link(ctx, &release_page(&notice.version));
            }
            Some(Click::Restart) => {
                self.requested = true;
                ctx.request_repaint();
            }
            None => {}
        }
    }

    /// Tests: a check's answer as if it had come.
    #[cfg(test)]
    fn set_found(&mut self, found: Option<Found>) {
        self.found = found;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Keeps the tests that touch [`PENDING`] apart.
    static PENDING_TESTS: Mutex<()> = Mutex::new(());

    // `tauri signer sign --app-version 0.7.0` of b"gelabber", the test key
    // of the Tauri app's update tests.
    const KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEVBNjEyRDkzOEVDOTk3MjgKUldRb2w4bU9reTFoNmswZldrczNPK1kveENldW5IVGo4Qm9XQ3lqdzZFL2hhZlB2SFRZdmxrLzEK";
    const SIGNATURE: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVRb2w4bU9reTFoNm1ibm9XSmovRi9QNFBMcjdVZVQ3a1ozYVd3NFRxc2N1a3ExTmZHMkxWNUhuTDczS04vZm4wNG5EemhtWXg0NHphaXRxWUZoMWpDZnZPRFlaMzFlWUE0PQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzkyMTk0NjY2CWZpbGU6Zml4dHVyZQl2ZXJzaW9uOjAuNy4wCkN4KzVxdTlBaEg3Nzc0SmU0L0tnZGJPaVFNemJ4aUQ3VmpqMFRaaTQ5dEVrZ2V5dGtzT0N6YjZFcXlncFNlTXJtVVZVdlN4VGdMUGR0WGV4NFcwa0NnPT0K";

    // Two throwaway keys made for these tests (Ed25519 with BLAKE2b prehash,
    // the "ED" signatures `tauri signer` writes); A signed INSTALLER.
    const INSTALLER: &[u8] = b"MZ gelabber test installer\n";
    const KEY_A: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDYyMkIzMjVCNzU0RkVFREIKUldUYjdrOTFXeklyWW95SUgvOG1WcnhhMVk5YUxEd0JDYzRIV3l0QWFVMW0xTDlZejFoTFZSak8K";
    const KEY_B: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDE5MUUyMTUxNzJFRUNFRUMKUldUc3p1NXlVU0VlR1l3ZmRab3ExTzU4dVlFK1lCWkhnK1RtallZNGI3QVVBUHVROEhYT2EveVgK";
    // version:0.9.1 in the trusted comment.
    const SIG_A: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVUYjdrOTFXeklyWWhJMVZ1YWhuM1RqWlRXQnNGNGN0UUozUXk3ODVHRVh5WTRaNDN3RXNNcklyR3l5RVFkR1BVQVlWcGFTanNYejJJYU9zM3JYREN3ZXUvQVBjZXZtMGdZPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzkzMDAwMDAwCWZpbGU6Z2VsYWJiZXItbmF0aXZlLXdpbmRvd3MteDY0LXNldHVwLmV4ZQl2ZXJzaW9uOjAuOS4xClFoQXI4b3VoQm1SUzZyTW9aY2ZBT3VGZnphNTZ1MG55RnJydWtGdjBqMXdxZzExN0hDak8zMjZGMktoY2dmeGRFRHo3UmNFQnBiejlsQitxb1FJK0JRPT0K";
    // The same signature without a version in the trusted comment.
    const SIG_A_NO_VERSION: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVUYjdrOTFXeklyWWhJMVZ1YWhuM1RqWlRXQnNGNGN0UUozUXk3ODVHRVh5WTRaNDN3RXNNcklyR3l5RVFkR1BVQVlWcGFTanNYejJJYU9zM3JYREN3ZXUvQVBjZXZtMGdZPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzkzMDAwMDAwCWZpbGU6Z2VsYWJiZXItbmF0aXZlLXdpbmRvd3MteDY0LXNldHVwLmV4ZQpST0xxT1Nsa2NTTTYxQTBHMmdwNkJrUzh6bzVBM0dpOWY1M0tkNkRXektuMnA2bEhqallJYm45amNBcFdaS1BHWmtPUm4rQ3EzaHlTUFZGY2tNYXpDQT09Cg==";
    // B's signature of INSTALLER for 0.9.1.
    const SIG_B: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVUc3p1NXlVU0VlR1FNb0RKTGQwQ2FPbjcvM2hqeUhkdGwvOU1aVFlUQy9aV1M0SlFrd2t6VDhIb3JLR3RudkhodEUxYmd2QWQrem1wWDVRSVEzbmRaT1VPZEE2Qm9hWVE4PQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzkzMDAwMDAwCWZpbGU6Z2VsYWJiZXItbmF0aXZlLXdpbmRvd3MteDY0LXNldHVwLmV4ZQl2ZXJzaW9uOjAuOS4xCjJGbnA3bWtTK1ZDNWNoKytOazMxb3NWYjZSUXdUV0hsdjJzVW9CWi9yNXlyVjc0RlUxZTE3M2VCQzdsT2tyUEhxMDdXSnN2L1B4RVM5cDhvWnNkakFRPT0K";

    #[test]
    fn signatures_hold_for_their_bytes_key_and_version_only() {
        assert_eq!(verify(b"gelabber", SIGNATURE, KEY, "0.7.0"), Ok(()));
        assert!(verify(b"gelabbex", SIGNATURE, KEY, "0.7.0").is_err());
        assert!(verify(b"gelabber", SIGNATURE, KEY, "0.7.1").is_err());
        assert!(verify(b"gelabber", "", KEY, "0.7.0").is_err());
        // The releases' key is a different one.
        assert!(!pubkey().is_empty());
        assert!(verify(b"gelabber", SIGNATURE, pubkey(), "0.7.0").is_err());
    }

    #[test]
    fn an_installer_passes_only_with_its_key_version_and_bytes() {
        assert_eq!(verify(INSTALLER, SIG_A, KEY_A, "0.9.1"), Ok(()));
        assert_eq!(verify(INSTALLER, SIG_A, KEY_A, "v0.9.1"), Ok(()));
        // Wrong key: B's key for A's signature, A's key for B's.
        assert!(verify(INSTALLER, SIG_A, KEY_B, "0.9.1").is_err());
        assert!(verify(INSTALLER, SIG_B, KEY_A, "0.9.1").is_err());
        assert_eq!(verify(INSTALLER, SIG_B, KEY_B, "0.9.1"), Ok(()));
        // Wrong version: an older installer announced as a newer one.
        let older = verify(INSTALLER, SIG_A, KEY_A, "0.9.2").unwrap_err();
        assert!(older.contains("signiert für 0.9.1"), "{older}");
        {
            let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
            let older = verify(INSTALLER, SIG_A, KEY_A, "0.9.2").unwrap_err();
            assert_eq!(older, "signed for 0.9.1, not 0.9.2");
        }
        // requireSignedVersion: a signature that names no version is refused.
        assert_eq!(
            verify(INSTALLER, SIG_A_NO_VERSION, KEY_A, "0.9.1"),
            Err("ohne Version signiert".into())
        );
        // Tampered: one bit, one byte more, one less.
        let mut tampered = INSTALLER.to_vec();
        tampered[3] ^= 1;
        assert!(verify(&tampered, SIG_A, KEY_A, "0.9.1").is_err());
        let longer = [INSTALLER, b"x"].concat();
        assert!(verify(&longer, SIG_A, KEY_A, "0.9.1").is_err());
        assert!(verify(&INSTALLER[1..], SIG_A, KEY_A, "0.9.1").is_err());
        // Nor with the releases' key.
        assert!(verify(INSTALLER, SIG_A, pubkey(), "0.9.1").is_err());
    }

    #[test]
    fn only_a_newer_version_is_offered_with_this_systems_package() {
        let latest: Latest = serde_json::from_str(
            r#"{"version":"v0.9.1","notes":"Neu","pub_date":"2026-11-01T00:00:00Z",
                "platforms":{"windows-x86_64":{"signature":"sig","url":"https://x/setup.exe"}}}"#,
        )
        .unwrap();
        let found = newer(&latest, "0.9.0", "windows-x86_64").unwrap();
        assert_eq!(found.version, "0.9.1");
        // A manifest without `whatsNew`, and with keys no app reads, is fine.
        assert_eq!(found.whats_new, None);
        assert_eq!(
            found.package,
            Some(("https://x/setup.exe".into(), "sig".into()))
        );
        assert_eq!(
            newer(&latest, "0.9.0", "linux-x86_64").unwrap().package,
            None
        );
        assert!(newer(&latest, "0.9.1", "linux-x86_64").is_none());
        assert!(newer(&latest, "1.0.0", "linux-x86_64").is_none());
        assert!(newer(&latest, "kaputt", "linux-x86_64").is_none());
        assert!(target().contains('-'));
        // A pre-release is newer than the release before it only.
        let beta: Latest = serde_json::from_str(r#"{"version":"0.9.1-beta.2"}"#).unwrap();
        assert!(newer(&beta, "0.9.0", "linux-x86_64").is_some());
        assert!(newer(&beta, "0.9.1", "linux-x86_64").is_none());
        // What is not a manifest is refused, not offered.
        assert!(serde_json::from_str::<Latest>(r#"{"platforms":{}}"#).is_err());
        assert!(
            serde_json::from_str::<Latest>(
                r#"{"version":"0.9.1","platforms":{"windows-x86_64":{"url":"u"}}}"#
            )
            .is_err()
        );
    }

    #[test]
    fn the_native_app_reads_its_own_manifest_not_the_tauri_apps() {
        let _config = crate::platform::paths::testing::TempConfig::new("endpoint");
        assert_eq!(
            endpoint(),
            format!("{REPOSITORY}/releases/latest/download/{MANIFEST}")
        );
        assert!(!endpoint().ends_with("/latest.json"));
        assert_eq!(
            release_page("0.9.0-beta.2"),
            format!("{REPOSITORY}/releases/tag/v0.9.0-beta.2")
        );
        assert_eq!(
            release_page("v0.9.0"),
            format!("{REPOSITORY}/releases/tag/v0.9.0")
        );
    }

    #[test]
    fn checks_are_due_every_six_hours_and_after_the_clock_went_back() {
        let now = std::time::SystemTime::now();
        assert!(due(None, now));
        assert!(!due(Some(now - Duration::from_secs(60)), now));
        assert!(due(Some(now - CHECK_EVERY), now));
        assert!(due(Some(now + Duration::from_secs(3600)), now));
    }

    /// Offline at start, or the 404 while a release has no assets yet: the
    /// next try comes after [`RETRY_AFTER`], not six hours later.
    #[test]
    fn a_failed_check_is_tried_again_soon() {
        let mut updater = Updater::new(Install::Manual);
        let offline = Problem {
            text: "offline".into(),
            detail: Some("refused".into()),
        };
        updater.checking = Some(Arc::new(Mutex::new(Some(Err(offline)))));
        updater.take_check();
        assert_eq!(updater.error.as_deref(), Some("offline"));
        assert_eq!(updater.detail.as_deref(), Some("refused"));
        let (wall, now) = (SystemTime::now(), Instant::now());
        assert!(!updater.wants_check(wall, now));
        assert!(updater.wants_check(wall, now + RETRY_AFTER));
        // An answer: the next look in six hours.
        updater.checking = Some(Arc::new(Mutex::new(Some(Ok(None)))));
        updater.take_check();
        let wall = SystemTime::now();
        assert!(!updater.wants_check(wall, now + RETRY_AFTER));
        let later = CHECK_EVERY + Duration::from_secs(1);
        assert!(updater.wants_check(wall + later, now + later));
    }

    #[test]
    fn old_download_folders_are_removed_and_nothing_else() {
        let root = temp_dir("clean");
        let old = root.join("gelabber-0.9.1-updater-4242");
        let other = root.join("gelabber-ui-tests-4242");
        for dir in [&old, &other] {
            std::fs::create_dir_all(dir).unwrap();
            std::fs::write(dir.join("gelabber-setup.exe"), b"MZ").unwrap();
        }
        clean_downloads(&root, Duration::from_secs(3600));
        assert!(old.exists(), "not old enough yet");
        clean_downloads(&root, Duration::ZERO);
        assert!(!old.exists());
        assert!(other.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A manifest may name a body without end: the download stops at the cap.
    #[test]
    fn a_download_larger_than_the_cap_is_refused() {
        use std::io::{Read as _, Write as _};
        // With its length said, and without (read until the server closes).
        let (addr, _) = serve(vec![("application/octet-stream", INSTALLER.to_vec())]);
        let sized = format!("http://{addr}/gelabber-setup.exe");
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let unsized_ = format!(
            "http://{}/gelabber-setup.exe",
            listener.local_addr().unwrap()
        );
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut request = [0u8; 4096];
                let _ = stream.read(&mut request);
                let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n");
                for _ in 0..64 {
                    if stream.write_all(&[0u8; 1024]).is_err() {
                        return;
                    }
                }
            }
        });
        let dir = temp_dir("capped");
        let client = gelabber_client::Client::new("http://127.0.0.1:9").unwrap();
        let http = download_client().unwrap();
        for url in [sized, unsized_] {
            let result = client.block_on(download_capped(
                &http,
                &url,
                SIG_A,
                KEY_A,
                "0.9.1",
                &dir,
                16,
                |_, _| {},
            ));
            let problem = result.unwrap_err();
            assert_eq!(problem.text, "Das Update ist zu groß.", "{url}");
            assert_eq!(
                problem.detail.as_deref(),
                Some("gelabber-setup.exe: > 16 bytes")
            );
        }
        assert!(!dir.exists());
    }

    #[test]
    fn a_check_reads_latest_json_from_the_endpoint() {
        let (addr, _) = serve(vec![(
            "application/json",
            br#"{"version":"99.0.0","platforms":{}}"#.to_vec(),
        )]);
        let _config = crate::platform::paths::testing::TempConfig::new("update");
        // SAFETY: the TempConfig lock keeps environment tests apart.
        unsafe {
            std::env::set_var(
                "GELABBER_UPDATE_ENDPOINT",
                format!("http://{addr}/latest.json"),
            )
        };
        let client = gelabber_client::Client::new("http://127.0.0.1:9").unwrap();
        let http = client.http().reqwest().clone();
        let found = client.block_on(check(http));
        // SAFETY: as above.
        unsafe { std::env::remove_var("GELABBER_UPDATE_ENDPOINT") };
        assert_eq!(found.unwrap().unwrap().version, "99.0.0");
        assert!(auto_check());
    }

    /// A local HTTP server answering one request per body, in order; the
    /// paths it was asked for.
    fn serve(bodies: Vec<(&'static str, Vec<u8>)>) -> (std::net::SocketAddr, Slot<Vec<String>>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let asked: Slot<Vec<String>> = Arc::new(Mutex::new(Some(Vec::new())));
        let log = asked.clone();
        std::thread::spawn(move || {
            for (kind, body) in bodies {
                let Ok((mut stream, _)) = listener.accept() else {
                    return;
                };
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let request = String::from_utf8_lossy(&buf[..n]);
                let path = request.split(' ').nth(1).unwrap_or_default().to_owned();
                if let Some(log) = log.lock().as_mut() {
                    log.push(path);
                }
                let status = if kind == "404" {
                    "404 Not Found"
                } else {
                    "200 OK"
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                // In two parts, so progress is heard more than once.
                let half = body.len() / 2;
                let _ = stream.write_all(&body[..half]);
                let _ = stream.flush();
                std::thread::sleep(Duration::from_millis(20));
                let _ = stream.write_all(&body[half..]);
            }
        });
        (addr, asked)
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "gelabber-update-{name}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    /// No server at the address: the plain sentence, and what the system
    /// said only as the detail (GEL-540).
    #[test]
    fn a_download_without_a_server_says_so_plainly() {
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let url = format!("http://127.0.0.1:{port}/download/v0.9.1/setup.exe");
        let dir = temp_dir("download-offline");
        let client = gelabber_client::Client::new("http://127.0.0.1:9").unwrap();
        let http = download_client().unwrap();
        let problem = client
            .block_on(download(
                &http,
                &url,
                SIG_A,
                KEY_A,
                "0.9.1",
                &dir,
                |_, _| {},
            ))
            .unwrap_err();
        assert_eq!(problem.text, gelabber_i18n::shell::network_unreachable());
        let detail = problem.detail.unwrap();
        assert!(detail.to_lowercase().contains("refused"), "{detail}");
        assert!(!dir.exists());
    }

    #[test]
    fn a_signed_installer_is_downloaded_into_the_folder_and_a_forged_one_is_not() {
        let tampered = [INSTALLER, b"!"].concat();
        let (addr, asked) = serve(vec![
            ("application/octet-stream", INSTALLER.to_vec()),
            ("application/octet-stream", tampered),
            ("404", b"gone".to_vec()),
        ]);
        let url = format!("http://{addr}/download/v0.9.1/gelabber-native-windows-x64-setup.exe");
        let dir = temp_dir("download");
        let client = gelabber_client::Client::new("http://127.0.0.1:9").unwrap();
        let http = download_client().unwrap();
        let heard = Mutex::new(Vec::new());
        let path = client
            .block_on(download(
                &http,
                &url,
                SIG_A,
                KEY_A,
                "0.9.1",
                &dir,
                |done, total| heard.lock().push((done, total)),
            ))
            .unwrap();
        assert_eq!(path, dir.join("gelabber-native-windows-x64-setup.exe"));
        assert_eq!(std::fs::read(&path).unwrap(), INSTALLER);
        let heard = heard.into_inner();
        let size = INSTALLER.len() as u64;
        assert_eq!(heard.first(), Some(&(0, Some(size))));
        assert_eq!(heard.last(), Some(&(size, Some(size))));
        std::fs::remove_file(&path).unwrap();

        // A changed file is not written at all.
        let forged = client.block_on(download(
            &http,
            &url,
            SIG_A,
            KEY_A,
            "0.9.1",
            &dir,
            |_, _| {},
        ));
        let forged = forged.unwrap_err();
        assert_eq!(
            forged.text,
            "Die Signatur des Updates stimmt nicht. Es wird nicht installiert."
        );
        assert!(forged.detail.is_some());
        assert!(!path.exists());
        let missing = client.block_on(download(
            &http,
            &url,
            SIG_A,
            KEY_A,
            "0.9.1",
            &dir,
            |_, _| {},
        ));
        // The status sits behind Details, not in the sentence (GEL-540).
        let missing = missing.unwrap_err();
        assert_eq!(missing.text, texts::update_download_rejected());
        let detail = missing.detail.unwrap();
        assert!(detail.contains("404"), "{detail}");
        assert_eq!(
            asked.lock().as_ref().unwrap().as_slice(),
            ["/download/v0.9.1/gelabber-native-windows-x64-setup.exe"; 3]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Each failure is a sentence people read, without what the system
    /// said: that sits behind Details (GEL-270).
    #[test]
    fn a_problem_says_its_cause_only_behind_details() {
        let raw = "RAW-CAUSE 0x2a";
        let io = std::io::Error::other(raw);
        let status = reqwest::StatusCode::FORBIDDEN;
        for problem in [
            Problem::answered("latest-native.json", status),
            Problem::rejected("setup-RAW-CAUSE.exe", status),
            Problem::too_large("setup-RAW-CAUSE.exe", 16),
            Problem::bad_signature(raw.into()),
            Problem::not_stored(Path::new("/tmp/RAW-CAUSE"), &io),
            Problem::not_started(&raw),
            Problem::setting_not_saved(raw.into()),
        ] {
            assert!(!problem.text.contains("RAW-CAUSE"), "{problem:?}");
            assert!(!problem.text.contains("403"), "{problem:?}");
            assert!(problem.text.ends_with('.'), "a sentence: {problem:?}");
            let detail = problem.detail.as_deref().unwrap_or_default();
            assert!(
                detail.contains("RAW-CAUSE") || detail.contains("403"),
                "{problem:?}"
            );
        }
    }

    /// One answer, as raw HTTP, to the first request.
    fn answer(response: Vec<u8>) -> std::net::SocketAddr {
        use std::io::{Read as _, Write as _};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut request = [0u8; 4096];
                let _ = stream.read(&mut request);
                let _ = stream.write_all(&response);
            }
        });
        addr
    }

    /// A refused, forged or oversized download: the notice says why in a
    /// sentence, the Details line what the server or the check said
    /// (GEL-270).
    #[test]
    fn a_failed_download_says_why_in_plain_words() {
        let _pending = PENDING_TESTS.lock();
        let client = gelabber_client::Client::new("http://127.0.0.1:9").unwrap();
        let ok = |body: &[u8]| {
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            [head.as_bytes(), body].concat()
        };
        let cases = [
            (
                b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    .to_vec(),
                texts::update_download_rejected(),
                "setup.exe: 403 Forbidden",
            ),
            (
                ok(&[INSTALLER, b"!"].concat()),
                texts::update_bad_signature(),
                "",
            ),
            (
                b"HTTP/1.1 200 OK\r\nContent-Length: 1073741824\r\nConnection: close\r\n\r\n"
                    .to_vec(),
                texts::update_too_large(),
                "setup.exe: > 536870912 bytes",
            ),
        ];
        for (response, text, detail) in cases {
            let addr = answer(response);
            let mut updater = Updater::new(Install::Setup {
                dir: temp_dir("failed-download"),
            });
            updater.key = KEY_A;
            updater.next = Instant::now() + Duration::from_secs(3600);
            updater.set_found(Some(Found {
                version: "0.9.1".into(),
                whats_new: None,
                package: Some((format!("http://{addr}/setup.exe"), SIG_A.into())),
            }));
            updater.requested = true;
            assert!(!updater.tick(&client, Instant::now(), false));
            assert!(!until_downloaded(&mut updater, &client));
            assert_eq!(updater.phase, Phase::Failed(text.into()), "{text}");
            let shown = updater.detail.clone().expect("the detail");
            assert!(shown.contains(detail), "{shown}");
            assert!(!text.contains(&shown), "{text}");
            assert_eq!(updater.notice().unwrap().text(), text);
            assert_eq!(*PENDING.lock(), None);
        }
    }

    #[test]
    fn a_download_lands_under_a_plain_name_only() {
        assert_eq!(file_name("https://x/a/setup.exe?raw=1"), "setup.exe");
        assert_eq!(
            file_name("https://x/a/..%2F..%2Fevil.exe"),
            "gelabber-setup.exe"
        );
        assert_eq!(file_name("https://x/a/"), "gelabber-setup.exe");
        assert_eq!(file_name("https://x/.."), "gelabber-setup.exe");
        assert!(download_dir("0.9.1").starts_with(std::env::temp_dir()));
    }

    #[test]
    fn the_setup_runs_passively_into_the_same_folder_with_the_apps_arguments() {
        let dir = Path::new(r"C:\Users\Anna Berg\AppData\Local\Gelabber");
        let args = ["--server".to_owned(), "https://gelabber.example.org".into()];
        assert_eq!(
            installer_parameters(&args, dir),
            r#"/P /UPDATE /R /ARGS --server "https://gelabber.example.org" /D=C:\Users\Anna Berg\AppData\Local\Gelabber"#
        );
        assert_eq!(
            installer_parameters(&[], dir),
            r"/P /UPDATE /R /ARGS /D=C:\Users\Anna Berg\AppData\Local\Gelabber"
        );
        // The updater plugin's escaping.
        assert_eq!(nsis_arg(""), r#""""#);
        assert_eq!(nsis_arg("a b"), r#""a b""#);
        assert_eq!(nsis_arg(r#"say "hi""#), r#""say \"hi\"""#);
        assert_eq!(nsis_arg(r"C:\dir\ x\"), r#""C:\dir\ x\\""#);
        // The options installer.nsi reads.
        let nsi = include_str!("../../../packaging/native/windows/installer.nsi");
        for option in ["\"/P\"", "\"/UPDATE\"", "\"/R\"", "\"/ARGS\""] {
            assert!(
                nsi.contains(&format!("GetOptions}} $R0 {option}")),
                "{option}"
            );
        }
        assert!(nsi.contains(r#"InstallDirRegKey HKCU "${MANUPRODUCTKEY}" """#));
    }

    #[test]
    fn without_an_accepted_update_nothing_runs_after_the_window_closed() {
        let _pending = PENDING_TESTS.lock();
        assert_eq!(run_pending(), Ok(false));
        #[cfg(not(windows))]
        {
            *PENDING.lock() = Some(("/tmp/setup.exe".into(), "/tmp".into()));
            assert!(run_pending().is_err());
            assert_eq!(run_pending(), Ok(false));
        }
    }

    #[test]
    fn the_way_it_was_installed_decides_the_offer() {
        let none = |_: &Path| false;
        let all = |_: &Path| true;
        let setup = Install::of("windows", Path::new(r"C:\Gelabber\gelabber.exe"), |p| {
            p.ends_with("uninstall.exe")
        });
        assert!(matches!(setup, Install::Setup { .. }));
        assert_eq!(
            Install::of("windows", Path::new(r"C:\Downloads\gelabber.exe"), none),
            Install::Manual
        );
        assert_eq!(
            Install::of("linux", Path::new("/opt/gelabber/gelabber"), none),
            Install::Pacman
        );
        assert_eq!(
            Install::of("linux", Path::new("/opt/gelabber-desktop/gelabber"), all),
            Install::Manual
        );
        assert_eq!(
            Install::of(
                "linux",
                Path::new("/home/a/gelabber-native-linux-x64/gelabber"),
                all
            ),
            Install::Manual
        );
        // The PKGBUILD's folder.
        let pkgbuild = include_str!("../../../packaging/arch/native/PKGBUILD");
        assert!(pkgbuild.contains(&format!("\"${{pkgdir}}{PACMAN_DIR}/gelabber\"")));
        // By line: a Windows checkout may end them with CRLF.
        assert!(
            pkgbuild
                .lines()
                .any(|l| l == format!("pkgname={PACMAN_PACKAGE}"))
        );

        let found = Found {
            version: "0.9.1".into(),
            whats_new: None,
            package: Some(("u".into(), "s".into())),
        };
        let unsigned = Found {
            package: None,
            ..found.clone()
        };
        assert_eq!(Offer::for_install(&setup, &found), Offer::Restart);
        assert_eq!(Offer::for_install(&setup, &unsigned), Offer::Download);
        assert_eq!(
            Offer::for_install(&Install::Pacman, &found),
            Offer::PackageManager
        );
        assert_eq!(
            Offer::for_install(&Install::Manual, &found),
            Offer::Download
        );
    }

    #[test]
    fn the_notice_says_what_the_tauri_banner_says() {
        let banner = include_str!("../../../parity/reference/update-banner.js");
        let mut notice = Notice::new("0.9.1", Offer::Restart);
        assert_eq!(
            notice.text(),
            "Gelabber 0.9.1 ist da. Zum Installieren startet die App neu."
        );
        assert!(
            banner.contains("`Gelabber ${version} ist da. Zum Installieren startet die App neu.`")
        );
        assert_eq!(notice.buttons()[0].0, "Update installieren");
        assert_eq!(notice.buttons()[1].0, "Später");
        assert!(banner.contains(r#"button("Update installieren", true)"#));
        assert!(banner.contains(r#"button("Später", false)"#));
        assert!(notice.enabled());
        notice.phase = Phase::Downloading {
            downloaded: 0,
            total: None,
        };
        assert_eq!(notice.text(), "Update wird geladen …");
        notice.phase = Phase::Downloading {
            downloaded: 19,
            total: Some(47),
        };
        assert_eq!(notice.text(), "Update wird geladen … 40 %");
        {
            let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
            assert_eq!(notice.text(), "Downloading the update… 40%");
        }
        assert!(banner.contains("`Update wird geladen …${percent}`"));
        assert!(!notice.enabled());
        assert_eq!(notice.progress(), Some(19.0 / 47.0));
        notice.phase = Phase::Installing;
        assert_eq!(
            notice.text(),
            "Update wird installiert, Gelabber startet neu …"
        );
        assert!(banner.contains("\"Update wird installiert, Gelabber startet neu …\""));
        notice.phase = Phase::Failed("kaputt".into());
        assert_eq!(notice.text(), "kaputt");
        assert!(notice.enabled());
        assert_eq!(notice.progress(), None);
        // The theme's colours, as `paint` takes them from it.
        for token in [
            "--lr-panel",
            "--lr-border",
            "--lr-text",
            "--lr-accent",
            "--lr-accent-ink",
            "--lr-border-strong",
        ] {
            assert!(banner.contains(&format!("var({token})")), "{token}");
        }

        let link = Notice::new("0.9.1", Offer::Download);
        assert_eq!(link.text(), "Gelabber 0.9.1 ist da.");
        assert_eq!(link.buttons()[0].0, "Update herunterladen");
        let pacman = Notice::new("0.9.1", Offer::PackageManager);
        assert!(pacman.text().contains("pacman (Paket gelabber-desktop)"));
        assert_eq!(pacman.buttons(), [("Später", Click::Later)]);
    }

    #[test]
    fn the_call_lock_holds_during_a_call_and_a_minute_after() {
        let mut lock = CallLock::default();
        let t = Instant::now();
        assert!(!lock.locked(false, t));
        assert!(lock.locked(true, t));
        assert!(lock.locked(false, t + Duration::from_secs(59)));
        assert!(!lock.locked(false, t + BUSY_AFTER));
        // A clock read out of order does not lift it early.
        assert!(lock.locked(true, t + BUSY_AFTER));
        assert!(lock.locked(false, t));
    }

    #[test]
    fn a_call_hides_the_notice_and_refuses_the_install_as_the_tauri_app() {
        let _pending = PENDING_TESTS.lock();
        let _config = crate::platform::paths::testing::TempConfig::new("update-lock");
        let client = gelabber_client::Client::new("http://127.0.0.1:9").unwrap();
        let dir = temp_dir("lock");
        let mut updater = Updater::new(Install::Setup { dir: dir.clone() });
        updater.set_found(Some(Found {
            version: "0.9.1".into(),
            whats_new: None,
            package: Some(("http://127.0.0.1:9/setup.exe".into(), SIG_A.into())),
        }));
        updater.next = Instant::now() + Duration::from_secs(3600);
        assert!(!updater.tick(&client, Instant::now(), false));
        assert_eq!(updater.notice().unwrap().offer, Offer::Restart);
        // In a call: no notice, and "Update installieren" cannot have been clicked.
        assert!(!updater.tick(&client, Instant::now(), true));
        assert_eq!(updater.notice(), None);
        // Nor an entry in the user menu, whose click would fail unseen.
        let ctx = egui::Context::default();
        updater.setup(&ctx);
        let view = setup_view(&ctx).unwrap();
        assert!(view.in_call);
        assert_eq!(view.waiting(), None);
        // The download was done when a call began: refused, not put off.
        updater.ready = Some(dir.join("setup.exe"));
        updater.phase = Phase::Ready;
        assert!(!updater.tick(&client, Instant::now(), true));
        assert_eq!(*PENDING.lock(), None);
        assert_eq!(updater.phase, Phase::Failed(in_call().into()));
        // A minute after the call the notice says so, and nothing installs.
        updater.lock.last_busy = Some(Instant::now() - BUSY_AFTER);
        assert!(!updater.tick(&client, Instant::now(), false));
        assert_eq!(*PENDING.lock(), None);
        let notice = updater.notice().unwrap();
        assert_eq!(notice.text(), in_call());
        assert!(notice.enabled());
        // "Update installieren" again: the loaded installer, into the same folder.
        updater.requested = true;
        assert!(updater.tick(&client, Instant::now(), false));
        assert_eq!(updater.phase, Phase::Installing);
        assert_eq!(
            PENDING.lock().take(),
            Some((dir.join("setup.exe"), dir.clone()))
        );
        assert_eq!(
            updater.notice().unwrap().text(),
            "Update wird installiert, Gelabber startet neu …"
        );
    }

    /// The update controls (Settings › App, the setup screen): the line as
    /// setup.js writes it, the switch into update.json, and whether the app
    /// installs updates itself.
    #[test]
    fn the_setup_section_shows_switches_and_says_what_setup_js_says() {
        let _config = crate::platform::paths::testing::TempConfig::new("update-setup");
        let view = |checking, available: Option<&str>, checked, error: Option<&str>| SetupView {
            current: "0.9.0".into(),
            auto_check: true,
            checking,
            available: available.map(str::to_owned),
            checked,
            error: error.map(str::to_owned),
            ..SetupView::default()
        };
        assert_eq!(view(false, None, false, None).line(), "Installiert: 0.9.0.");
        assert_eq!(
            view(true, Some("0.9.1"), true, None).line(),
            "Installiert: 0.9.0. Suche läuft …"
        );
        assert_eq!(
            view(false, Some("0.9.1"), true, None).line(),
            "Installiert: 0.9.0. Verfügbar: 0.9.1."
        );
        assert_eq!(
            view(false, None, true, None).line(),
            "Installiert: 0.9.0. Das ist die neueste Version."
        );
        // A failed check knows of no newer version, so it claims none (GEL-72).
        let failed = Some(texts::update_server_error());
        assert_eq!(
            view(false, None, true, failed).line(),
            "Installiert: 0.9.0. Letzte Suche: Der Update-Server hat mit einem Fehler geantwortet."
        );
        assert_eq!(
            view(false, Some("0.9.1"), true, failed).line(),
            "Installiert: 0.9.0. Verfügbar: 0.9.1. Letzte Suche: Der Update-Server hat mit einem Fehler geantwortet."
        );

        let mut downloading = view(false, Some("0.9.1"), true, None);
        downloading.notice = Some(Notice {
            version: "0.9.1".into(),
            offer: Offer::Restart,
            phase: Phase::Downloading {
                downloaded: 1,
                total: Some(4),
            },
            whats_new: None,
        });
        assert_eq!(downloading.status(), "Update wird geladen … 25 %");
        assert!(downloading.installing() && !downloading.can_install());
        let mut failed = downloading.clone();
        failed.notice.as_mut().unwrap().phase = Phase::Failed("kaputt".into());
        assert_eq!(
            failed.status(),
            "Installiert: 0.9.0. Verfügbar: 0.9.1. kaputt"
        );
        assert!(failed.can_install());

        let ctx = Context::default();
        let mut manual = Updater::new(Install::Manual);
        manual.setup(&ctx);
        let tarball = setup_view(&ctx).unwrap();
        assert!(!tarball.installs, "the tarball does not install itself");
        // Its update links the release page; "Update installieren" does nothing.
        manual.set_found(Some(Found {
            version: "0.9.1".into(),
            whats_new: None,
            package: None,
        }));
        ask(&ctx, SetupAsk::Install);
        manual.setup(&ctx);
        assert!(!manual.requested);
        assert_eq!(
            setup_view(&ctx).unwrap().notice.map(|n| n.offer),
            Some(Offer::Download)
        );

        let mut updater = Updater::new(Install::Setup {
            dir: temp_dir("setup-section"),
        });
        updater.setup(&ctx);
        let shown = setup_view(&ctx).unwrap();
        assert!(shown.installs);
        assert!(shown.auto_check && !shown.checking && !shown.checked);
        assert_eq!(shown.current, env!("CARGO_PKG_VERSION"));
        ask(&ctx, SetupAsk::AutoCheck(false));
        updater.setup(&ctx);
        assert!(!setup_view(&ctx).unwrap().auto_check);
        assert!(!auto_check(), "written to update.json");
        ask(&ctx, SetupAsk::AutoCheck(true));
        updater.setup(&ctx);
        assert!(auto_check());
    }

    /// Ticks until the download is over; whether the last tick asked the
    /// app to end.
    fn until_downloaded(updater: &mut Updater, client: &Client) -> bool {
        let mut end = false;
        while matches!(updater.phase, Phase::Downloading { .. }) {
            std::thread::sleep(Duration::from_millis(10));
            end = updater.tick(client, Instant::now(), false);
        }
        end
    }

    #[test]
    fn restart_downloads_checks_and_then_asks_the_app_to_end() {
        let _pending = PENDING_TESTS.lock();
        let (addr, _) = serve(vec![("application/octet-stream", INSTALLER.to_vec())]);
        let client = gelabber_client::Client::new("http://127.0.0.1:9").unwrap();
        let dir = temp_dir("install");
        let mut updater = Updater::new(Install::Setup { dir: dir.clone() });
        updater.key = KEY_A;
        updater.next = Instant::now() + Duration::from_secs(3600);
        updater.set_found(Some(Found {
            version: "0.9.1".into(),
            whats_new: None,
            package: Some((format!("http://{addr}/setup.exe"), SIG_A.into())),
        }));
        updater.requested = true;
        assert!(!updater.tick(&client, Instant::now(), false));
        // The pass that sees it checked ends the app and leaves the
        // installer to main.rs.
        assert!(until_downloaded(&mut updater, &client));
        assert_eq!(updater.phase, Phase::Installing);
        let (installer, into) = PENDING.lock().take().unwrap();
        assert_eq!(into, dir);
        assert_eq!(installer, download_dir("0.9.1").join("setup.exe"));
        assert_eq!(std::fs::read(&installer).unwrap(), INSTALLER);
        let _ = std::fs::remove_dir_all(download_dir("0.9.1"));
    }

    /// "Update installieren" on the setup screen: no app, no server's
    /// client; the same download and check, then the app is to end.
    #[test]
    fn the_setup_screen_installs_without_an_app() {
        let _pending = PENDING_TESTS.lock();
        let (addr, _) = serve(vec![("application/octet-stream", INSTALLER.to_vec())]);
        let ctx = Context::default();
        let dir = temp_dir("install-setup");
        let mut updater = Updater::new(Install::Setup { dir: dir.clone() });
        updater.key = KEY_A;
        updater.set_found(Some(Found {
            version: "0.9.1".into(),
            whats_new: None,
            package: Some((format!("http://{addr}/setup.exe"), SIG_A.into())),
        }));
        updater.dismissed = Some("0.9.1".into());
        // The call left on the way here ("Instanz wechseln …") ended just now.
        assert!(updater.lock.locked(true, Instant::now()));
        ask(&ctx, SetupAsk::Install);
        updater.setup(&ctx);
        assert!(updater.requested);
        // The notice shows how far it is, also after "Später".
        assert!(updater.notice().is_some());
        while !updater.tick_setup(&ctx) {
            assert!(
                !matches!(updater.phase, Phase::Failed(_)),
                "{:?}",
                updater.phase
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(updater.phase, Phase::Installing);
        let (installer, into) = PENDING.lock().take().unwrap();
        assert_eq!(into, dir);
        assert_eq!(std::fs::read(&installer).unwrap(), INSTALLER);
        let _ = std::fs::remove_dir_all(download_dir("0.9.1"));
    }

    #[test]
    fn an_installer_of_another_key_is_refused_and_can_be_tried_again() {
        let _pending = PENDING_TESTS.lock();
        let (addr, _) = serve(vec![("application/octet-stream", INSTALLER.to_vec())]);
        let client = gelabber_client::Client::new("http://127.0.0.1:9").unwrap();
        let mut updater = Updater::new(Install::Setup {
            dir: temp_dir("restart"),
        });
        updater.next = Instant::now() + Duration::from_secs(3600);
        updater.set_found(Some(Found {
            version: "0.9.1".into(),
            whats_new: None,
            package: Some((format!("http://{addr}/setup.exe"), SIG_A.into())),
        }));
        updater.requested = true;
        assert!(!updater.tick(&client, Instant::now(), false));
        assert!(matches!(updater.phase, Phase::Downloading { .. }));
        assert!(!updater.notice().unwrap().enabled());
        // The releases' key refuses the test installer: the notice says so
        // and can be tried again.
        assert!(!until_downloaded(&mut updater, &client));
        let Phase::Failed(reason) = &updater.phase else {
            panic!("{:?}", updater.phase)
        };
        assert!(
            reason.starts_with("Die Signatur des Updates stimmt nicht"),
            "{reason}"
        );
        assert!(updater.notice().unwrap().enabled());
        assert_eq!(*PENDING.lock(), None);
    }

    /// "Später" puts the notice away, not the update: the setup view, which
    /// Settings › App and the user menu read, still offers it (GEL-270).
    #[test]
    fn later_hides_the_notice_and_keeps_the_update() {
        use egui_kittest::kittest::Queryable;
        let _config = crate::platform::paths::testing::TempConfig::new("update-later");
        let updater = Arc::new(Mutex::new(Updater::new(Install::Manual)));
        updater.lock().set_found(Some(Found {
            version: "0.9.1".into(),
            whats_new: None,
            package: None,
        }));
        let u = updater.clone();
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(1280.0, 800.0))
            .build_ui(move |ui| {
                crate::fonts::install(ui.ctx());
                let mut updater = u.lock();
                updater.setup(ui.ctx());
                updater.paint(ui.ctx());
            });
        harness.run_steps(3);
        harness.get_by_label("Update herunterladen");
        harness.get_by_label("Später").click();
        harness.run_steps(3);
        assert!(harness.query_by_label("Update herunterladen").is_none());
        assert_eq!(updater.lock().notice(), None);
        let view = setup_view(&harness.ctx).unwrap();
        let waiting = view.waiting().expect("the update, after Später");
        assert_eq!(
            (waiting.version.as_str(), waiting.offer),
            ("0.9.1", Offer::Download)
        );
    }

    /// The manifest as release.yml writes it for a version with a text for
    /// members (GEL-286).
    const WITH_WHATS_NEW: &str = r#"{"version":"0.18.0","pub_date":"2026-12-01T00:00:00Z",
        "whatsNew":{"de":"Neu: Räume.","en":"New: rooms."},
        "platforms":{"linux-x86_64":{"signature":"sig","url":"https://x/a.tar.gz"}}}"#;

    #[test]
    fn the_manifest_carries_what_is_new_into_the_update_found() {
        let latest: Latest = serde_json::from_str(WITH_WHATS_NEW).unwrap();
        let found = newer(&latest, "0.17.0", "linux-x86_64").unwrap();
        assert_eq!(
            found.whats_new,
            Some(Localized {
                de: "Neu: Räume.".into(),
                en: "New: rooms.".into(),
            })
        );
        // A text that does not parse costs the text, not the update.
        for broken in [
            r#""Neu""#,
            r#"{"de":"Neu"}"#,
            r#"{"de":"Neu","en":" "}"#,
            "null",
        ] {
            let json = format!(r#"{{"version":"0.18.0","whatsNew":{broken}}}"#);
            let latest: Latest = serde_json::from_str(&json).expect(&json);
            let found = newer(&latest, "0.17.0", "linux-x86_64").expect(&json);
            assert_eq!(found.whats_new, None, "{json}");
        }
    }

    /// GEL-286: the update notice says what is new in the version it
    /// offers, in the interface's language, before the restart; not once
    /// the download runs.
    #[test]
    fn the_offer_says_what_is_new_in_the_interfaces_language() {
        use egui_kittest::kittest::{NodeT, Queryable};
        let latest: Latest = serde_json::from_str(WITH_WHATS_NEW).unwrap();
        let updater = Arc::new(Mutex::new(Updater::new(Install::Manual)));
        updater
            .lock()
            .set_found(newer(&latest, "0.17.0", "linux-x86_64"));
        let status = |locale| {
            let _locale = gelabber_i18n::on_this_thread(locale);
            let u = updater.clone();
            let mut harness = egui_kittest::Harness::builder()
                .with_size(egui::vec2(1280.0, 800.0))
                .build_ui(move |ui| {
                    crate::fonts::install(ui.ctx());
                    u.lock().paint(ui.ctx());
                });
            harness.run_steps(3);
            let node = harness.get_by_role(egui::accesskit::Role::Status);
            node.accesskit_node().label().unwrap_or_default()
        };
        assert_eq!(
            status(gelabber_i18n::Locale::De),
            "Gelabber 0.18.0 ist da. Neu: Räume."
        );
        assert_eq!(
            status(gelabber_i18n::Locale::En),
            "Gelabber 0.18.0 is here. New: rooms."
        );
        updater.lock().phase = Phase::Downloading {
            downloaded: 1,
            total: Some(2),
        };
        let notice = updater.lock().notice().unwrap();
        assert_eq!(notice.detail(), None);
    }

    #[test]
    fn the_notice_paints_and_its_buttons_answer() {
        use egui_kittest::kittest::Queryable;
        let notice = Arc::new(Mutex::new(Notice::new("0.9.1", Offer::Restart)));
        let clicks = Arc::new(Mutex::new(Vec::new()));
        let (n, c) = (notice.clone(), clicks.clone());
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(1280.0, 800.0))
            .build_ui(move |ui| {
                // The app's fonts, which the notice is set in.
                crate::fonts::install(ui.ctx());
                if let Some(click) = n.lock().paint(ui.ctx()) {
                    c.lock().push(click);
                }
            });
        harness.run_steps(3);
        harness.get_by_label("Update installieren").click();
        harness.run_steps(2);
        harness.get_by_label("Später").click();
        harness.run_steps(2);
        assert_eq!(*clicks.lock(), [Click::Restart, Click::Later]);
        // At work: the buttons show but do nothing.
        notice.lock().phase = Phase::Downloading {
            downloaded: 1,
            total: Some(2),
        };
        harness.run_steps(2);
        harness.get_by_label("Update wird geladen … 50 %");
        harness.get_by_label("Update installieren").click();
        harness.run_steps(2);
        assert_eq!(clicks.lock().len(), 2);
    }
}
