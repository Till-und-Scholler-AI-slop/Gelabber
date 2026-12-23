//! Gelabber's native client core: the REST API, the gateway and the state
//! the interface draws, without any UI toolkit. The interface reads
//! [`Client::state`] each frame and sends work with the command methods
//! (`commands.rs`), which run on the client's own tokio runtime.

pub mod api;
pub mod badges;
mod blocks;
mod commands;
pub mod device_sign_in;
pub mod forums;
mod friends;
pub mod gateway;
pub mod http;
mod list_moves;
pub mod media_cache;
pub mod models;
pub mod name_style;
pub mod network;
mod nicknames;
pub mod oidc;
mod outbox;
pub mod presence;
pub mod preview;
mod privacy;
mod rail;
pub mod rank;
mod server_tag;
pub mod store;
pub mod version;
mod voice;
mod whiteboard;

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Weak};
use std::time::Instant;

use parking_lot::{Mutex, RwLock, RwLockReadGuard};

pub use api::{FriendTarget, HistoryQuery, SearchQuery, SearchScope};
pub use commands::{
    BookmarkChange, ForwardTarget, InviteSend, SAVE_EVENT, ScheduledChange, SettingTarget,
    call_answer_op, clear_whiteboard_op,
};
pub use device_sign_in::{
    DeviceSignInCode, DeviceSignInLookup, DeviceSignInPoll, approve_device_url, format_device_code,
    normalize_device_code,
};
pub use forums::{
    FORUM_TAG_NAME_MAX, FORUM_TAGS_MAX, ForumTag, ForumTagChanges, ForumTagPatch, HitPlace,
    NewPost, POST_TITLE_MAX, PostCard, PostList, PostPatch, PostPlace, PostQuery, PostSort,
    Publication, new_post_op, post_op,
};
pub use friends::FriendAction;
pub use gateway::{FocusClaim, Gateway, GatewayConfig, GatewayEvent, GatewayStatus};
pub use http::{ApiError, Download, DownloadError, Http, LimitScope, Progress, error_message};
pub use list_moves::{ChannelPlace, ListDrop, ListMove, ListRow, ListSlot, MOVE_IN_LIST, SlotKind};
pub use media_cache::{FetchError, MediaCache};
pub use models::*;
pub use name_style::{NamePaint, NameStyle, RoleIcon};
pub use network::NetworkFault;
pub use nicknames::{NICKNAME_MAX, Nickname, SERVER_NICKNAME_MAX, Shown, nickname_input};
pub use preview::{Preview, preview_detail};
pub use privacy::{FriendRequestsFrom, Privacy, PrivacyPatch, SET_PRIVACY};
pub use rail::{ARRANGE_RAIL, FOLDER_NAME_MAX, RailItem, RailLayout, RailPlace};
pub use server_tag::{SET_SERVER_TAG, ServerTagChoice, ServerTagChoices};
pub use store::{
    AccountClosed, ChannelMessages, LivePicture, Notice, Occupancy, OpState, OutgoingFile,
    PendingMessage, ProfileOf, SendError, SendStatus, Session, SessionEnd, State, StatusRights,
    StoredSend, Undo, View, VoiceCall, VoiceOccupant, VoiceSelf, Whiteboard, profile_op,
};
pub use voice::Voice;
pub use whiteboard::{
    BOARD_NOTE_MAX, BOARD_POINTS_MAX, BOARD_REACH, BoardColor, BoardElement, BoardPage,
    BoardRemoval, BoardShape, BoardSize,
};

/// Called whenever the state changes, so the interface repaints.
pub type Repaint = Arc<dyn Fn() + Send + Sync>;

/// Sees every sequenced chat event after the state took it (the desktop
/// app's notifications). Runs on the client runtime: keep it short.
pub type EventTap = Arc<dyn Fn(&EventFrame) + Send + Sync>;

/// Sees the gateway's `ready`, `sig` and `err` after the state took them
/// in, for the call (gelabber-call), which keeps its own room state.
pub type VoiceHook = Arc<dyn Fn(&GatewayEvent) + Send + Sync>;

/// Sees every frame this client sends on the gateway socket, whether or not
/// one is open (tests of the call, which has no socket).
pub type FrameTap = Arc<dyn Fn(&models::ClientFrame) + Send + Sync>;

/// A voice command, run in the order the commands were given.
type VoiceJob = Box<dyn FnOnce(&Client) + Send>;

/// Input-driven state that lives outside [`State`] so the UI thread can
/// update it without taking the state lock.
#[derive(Default)]
struct Local {
    /// The conversation my typing was announced in, `(s, c)`.
    typing: Option<(uuid::Uuid, uuid::Uuid)>,
    typing_sent: Option<Instant>,
    presence: presence::Presence,
    focused: bool,
    in_front: bool,
    /// The app shows system notifications for messages (its setting).
    notifies: bool,
    /// The voice channel on the page whose chat is closed (GEL-510): it
    /// is no conversation in front.
    closed_chat: Option<uuid::Uuid>,
    /// The focus claim last handed to the gateway (GEL-125).
    claimed: Option<gateway::FocusClaim>,
    muted_before_deafen: bool,
    /// The microphone test holds my seat muted ([`Client::set_voice_test_muted`]).
    test_muted: bool,
    /// When the oldest event of a pending unread refresh arrived.
    unread_since: Option<Instant>,
}

#[derive(Default)]
struct Recovery {
    running: bool,
    rerun: bool,
    /// The waiting retry's token; a new round makes it stale.
    retry: u64,
}

/// The changes of one [`commands::AccountChoice`]: only the newest speaks for
/// the account.
#[derive(Default)]
struct ChoiceChanges {
    newest: AtomicU64,
    /// What the server confirmed for an older change while a newer one was
    /// still on its way, with the account's epoch.
    meanwhile: Mutex<Option<(u64, String)>>,
}

