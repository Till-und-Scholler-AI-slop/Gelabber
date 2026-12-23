use crate::Client;
use crate::http::ApiError;
use crate::models::User;
use crate::store::{AccountClosed, OpState, Session, SessionEnd, State};
use std::time::Duration;

/// Session check retries while the server is unreachable (`session.ts`).
const SESSION_RETRY: [Duration; 4] = [
    Duration::from_millis(2_000),
    Duration::from_millis(5_000),
    Duration::from_millis(15_000),
    Duration::from_millis(30_000),
];

impl Client {
    /// App start: `GET /api/auth/session`, then the workspace when signed
    /// in. While the server is unreachable it retries like the web
    /// (2, 5, 15, 30 s). Op key `session`.
    pub fn restore_session(&self) {
        self.restore_session_attempt(0);
    }

    fn restore_session_attempt(&self, failures: usize) {
        let this = self.clone();
        self.spawn(async move {
            this.write(|s| s.ops.insert("session".into(), OpState::Pending));
            match this.http().auth_session().await {
                Ok(session) => {
                    this.write(|s| {
                        s.ops.insert("session".into(), OpState::Done);
                        s.session_error = None;
                    });
                    this.adopt_session(session.user).await;
                }
                Err(error) => {
                    let failures = failures + 1;
                    this.write(|s| {
                        s.ops
                            .insert("session".into(), OpState::Failed(error.clone()));
                        s.session_error = Some(error);
                    });
                    let delay = SESSION_RETRY[failures.min(4) - 1];
                    let weak = this.weak();
                    let timer = this.timer();
                    this.runtime().spawn(async move {
                        let _timer = timer;
                        tokio::time::sleep(delay).await;
                        if let Some(client) = Client::from_weak(&weak)
                            && client.with_state(|s| s.session == Session::Unknown)
                        {
                            client.restore_session_attempt(failures);
                        }
                    });
                }
            }
        });
    }

    /// Signed in (or not): reset what belonged to someone else, load the
    /// workspace. Loaded before the first check, it is this account's (the
    /// same cookie) and stays.
    async fn adopt_session(&self, user: Option<User>) {
        match user {
            Some(user) => {
                self.http().forget_sign_out();
                let other = self.with_state(|s| s.me().is_some_and(|m| m.id != user.id));
                if other {
                    self.stop_gateway();
                    self.write(State::reset_account);
                }
                self.write(|s| s.session = Session::Authenticated(Box::new(user)));
                self.load_workspace().await;
            }
            None => {
                self.stop_gateway();
                self.write(|s| {
                    s.reset_account();
                    s.session = Session::Anonymous;
                });
            }
        }
    }

    /// Op key `login`; on success the workspace loads.
    pub fn login(&self, email: &str, password: &str) {
        let (this, email, password) = (self.clone(), email.to_owned(), password.to_owned());
        let op = self.begin("login");
        self.spawn(async move {
            let http = this.http().clone();
            if let Some(session) = this.op(&op, http.sign_in(&email, &password)).await {
                this.adopt_session(session.user).await;
            }
        });
    }

    /// Op key `register`. Signed in at once, or `State::verification_sent`
    /// when the instance sends a confirmation mail first.
    pub fn register(&self, email: &str, password: &str, name: &str, username: &str) {
        let (this, email, password, name, username) = (
            self.clone(),
            email.to_owned(),
            password.to_owned(),
            name.to_owned(),
            username.to_owned(),
        );
        let op = self.begin("register");
        self.spawn(async move {
            let http = this.http().clone();
            if let Some(answer) = this
                .op(&op, http.register(&email, &password, &name, &username))
                .await
            {
                if answer.user.is_some() {
                    this.adopt_session(answer.user).await;
                } else {
                    this.write(|s| s.verification_sent = answer.verification_sent);
                }
            }
        });
    }

    /// Optimistic like the web: signed out at once, then the server is
    /// told. Op key `logout` reports the server's answer.
    pub fn logout(&self) {
        let this = self.clone();
        self.spawn(async move {
            this.stop_typing();
            this.stop_gateway();
            this.write(|s| {
                s.reset_account();
                s.session = Session::Anonymous;
            });
            let http = this.http().clone();
            // Only now: the reset forgets the operations.
            let op = this.begin("logout");
            this.op(&op, async move { http.sign_out().await }).await;
        });
    }

    /// Another signed-in account of this instance takes over (GEL-281), or
    /// with `None` none yet, for the sign-in of one more. The account in
    /// use is let go here only: its session stays on the server for a
    /// switch back. Its typing and gateway end, its data goes, and the jar
    /// holds `cookie` from now on; the session is unknown until checked.
    pub fn use_session(&self, cookie: Option<&str>) {
        self.stop_typing();
        self.stop_gateway();
        self.http().clear_session_cookie();
        if let Some(cookie) = cookie {
            self.http().restore_session_cookie(cookie);
        }
        self.write(|s| {
            s.reset_account();
            s.session = match cookie {
                Some(_) => Session::Unknown,
                None => Session::Anonymous,
            };
        });
    }

    /// Ends the sessions of other accounts of this instance on the server
    /// ("Sign out of all accounts", GEL-281), each from a jar of its own:
    /// the answers clear their cookie, never the one in use here.
    pub fn sign_out_sessions(&self, cookies: Vec<String>) {
        let origin = self.http().base().origin().ascii_serialization();
        for cookie in cookies {
            let origin = origin.clone();
            self.spawn(async move {
                let http = match crate::http::Http::new(&origin) {
                    Ok(http) => http,
                    Err(e) => return tracing::info!("sign-out of another account: {e}"),
                };
                http.restore_session_cookie(&cookie);
                if let Err(e) = http.sign_out().await {
                    // Not `e`: what the system said may name the server.
                    tracing::info!("sign-out of another account: {}", e.code());
                }
            });
        }
    }