struct Inner {
    /// `Option` so `Drop` can shut it down from any thread, even a worker.
    runtime: Option<tokio::runtime::Runtime>,
    http: Http,
    busy: AtomicUsize,
    /// Timers set for later work (a retry, a debounce), see [`Client::scheduled`].
    scheduled: AtomicUsize,
    repaint: RwLock<Option<Repaint>>,
    voice_hook: RwLock<Option<VoiceHook>>,
    voice_jobs: Mutex<Option<tokio::sync::mpsc::UnboundedSender<VoiceJob>>>,
    /// The socket dropped and the next one's `Ready` has not sent the join
    /// yet: a `w` before the `J` would be refused as a failed join. The
    /// call resends its watches when the join is confirmed.
    voice_unseated: Mutex<bool>,
    state: RwLock<State>,
    gateway: Mutex<Option<Gateway>>,
    gateway_config: Mutex<GatewayConfig>,
    local: Mutex<Local>,
    recovery: Mutex<Recovery>,
    notices: Mutex<Vec<Notice>>,
    /// Views being opened, so a call every frame spawns one load.
    opening: Mutex<std::collections::HashSet<View>>,
    /// Debounce generation for unread refreshes.
    unread_generation: AtomicU64,
    /// Posts whose `po` came, until they are read again together (GEL-272).
    changed_posts: Mutex<std::collections::HashSet<uuid::Uuid>>,
    /// The newest "server detail changed" event per server whose refetch
    /// waits for the burst to end, numbered across servers.
    detail_refresh: Mutex<(u64, std::collections::HashMap<uuid::Uuid, u64>)>,
    /// Bumped on every gateway start and stop: events of a socket that was
    /// already replaced are dropped.
    gateway_generation: AtomicU64,
    event_tap: RwLock<Option<EventTap>>,
    locale_changes: ChoiceChanges,
    time_format_changes: ChoiceChanges,
    /// Counts stars set or taken (GEL-351): only the newest one's list is
    /// the whole truth.
    star_change: AtomicU64,
    /// Stars reach the server in the order they were set.
    star_turn: tokio::sync::Mutex<()>,
    /// Counts reads and changes of [`State::display_settings`]: only the
    /// newest one's answer counts.
    display_change: AtomicU64,
    /// Counts the changes alone: the newest one's answer settles their
    /// operation, also when a read has overtaken it.
    display_save: AtomicU64,
    frame_tap: RwLock<Option<FrameTap>>,
    /// Attachments fetched to disk to open or play (GEL-271).
    media: MediaCache,
    /// The flush of the sends that wait for the connection.
    outbox: Mutex<outbox::Outbox>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        if let Some(gateway) = self.gateway.get_mut().take() {
            gateway.stop();
        }
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }
}

/// A timer of [`Client::scheduled`], counted until it drops.
pub(crate) struct Timer(Weak<Inner>);

impl Drop for Timer {
    fn drop(&mut self) {
        if let Some(inner) = self.0.upgrade() {
            inner.scheduled.fetch_sub(1, Ordering::AcqRel);
        }
    }
}

/// Cheap to clone; all clones share one connection, cookie jar and state.
#[derive(Clone)]
pub struct Client {
    inner: Arc<Inner>,
}

impl Client {
    /// `server` is the web origin, e.g. `https://gelabber.example`.
    pub fn new(server: &str) -> Result<Self, ApiError> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("gelabber-client")
            .enable_all()
            .build()
            .map_err(|e| ApiError::network(NetworkFault::Unreachable, e))?;
        let http = Http::new(server)?;
        let client = Self {
            inner: Arc::new(Inner {
                runtime: Some(runtime),
                http,
                busy: AtomicUsize::new(0),
                scheduled: AtomicUsize::new(0),
                repaint: RwLock::new(None),
                voice_hook: RwLock::new(None),
                voice_jobs: Mutex::new(None),
                voice_unseated: Mutex::new(false),
                state: RwLock::new(State::default()),
                gateway: Mutex::new(None),
                gateway_config: Mutex::new(GatewayConfig::default()),
                local: Mutex::new(Local::default()),
                recovery: Mutex::new(Recovery::default()),
                notices: Mutex::new(Vec::new()),
                opening: Mutex::new(Default::default()),
                unread_generation: AtomicU64::new(0),
                changed_posts: Mutex::default(),
                detail_refresh: Mutex::new(Default::default()),
                gateway_generation: AtomicU64::new(0),
                event_tap: RwLock::new(None),
                locale_changes: ChoiceChanges::default(),
                time_format_changes: ChoiceChanges::default(),
                star_change: AtomicU64::new(0),
                display_change: AtomicU64::new(0),
                display_save: AtomicU64::new(0),
                star_turn: Default::default(),
                frame_tap: RwLock::new(None),
                media: MediaCache::default(),
                outbox: Mutex::new(outbox::Outbox::default()),
            }),
        };
        let weak = Arc::downgrade(&client.inner);
        client
            .inner
            .http
            .set_unauthenticated_hook(Arc::new(move || {
                if let Some(inner) = weak.upgrade() {
                    Client { inner }.signed_out_by_server();
                }
            }));
        let weak = Arc::downgrade(&client.inner);
        client
            .inner
            .http
            .set_update_required_hook(Arc::new(move || {
                if let Some(inner) = weak.upgrade() {
                    Client { inner }.write(|s| s.update_required = true);
                }
            }));
        client.start_ticker();
        Ok(client)
    }

    fn runtime(&self) -> &tokio::runtime::Runtime {
        self.inner
            .runtime
            .as_ref()
            .expect("runtime lives as long as the client")
    }

    fn weak(&self) -> Weak<Inner> {
        Arc::downgrade(&self.inner)
    }

    fn from_weak(weak: &Weak<Inner>) -> Option<Self> {
        weak.upgrade().map(|inner| Self { inner })
    }

    pub fn http(&self) -> &Http {
        &self.inner.http
    }

    /// The folder of attachments fetched to open or play; the app sets
    /// where it is ([`MediaCache::set_folder`]).
    pub fn media(&self) -> &MediaCache {
        &self.inner.media
    }

    /// Whether this app and the server are too far apart, and which has to
    /// update (GEL-283); `None` while the server named no version.
    pub fn version_gap(&self) -> Option<version::VersionGap> {
        let server = self.inner.http.server_version()?;
        version::gap(version::APP_VERSION, &server)
    }

    pub fn set_event_tap(&self, tap: Option<EventTap>) {
        *self.inner.event_tap.write() = tap;
    }

    pub fn set_frame_tap(&self, tap: Option<FrameTap>) {
        *self.inner.frame_tap.write() = tap;
    }

    pub fn set_repaint(&self, repaint: Repaint) {
        *self.inner.repaint.write() = Some(repaint);
    }

    pub fn set_voice_hook(&self, hook: Option<VoiceHook>) {
        *self.inner.voice_hook.write() = hook;
    }

    /// Runs voice commands one after the other in the order they were
    /// given (a leave right after a join must not overtake it), off the
    /// calling thread like every command.
    fn voice_queue(&self, job: impl FnOnce(&Client) + Send + 'static) {
        let mut slot = self.inner.voice_jobs.lock();
        let jobs = slot.get_or_insert_with(|| {
            let (jobs, mut queue) = tokio::sync::mpsc::unbounded_channel::<VoiceJob>();
            let weak = self.weak();
            self.runtime().spawn(async move {
                while let Some(job) = queue.recv().await {
                    let Some(client) = Client::from_weak(&weak) else {
                        return;
                    };
                    job(&client);
                }
            });
            jobs
        });
        let _ = jobs.send(Box::new(job));
    }

    fn voice_hook(&self, event: &GatewayEvent) {
        let hook = self.inner.voice_hook.read().clone();
        if let Some(hook) = hook {
            hook(event);
        }
    }

    pub fn repaint(&self) {
        let repaint = self.inner.repaint.read().clone();
        if let Some(repaint) = repaint {
            repaint();
        }
    }

    /// True while any request started through [`Self::spawn`] is running.
    pub fn busy(&self) -> bool {
        self.inner.busy.load(Ordering::Acquire) > 0
    }

    /// Timers set for later work that have not finished it yet: a session
    /// check's or a resync's retry, the unread counts' debounce. The app's
    /// tests wait for them as for a request; the UI does not show them.
    pub fn scheduled(&self) -> usize {
        self.inner.scheduled.load(Ordering::Acquire)
    }

    /// Counts a timer in [`Self::scheduled`] until the returned guard drops.
    pub(crate) fn timer(&self) -> Timer {
        self.inner.scheduled.fetch_add(1, Ordering::AcqRel);
        Timer(self.weak())
    }

    /// Runs `work` on the client runtime, counted by [`Self::busy`], and
    /// repaints when it is done.
    pub fn spawn<F>(&self, work: F)
    where
        F: Future<Output = ()> + Send + 'static,
    {
        let this = self.clone();
        self.inner.busy.fetch_add(1, Ordering::AcqRel);
        self.runtime().spawn(async move {
            work.await;
            this.inner.busy.fetch_sub(1, Ordering::AcqRel);
            this.repaint();
        });
    }

    /// Blocks the calling thread; for tools and tests, never the UI thread.
    pub fn block_on<F: Future>(&self, work: F) -> F::Output {
        self.runtime().block_on(work)
    }

    pub fn login_blocking(&self, email: &str, password: &str) -> Result<(), ApiError> {
        let http = self.inner.http.clone();
        let session = self.block_on(async move { http.sign_in(email, password).await })?;
        self.inner.http.forget_sign_out();
        if let Some(user) = session.user {
            self.write(|s| {
                if s.me().map(|m| m.id) != Some(user.id) {
                    s.reset_account();
                }
                s.session = Session::Authenticated(Box::new(user));
            });
        }
        Ok(())
    }

    /// `PUT /api/me/locale` before the first frame (the parity tool); on
    /// success the session user carries the language.
    pub fn set_locale_blocking(&self, locale: &str) -> Result<(), ApiError> {
        let http = self.inner.http.clone();
        let choice = commands::AccountChoice::Locale;
        let change = choice.body(locale.to_owned());
        let saved = self.block_on(async move { http.set_locale(&change).await })?;
        if let Some(saved) = choice.of(saved) {
            self.write(|s| choice.record(s, saved));
        }
        Ok(())
    }

    /// The state to draw. Hold the guard only while drawing: the runtime
    /// waits for it to write. `bootstrap` and the commands built on `run`
    /// write on the calling thread: never call them while holding it.
    pub fn state(&self) -> RwLockReadGuard<'_, State> {
        self.inner.state.read()
    }

    pub fn with_state<R>(&self, read: impl FnOnce(&State) -> R) -> R {
        read(&self.inner.state.read())
    }

    /// Writes the state and repaints. Never call while holding [`Self::state`].
    fn write<R>(&self, change: impl FnOnce(&mut State) -> R) -> R {
        let out = {
            let mut state = self.inner.state.write();
            let out = change(&mut state);
            state.relens();
            out
        };
        self.repaint();
        out
    }

    /// Shows `server` as a member holding only "Alle Mitglieder" and
    /// `roles` would see it (GEL-110), until [`Self::end_preview`]: what
    /// the screens read of it ([`State::detail`]) is lensed. Nothing is
    /// asked of the server.
    pub fn start_preview(&self, server: uuid::Uuid, roles: Vec<uuid::Uuid>) {
        self.write(|s| s.start_preview(server, roles));
    }

    /// Ends the running preview, whichever server it shows (GEL-110).
    pub fn end_preview(&self) {
        self.write(|s| s.preview = None);
    }

    /// The account the state belongs to now; see [`Self::write_in`].
    fn epoch(&self) -> u64 {
        self.inner.state.read().epoch
    }

    /// Writes only while the state still belongs to the account `epoch` was
    /// read under, so an answer that outlived a sign-out is dropped.
    fn write_in<R>(&self, epoch: u64, change: impl FnOnce(&mut State) -> R) -> Option<R> {
        let out = {
            let mut state = self.inner.state.write();
            let out = (state.epoch == epoch).then(|| change(&mut state));
            state.relens();
            out
        };
        if out.is_some() {
            self.repaint();
        }
        out
    }

    /// Toasts that arrived since the last call (kicked, banned, errors).
    pub fn take_notices(&self) -> Vec<Notice> {
        std::mem::take(&mut *self.inner.notices.lock())
    }

    fn notify(&self, notice: Notice) {
        let mut notices = self.inner.notices.lock();
        // Nobody may be reading (a headless client): keep the newest only.
        if notices.len() >= 256 {
            notices.remove(0);
        }
        notices.push(notice);
        drop(notices);
        self.repaint();
    }

    pub fn gateway(&self) -> Option<Gateway> {
        self.inner.gateway.lock().clone()
    }

    /// Timers for the next gateway start (tests shorten them).
    pub fn set_gateway_config(&self, config: GatewayConfig) {
        *self.inner.gateway_config.lock() = config;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropping_the_last_clone_inside_a_task_does_not_panic() {
        let client = Client::new("http://127.0.0.1:9").unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let moved = client.clone();
        client.spawn(async move {
            drop(moved);
            let _ = tx.send(());
        });
        rx.recv().unwrap();
        drop(client);
    }

    /// Answers every request with `body` after `delay`.
    fn slow_server(body: &'static str, delay: std::time::Duration) -> String {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                std::thread::spawn(move || {
                    let mut buf = [0u8; 4096];
                    let _ = stream.read(&mut buf);
                    std::thread::sleep(delay);
                    let _ = write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                });
            }
        });
        format!("http://{addr}")
    }

    #[test]
    fn an_answer_for_a_signed_out_account_is_dropped() {
        let servers = include_str!("../tests/fixtures/servers.json");
        let url = slow_server(servers, std::time::Duration::from_millis(300));
        let client = Client::new(&url).unwrap();
        client.refresh_servers();
        std::thread::sleep(std::time::Duration::from_millis(50));
        // Signed out while the list was on its way.
        client.write(State::reset_account);
        let start = Instant::now();
        while client.busy() && start.elapsed() < std::time::Duration::from_secs(5) {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(!client.busy());
        assert!(client.with_state(|s| s.servers.is_empty() && !s.servers_loaded));
        // The same request without a sign-out lands.
        client.refresh_servers();
        let start = Instant::now();
        while !client.with_state(|s| s.servers_loaded)
            && start.elapsed() < std::time::Duration::from_secs(5)
        {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(client.with_state(|s| !s.servers.is_empty()));
    }

    /// Answers every request with `body`, keeping each request line.
    fn recording_server(body: &'static str) -> (String, Arc<Mutex<Vec<String>>>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                let log = log.clone();
                std::thread::spawn(move || {
                    let mut buf = [0u8; 4096];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    let head = String::from_utf8_lossy(&buf[..n]);
                    log.lock()
                        .push(head.lines().next().unwrap_or("").to_owned());
                    let _ = write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                });
            }
        });
        (format!("http://{addr}"), seen)
    }

    /// A named operation is pending as soon as it was asked for, before
    /// its task runs, so a frame in between does not start it again.
    #[test]
    fn an_op_is_pending_when_run_returns() {
        let client = Client::new("http://127.0.0.1:9").unwrap();
        client.run(
            "waits",
            std::future::pending::<Result<(), ApiError>>(),
            |_, ()| {},
        );
        assert_eq!(
            client.with_state(|s| s.op("waits").cloned()),
            Some(OpState::Pending)
        );
    }

    /// A server whose detail failed to load is not fetched again because
    /// the view moved away and back; `refresh_server` retries it.
    #[test]
    fn a_failed_server_load_is_not_retried_by_the_view() {
        let (url, seen) = recording_server("kaputt");
        let client = Client::new(&url).unwrap();
        let id = uuid::Uuid::from_u128(3);
        let key = format!("server:{id}");
        let wait = |done: &dyn Fn() -> bool| {
            let start = Instant::now();
            while !done() {
                assert!(
                    start.elapsed() < std::time::Duration::from_secs(5),
                    "waited 5 s"
                );
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        };
        client.open_server(id);
        wait(&|| client.with_state(|s| matches!(s.op(&key), Some(OpState::Failed(_)))));
        for _ in 0..3 {
            client.close_view();
            wait(&|| client.with_state(|s| s.view.server.is_none()));
            client.open_server(id);
            wait(&|| client.with_state(|s| s.view.server == Some(id)) && !client.busy());
        }
        let loads = seen
            .lock()
            .iter()
            .filter(|l| l.starts_with(&format!("GET /api/servers/{id} ")))
            .count();
        assert_eq!(loads, 1);
    }

    /// GEL-173: the rail asks for the detail of a server with a call for
    /// its names, on every frame. It is read once.
    #[test]
    fn a_servers_names_are_read_once_for_the_rail() {
        let body = include_str!("../tests/fixtures/server_detail.json");
        let (url, seen) = recording_server(body);
        let client = Client::new(&url).unwrap();
        let detail: ServerDetail = serde_json::from_str(body).unwrap();
        let id = detail.server.id;
        // Not listed: there is no tile to name anything on.
        client.load_server_names(id, false);
        assert!(client.with_state(|s| s.server_names_asked.is_empty()));
        client.write(|s| s.servers = vec![detail.server.clone()]);
        client.load_server_names(id, false);
        let asked = client.with_state(|s| s.server_names_asked[&id]);
        for _ in 0..5 {
            client.load_server_names(id, false);
        }
        // The later frames asked for nothing.
        assert_eq!(client.with_state(|s| s.server_names_asked[&id]), asked);
        let start = Instant::now();
        while !client.with_state(|s| s.server_details.contains_key(&id)) {
            assert!(
                start.elapsed() < std::time::Duration::from_secs(10),
                "the server's detail did not come"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let loads = seen
            .lock()
            .iter()
            .filter(|l| l.starts_with(&format!("GET /api/servers/{id}")))
            .count();
        assert_eq!(loads, 1);
        // Loaded: nothing more to ask.
        client.load_server_names(id, false);
        assert_eq!(client.with_state(|s| s.server_names_asked[&id]), asked);
    }

    /// A read for the names that failed is not repeated on every frame,
    /// but once it is a minute old.
    #[test]
    fn a_failed_read_of_a_servers_names_is_tried_again_later() {
        let (url, seen) = recording_server("kaputt");
        let client = Client::new(&url).unwrap();
        let detail: ServerDetail =
            serde_json::from_str(include_str!("../tests/fixtures/server_detail.json")).unwrap();
        let id = detail.server.id;
        let loads = || {
            seen.lock()
                .iter()
                .filter(|l| l.starts_with(&format!("GET /api/servers/{id}")))
                .count()
        };
        let wait_for_loads = |n: usize| {
            let start = Instant::now();
            while loads() < n || client.busy() {
                assert!(
                    start.elapsed() < std::time::Duration::from_secs(10),
                    "{} of {n} reads",
                    loads()
                );
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        };
        client.write(|s| s.servers = vec![detail.server.clone()]);
        client.load_server_names(id, false);
        wait_for_loads(1);
        assert!(client.with_state(|s| !s.server_details.contains_key(&id)));
        let asked = client.with_state(|s| s.server_names_asked[&id]);
        client.load_server_names(id, false);
        assert_eq!(client.with_state(|s| s.server_names_asked[&id]), asked);
        let old = Instant::now()
            .checked_sub(std::time::Duration::from_secs(61))
            .expect("a monotonic clock older than 61 s: run it again in a minute");
        client.write(|s| s.server_names_asked.insert(id, old));
        client.load_server_names(id, false);
        wait_for_loads(2);
        assert_eq!(loads(), 2);
    }

    /// The names of a server that is not open grow old: no event tells of
    /// a new voice channel there. Its tile pointed at reads them again once
    /// they are a minute old; a call's marker alone, which asks on every
    /// frame of a call, does not.
    #[test]
    fn a_servers_old_names_are_read_again_while_its_tile_is_pointed_at() {
        let body = include_str!("../tests/fixtures/server_detail.json");
        let (url, seen) = recording_server(body);
        let client = Client::new(&url).unwrap();
        let detail: ServerDetail = serde_json::from_str(body).unwrap();
        let id = detail.server.id;
        let loads = || {
            seen.lock()
                .iter()
                .filter(|l| l.starts_with(&format!("GET /api/servers/{id}")))
                .count()
        };
        let old = Instant::now()
            .checked_sub(std::time::Duration::from_secs(61))
            .expect("a monotonic clock older than 61 s: run it again in a minute");
        client.write(|s| {
            s.servers = vec![detail.server.clone()];
            s.server_details.insert(id, detail);
            s.server_fetched.insert(id, old);
        });
        for _ in 0..5 {
            client.load_server_names(id, false);
        }
        assert!(client.with_state(|s| s.server_names_asked.is_empty()));

        for _ in 0..5 {
            client.load_server_names(id, true);
        }
        let start = Instant::now();
        while client.with_state(|s| s.server_fetched[&id]) == old || client.busy() {
            assert!(
                start.elapsed() < std::time::Duration::from_secs(10),
                "the old names were not read again"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(loads(), 1);
        // New again: pointing at it asks for nothing more, also once the
        // last ask is forgotten.
        client.write(|s| s.server_names_asked.clear());
        client.load_server_names(id, true);
        assert!(client.with_state(|s| s.server_names_asked.is_empty()));
    }

    /// GEL-241: a call in a channel made after the detail was read reads it
    /// again, once; a call in a listed channel does not.
    #[test]
    fn a_call_in_a_new_channel_reads_its_servers_names_again() {
        let body = include_str!("../tests/fixtures/server_detail.json");
        let (url, seen) = recording_server(body);
        let client = Client::new(&url).unwrap();
        let detail: ServerDetail = serde_json::from_str(body).unwrap();
        let id = detail.server.id;
        let listed = detail.channels[0].id;
        client.write(|s| {
            s.servers = vec![detail.server.clone()];
            s.server_details.insert(id, detail);
        });
        let sit = |channel: uuid::Uuid| {
            let frame = serde_json::json!({"op": "sig", "t": "r", "s": id,
                "snap": [{"u": uuid::Uuid::from_u128(7), "c": channel}]});
            let frame = serde_json::from_value(frame).unwrap();
            client.write(|s| s.apply_sig(&frame));
        };
        let loads = || {
            seen.lock()
                .iter()
                .filter(|l| l.starts_with(&format!("GET /api/servers/{id}")))
                .count()
        };
        let settle = || {
            let start = Instant::now();
            while client.busy() {
                assert!(start.elapsed() < std::time::Duration::from_secs(10));
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        };
        sit(listed);
        client.load_calls(None);
        settle();
        assert_eq!(loads(), 0);
        sit(uuid::Uuid::from_u128(99));
        for _ in 0..3 {
            client.load_calls(None);
            settle();
        }
        assert_eq!(loads(), 1);
    }

    /// A server shown longer than a minute after its detail came is
    /// fetched again: channels and members change without an event.
    #[test]
    fn a_stale_server_detail_is_fetched_again_when_shown() {
        let (url, seen) = recording_server("kaputt");
        let client = Client::new(&url).unwrap();
        let detail: ServerDetail =
            serde_json::from_str(include_str!("../tests/fixtures/server_detail.json")).unwrap();
        let id = detail.server.id;
        let loads = || {
            seen.lock()
                .iter()
                .filter(|l| l.starts_with(&format!("GET /api/servers/{id}")))
                .count()
        };
        client.write(|s| {
            s.server_details.insert(id, detail);
            s.server_fetched.insert(id, Instant::now());
            s.view = View {
                server: Some(id),
                channel: None,
            };
        });
        client.open_server(id);
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert_eq!(loads(), 0);
        let old = Instant::now()
            .checked_sub(std::time::Duration::from_secs(61))
            .expect("a monotonic clock older than 61 s: run it again in a minute");
        client.write(|s| s.server_fetched.insert(id, old));
        for _ in 0..5 {
            client.open_server(id);
        }
        let start = Instant::now();
        while loads() == 0 && start.elapsed() < std::time::Duration::from_secs(5) {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert_eq!(loads(), 1);
        // A failed refetch keeps what was there.
        assert!(client.with_state(|s| s.server_details.contains_key(&id)));
    }

    /// Opening a conversation and a message arriving in it while the app
    /// is in front mark nothing read: the pane does, at the newest row.
    #[test]
    fn the_core_marks_nothing_read_by_itself() {
        let (url, seen) = recording_server(r#"{"messages":[],"has_more":false}"#);
        let client = Client::new(&url).unwrap();
        let dm = uuid::Uuid::from_u128(5);
        let me = uuid::Uuid::from_u128(1);
        client.write(|s| {
            s.session = Session::Authenticated(Box::new(
                serde_json::from_value(serde_json::json!({
                    "id": me, "email": "ich@example.test", "name": "Ich", "username": "ich", "username_chosen": true,
                    "created_at": "2026-10-01T00:00:00Z", "locale": "de", "time_format": "auto",
                }))
                .unwrap(),
            ));
            s.dms = vec![
                serde_json::from_value(serde_json::json!({
                    "id": dm, "kind": "dm", "callable": false, "created_at": "2026-10-01T00:00:00Z",
                    "peer": {"id": uuid::Uuid::from_u128(2), "name": "Lena"},
                }))
                .unwrap(),
            ];
        });
        client.set_focused(true);
        client.open_dm(dm);
        let start = Instant::now();
        while !client.with_state(|s| s.messages(dm).is_some_and(|h| h.loaded))
            && start.elapsed() < std::time::Duration::from_secs(5)
        {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let message = serde_json::json!({
            "id": uuid::Uuid::from_u128(9), "channel_id": dm,
            "author": {"id": uuid::Uuid::from_u128(2), "name": "Lena"},
            "content": "Hallo", "created_at": "2026-11-01T00:00:00Z",
            "revision": 1, "created_order": 1,
        });
        client.on_gateway(GatewayEvent::Event(EventFrame {
            t: EventKind::C,
            s: dm,
            c: Some(dm),
            n: 1,
            ep: None,
            i: Some(uuid::Uuid::from_u128(9)),
            d: Some(message),
            r: None,
            personal: crate::Personal::No,
        }));
        // Longer than the old 750 ms debounce.
        std::thread::sleep(std::time::Duration::from_millis(1_200));
        let seen = seen.lock().clone();
        assert!(
            seen.iter().any(|l| l.starts_with("GET /api/channels/")),
            "{seen:?}"
        );
        assert!(!seen.iter().any(|l| l.contains("/read")), "{seen:?}");
    }

    /// A conversation marked read from its menu says so when it fails, as
    /// a server or every DM does (the web's `notifyError`).
    #[test]
    fn a_failed_mark_read_of_a_conversation_is_a_toast() {
        let client = Client::new("http://127.0.0.1:9").unwrap();
        client.mark_conversation_read(uuid::Uuid::from_u128(2));
        let start = Instant::now();
        let mut notices = Vec::new();
        while notices.is_empty() && start.elapsed() < std::time::Duration::from_secs(5) {
            std::thread::sleep(std::time::Duration::from_millis(10));
            notices = client.take_notices();
        }
        assert!(
            notices.iter().any(|n| matches!(
                n,
                Notice::Failed {
                    failed: "Nicht als gelesen markiert.",
                    ..
                }
            )),
            "{notices:?}"
        );
    }

    /// The access-changed event (`{"k":"a"}`, no channel) reads the
    /// server's detail and the list again; another server event does not.
    #[test]
    fn an_access_change_fetches_the_server_and_the_list_again() {
        let (url, seen) = recording_server("kaputt");
        let client = Client::new(&url).unwrap();
        let server = uuid::Uuid::from_u128(3);
        let event = |k: &str| EventFrame {
            t: EventKind::E,
            s: server,
            c: None,
            n: 1,
            ep: None,
            i: None,
            d: Some(serde_json::json!({"k": k})),
            r: None,
            personal: crate::Personal::No,
        };
        let fetches = || {
            let seen = seen.lock();
            (
                seen.iter()
                    .filter(|l| l.starts_with("GET /api/servers "))
                    .count(),
                seen.iter()
                    .filter(|l| l.starts_with(&format!("GET /api/servers/{server} ")))
                    .count(),
            )
        };
        client.on_gateway(GatewayEvent::Event(event("x")));
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert_eq!(fetches(), (0, 0));
        client.on_gateway(GatewayEvent::Event(event("a")));
        let start = Instant::now();
        while fetches() != (1, 1) && start.elapsed() < std::time::Duration::from_secs(5) {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(fetches(), (1, 1), "{:?}", seen.lock());
    }

    /// Spins until no request and no timer of `client` is left: waits for
    /// the debounces to fire and their requests to end, not for a time.
    fn settle(client: &Client) {
        let start = Instant::now();
        while client.busy() || client.scheduled() > 0 {
            assert!(
                start.elapsed() < std::time::Duration::from_secs(10),
                "the client did not settle"
            );
            std::thread::yield_now();
        }
    }

    /// A burst of "server detail changed" events (GEL-278: a channel
    /// renamed, moved, a category added …) reads the server's detail and
    /// the list once, after the burst.
    #[test]
    fn a_burst_of_detail_changes_is_one_refetch() {
        let (url, seen) = recording_server("kaputt");
        let client = Client::new(&url).unwrap();
        let server = uuid::Uuid::from_u128(3);
        for n in 1..=5 {
            client.on_gateway(GatewayEvent::Event(EventFrame {
                t: EventKind::E,
                s: server,
                c: None,
                n,
                ep: None,
                i: None,
                d: Some(serde_json::json!({"k": "a"})),
                r: None,
                personal: crate::Personal::No,
            }));
        }
        settle(&client);
        let seen = seen.lock().clone();
        let count = |prefix: &str| seen.iter().filter(|l| l.starts_with(prefix)).count();
        assert_eq!(count("GET /api/servers "), 1, "{seen:?}");
        assert_eq!(count(&format!("GET /api/servers/{server} ")), 1, "{seen:?}");
    }

    /// `channel_deleted` of the channel on screen says so once
    /// ("Dieser Kanal wurde gelöscht.", GEL-278) and the channel leaves
    /// the detail, so the page moves on. Another channel deleted, or the
    /// open one taken away by a role change, says nothing.
    #[test]
    fn the_open_channel_deleted_is_a_notice() {
        let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let client = Client::new("http://127.0.0.1:9").unwrap();
        let detail: ServerDetail =
            serde_json::from_str(include_str!("../tests/fixtures/server_detail.json")).unwrap();
        let server = detail.server.id;
        let allgemein = detail.channels[0].id;
        let wohnzimmer = detail.channels[1].id;
        client.write(|s| {
            s.server_details.insert(server, detail);
            s.view = View {
                server: Some(server),
                channel: Some(allgemein),
            };
        });
        let changed = |n: u64, d: serde_json::Value| {
            GatewayEvent::Event(EventFrame {
                t: EventKind::E,
                s: server,
                c: None,
                n,
                ep: None,
                i: None,
                d: Some(d),
                r: None,
                personal: crate::Personal::No,
            })
        };
        let listed = |channel: uuid::Uuid| {
            client.with_state(|s| {
                s.detail(server)
                    .unwrap()
                    .channels
                    .iter()
                    .any(|c| c.id == channel)
            })
        };
        // Lost access: the refetch drops it, nothing says "deleted".
        client.on_gateway(changed(1, serde_json::json!({"k": "a"})));
        client.on_gateway(changed(
            2,
            serde_json::json!({"k": "a", "channel_deleted": wohnzimmer}),
        ));
        assert!(!listed(wohnzimmer));
        assert_eq!(client.take_notices(), []);

        client.on_gateway(changed(
            3,
            serde_json::json!({"k": "a", "channel_deleted": allgemein}),
        ));
        assert!(!listed(allgemein));
        assert_eq!(
            client.take_notices(),
            [Notice::Info("Dieser Kanal wurde gelöscht.".into())]
        );
    }

    /// `pf` (GEL-278): a DM peer's new profile names the DM and their
    /// messages in it at once.
    #[test]
    fn a_profile_frame_renames_the_dm_peer() {
        let client = Client::new("http://127.0.0.1:9").unwrap();
        let dm = uuid::Uuid::from_u128(5);
        let peer = uuid::Uuid::from_u128(2);
        client.write(|s| {
            s.dms = vec![
                serde_json::from_value(serde_json::json!({
                    "id": dm, "kind": "dm", "callable": false, "created_at": "2026-10-01T00:00:00Z",
                    "peer": {"id": peer, "name": "Lena", "avatar_url": null},
                }))
                .unwrap(),
            ];
            let history = s.channel_mut(dm);
            history.loaded = true;
            history.upsert(
                serde_json::from_value(serde_json::json!({
                    "id": uuid::Uuid::from_u128(9), "channel_id": dm,
                    "author": {"id": peer, "name": "Lena", "avatar_url": null},
                    "content": "Hallo", "created_at": "2026-11-01T00:00:00Z",
                    "revision": 1, "created_order": 1,
                }))
                .unwrap(),
            );
        });
        let frame: ServerFrame = serde_json::from_value(serde_json::json!({
            "op": "pf",
            "p": {"user_id": peer, "name": "Lena K.", "username": "lena", "avatar_url": "/a/lena.png",
                  "status_text": null, "accent_color": null, "avatar_decoration": null},
        }))
        .unwrap();
        client.on_gateway(GatewayEvent::Frame(frame));
        client.with_state(|s| {
            let listed = &s.dm(dm).unwrap().peer;
            assert_eq!(listed.name, "Lena K.");
            assert_eq!(listed.avatar_url.as_deref(), Some("/a/lena.png"));
            let author = &s.messages(dm).unwrap().messages[0].author;
            assert_eq!(author.name, "Lena K.");
            assert_eq!(author.avatar_url.as_deref(), Some("/a/lena.png"));
        });
    }

    /// `nt` (GEL-308): the notice changed, so `/notice` is read again and
    /// its answer is the notice shown.
    #[test]
    fn a_notice_frame_reads_the_notice_again() {
        let (url, seen) = recording_server(
            r#"{"notice":{"id":"00000000-0000-0000-0000-000000000007","kind":"maintenance","text_de":"Wartung heute Abend","text_en":"Maintenance tonight","starts_at":"2026-12-12T21:00:00Z","ends_at":null,"published_at":"2026-12-12T10:00:00Z"}}"#,
        );
        let client = Client::new(&url).unwrap();
        assert_eq!(client.with_state(|s| s.notice.clone()), None);
        let frame: ServerFrame = serde_json::from_str(r#"{"op":"nt"}"#).unwrap();
        client.on_gateway(GatewayEvent::Frame(frame));
        settle(&client);
        assert_eq!(*seen.lock(), ["GET /api/notice HTTP/1.1"]);
        let notice = client.with_state(|s| s.notice.clone()).unwrap();
        assert_eq!(notice.id, uuid::Uuid::from_u128(7));
        assert_eq!(notice.kind, NoticeKind::Maintenance);
        assert_eq!(
            notice.text(gelabber_i18n::Locale::En),
            "Maintenance tonight"
        );
    }

    /// `fr`/`mr` with `n` (GEL-242): someone asking or accepting is
    /// announced once and the list read again. Without `n`, from someone
    /// the account blocks, or a message request without its DM, nothing is
    /// announced; the list is read again all the same.
    #[test]
    fn a_request_frame_announces_who_asked_or_accepted() {
        let (url, seen) = recording_server("[]");
        let client = Client::new(&url).unwrap();
        let frame = |json: &str| {
            let frame: ServerFrame = serde_json::from_str(json).unwrap();
            client.on_gateway(GatewayEvent::Frame(frame));
            settle(&client);
        };
        let arrived = || {
            client.with_state(|s| {
                s.request_arrived
                    .iter()
                    .map(|a| (a.seq, a.event, a.kind, a.user.name.clone()))
                    .collect::<Vec<_>>()
            })
        };
        let dm = uuid::Uuid::from_u128(0xd1);
        frame(
            r#"{"op":"fr","n":{"k":"incoming","u":{"id":"00000000-0000-0000-0000-00000000007c","name":"Jonas","username":"jonas","avatar_url":null}}}"#,
        );
        frame(
            r#"{"op":"mr","n":{"k":"accepted","u":{"id":"00000000-0000-0000-0000-00000000007d","name":"Mira","username":"mira","avatar_url":null},"c":"00000000-0000-0000-0000-0000000000d1"}}"#,
        );
        assert_eq!(
            arrived(),
            [
                (
                    1,
                    RequestEvent::Incoming,
                    store::RequestKind::Friend,
                    "Jonas".to_owned()
                ),
                (
                    2,
                    RequestEvent::Accepted,
                    store::RequestKind::Message { channel: dm },
                    "Mira".to_owned()
                ),
            ]
        );
        let mut reads = seen.lock().clone();
        reads.sort();
        // Accepted, the DM is an ordinary one: the DM list follows.
        assert_eq!(
            reads,
            [
                "GET /api/dms HTTP/1.1",
                "GET /api/dms/requests HTTP/1.1",
                "GET /api/friends HTTP/1.1",
            ]
        );

        client.write(|s| {
            s.blocks = Some(vec![BlockedUser {
                id: uuid::Uuid::from_u128(0x7e),
                name: "Kai".into(),
                avatar_url: None,
                created_at: chrono::Utc::now(),
            }])
        });
        frame(
            r#"{"op":"fr","n":{"k":"incoming","u":{"id":"00000000-0000-0000-0000-00000000007e","name":"Kai","username":"kai","avatar_url":null}}}"#,
        );
        frame(
            r#"{"op":"mr","n":{"k":"incoming","u":{"id":"00000000-0000-0000-0000-00000000007c","name":"Jonas","username":"jonas","avatar_url":null}}}"#,
        );
        frame(r#"{"op":"fr"}"#);
        frame(r#"{"op":"mr"}"#);
        assert_eq!(arrived().len(), 2, "{:?}", arrived());
        assert_eq!(seen.lock().len(), 3 + 4, "{:?}", seen.lock());
    }

    /// `om` (GEL-191): a new official message is announced once and the
    /// conversation read again; without `m` (read on another device) it
    /// is only read again.
    #[test]
    fn an_official_message_frame_reads_the_conversation_again() {
        let (url, seen) = recording_server(
            r#"{"instance":"gelabber.example.org","contact":null,"unread":1,"messages":[{"id":"00000000-0000-0000-0000-000000000007","content":"Wartung heute Abend.","created_at":"2026-12-16T10:00:00Z","read":false}]}"#,
        );
        let client = Client::new(&url).unwrap();
        let frame = |json: &str| {
            let frame: ServerFrame = serde_json::from_str(json).unwrap();
            client.on_gateway(GatewayEvent::Frame(frame));
            settle(&client);
        };
        frame(
            r#"{"op":"om","m":{"id":"00000000-0000-0000-0000-000000000007","content":"Wartung heute Abend.","created_at":"2026-12-16T10:00:00Z"}}"#,
        );
        assert_eq!(*seen.lock(), ["GET /api/me/operator-messages HTTP/1.1"]);
        client.with_state(|s| {
            let arrived: Vec<_> = s
                .operator_arrived
                .iter()
                .map(|a| (a.seq, a.message.id))
                .collect();
            assert_eq!(arrived, [(1, uuid::Uuid::from_u128(7))]);
            assert_eq!(s.operator_messages.as_ref().unwrap().unread, 1);
            assert_eq!(s.dms_badge(chrono::Utc::now(), &[]).count, 1);
        });

        frame(r#"{"op":"om"}"#);
        assert_eq!(seen.lock().len(), 2, "{:?}", seen.lock());
        assert_eq!(client.with_state(|s| s.operator_arrived.len()), 1);
    }

    /// `th` (GEL-220): themes another device changed are read again; a
    /// revision that is here already, as after the own save, is not.
    #[test]
    fn a_themes_frame_reads_themes_that_are_not_here_yet() {
        let (url, seen) = recording_server(
            r#"{"version":2,"revision":3,"active":"nord","system":{"light":"light","dark":"dark"},"useServerAccents":true,"customThemes":[]}"#,
        );
        let client = Client::new(&url).unwrap();
        let frame = |json: &str| {
            let frame: ServerFrame = serde_json::from_str(json).unwrap();
            client.on_gateway(GatewayEvent::Frame(frame));
            settle(&client);
        };
        frame(r#"{"op":"th","n":3}"#);
        assert_eq!(*seen.lock(), ["GET /api/me/themes/v2 HTTP/1.1"]);
        let active = client.with_state(|s| s.themes.as_ref().map(|t| t.active.clone()));
        assert_eq!(active.as_deref(), Some("nord"));
        frame(r#"{"op":"th","n":3}"#);
        assert_eq!(seen.lock().len(), 1, "{:?}", seen.lock());

        // While a save is on its way, its own end looks again.
        client.write(|s| s.ops.insert("themes".into(), OpState::Pending));
        frame(r#"{"op":"th","n":4}"#);
        assert_eq!(seen.lock().len(), 1, "{:?}", seen.lock());
        client.save_themes(ThemeDocument::default());
        settle(&client);
        assert_eq!(
            seen.lock()[1..],
            [
                "GET /api/auth/session HTTP/1.1",
                "PUT /api/me/themes/v2 HTTP/1.1",
                "GET /api/me/themes/v2 HTTP/1.1",
            ]
        );
    }
}