    /// A `401 unauthenticated` anywhere: the session ended on the server.
    /// The HTTP layer reports only a 401 to the session in its jar; the
    /// epoch, read now, also keeps out an account signed in before the
    /// task runs.
    pub(crate) fn signed_out_by_server(&self) {
        let this = self.clone();
        let epoch = self.epoch();
        // Counted in `busy` like other work, and repainted when done.
        self.spawn(async move {
            // A deletion or deactivation on its way ends the session
            // itself, and says so.
            let deleting = this.with_state(|s| {
                AccountClosed::ALL
                    .iter()
                    .any(|closed| matches!(s.op(closed.op_key()), Some(OpState::Pending)))
            });
            if !deleting && this.with_state(|s| matches!(s.session, Session::Authenticated(_))) {
                if this.epoch() != epoch {
                    return;
                }
                this.stop_gateway();
                this.write_in(epoch, |s| {
                    // What the gateway said, else it expired (GEL-83).
                    let why = s.session_end_said.take().unwrap_or(SessionEnd::Expired);
                    s.reset_account();
                    s.session = Session::Anonymous;
                    s.session_ended = Some(why);
                });
            }
        });
    }

    /// Op key `password`. `code`: with two-factor sign-in.
    pub fn change_password(&self, current: &str, password: &str, code: Option<&str>) {
        let (this, current, password) = (self.clone(), current.to_owned(), password.to_owned());
        let code = code.map(str::to_owned);
        let op = self.begin("password");
        self.spawn(async move {
            let http = this.http().clone();
            if let Some(session) = this
                .op(
                    &op,
                    http.change_password(&current, &password, code.as_deref()),
                )
                .await
                && let Some(user) = session.user
            {
                this.write(|s| s.session = Session::Authenticated(Box::new(user)));
            }
        });
    }

    /// The signed-in account as an answer that changed it returned (a new
    /// email address, GEL-273). Dropped when another account signed in
    /// meanwhile.
    pub fn adopt_me(&self, user: User) {
        self.write(|s| {
            if s.me().is_some_and(|me| me.id == user.id) {
                s.session = Session::Authenticated(Box::new(user));
            }
        });
    }

    /// `GET /api/auth/mail` for the login page into `State::mail`.
    pub fn load_mail_status(&self) {
        let http = self.http().clone();
        self.run("mail", async move { http.mail_status().await }, |s, m| {
            s.mail = Some(m)
        });
    }

    // ---------------------------------------------------------- workspace

    /// The web's startup request set (servers, DMs, unread, notification
    /// settings and privacy, themes) and the gateway. Op key `bootstrap`.
    pub fn bootstrap(&self) {
        // Several screens ask for the workspace in the same frame; marking it
        // pending here, not in the task, keeps that to one load.
        let started = self.write(|s| {
            if matches!(s.ops.get("bootstrap"), Some(OpState::Pending)) {
                return false;
            }
            s.ops.insert("bootstrap".into(), OpState::Pending);
            true
        });
        if started {
            let this = self.clone();
            self.spawn(async move { this.load_workspace().await });
        }
    }

    async fn load_workspace(&self) {
        let http = self.http().clone();
        let epoch = self.epoch();
        self.write(|s| s.ops.insert("bootstrap".into(), OpState::Pending));
        let display = self.next_display_change();
        let (servers, dms, unread, settings, categories, privacy, themes, mode, shown) = tokio::join!(
            self.read_servers(),
            self.read_dms(),
            http.unread(),
            http.notification_settings(),
            http.category_notification_settings(),
            http.notification_privacy(),
            http.themes(),
            http.presence_mode(),
            http.display_settings(),
        );
        let mut failure: Option<ApiError> = None;
        let current = self.write_in(epoch, |s| {
            match servers {
                Ok((read, list)) => s.show_servers(read, list),
                Err(e) => failure = Some(e),
            }
            match dms {
                Ok((read, list)) => s.show_dms(read, list),
                Err(e) => failure = failure.take().or(Some(e)),
            }
            match unread {
                Ok(rows) => {
                    s.replace_read_states(rows);
                }
                Err(e) => failure = failure.take().or(Some(e)),
            }
            s.take_notification_settings(settings, categories);
            // Unknown after a failure: notifications hide the content.
            if let Ok(privacy) = privacy {
                s.notification_privacy = Some(privacy);
            }
            if let Ok(doc) = themes {
                s.themes = Some(doc);
            }
            // Automatic after a failure, until a frame says otherwise.
            if let Ok(mode) = mode {
                s.presence_mode = mode;
            }
            // Everything on after a failure, until a frame or a reconnect.
            if let Ok(shown) = shown
                && self.newest_display_change(display)
            {
                s.display_settings = Some(shown);
            }
            s.bootstrapped = true;
            s.ops.insert(
                "bootstrap".into(),
                match failure.clone() {
                    Some(e) => OpState::Failed(e),
                    None => OpState::Done,
                },
            );
        });
        if current.is_some() && self.with_state(|s| s.me().is_some()) {
            // For the sidebar's counts; their pages read them again.
            self.load_friends();
            self.load_dm_requests();
            self.load_blocks();
            self.load_nicknames();
            self.load_privacy();
            self.load_server_tags();
            self.load_scheduled();
            self.load_bookmarks();
            // Before the socket: an outage may keep it from opening.
            self.load_notice();
            self.load_operator_messages();
            self.load_report_notices();
            self.ensure_gateway();
            self.activity();
            self.sync_topics();
        }
    }
}
