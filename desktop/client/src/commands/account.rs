use super::{AccountChoice, SettingTarget};
use crate::Client;
use crate::http::{ApiError, Download};
use crate::models::{
    AccountClosing, DeleteConfirmation, Deletion, DisplayChange, EXPORT_DOWNLOAD_PATH,
    ExportOptions, Gif, ModeDuration, ModeState, NotificationLevel, NotificationPrivacy,
    NotificationSettingBody, PresenceMode, ProfilePatch, ThemeDocument, TypingStyle, base_slug,
};
use crate::store::{AccountClosed, Notice, OpState, Session, State};
use std::sync::atomic::Ordering;
use uuid::Uuid;

impl Client {
    /// Op key `profile`; the session user is replaced by the answer.
    pub fn update_profile(&self, patch: ProfilePatch) {
        let http = self.http().clone();
        self.run(
            "profile",
            async move { http.update_me(&patch).await },
            |s, user| s.session = Session::Authenticated(Box::new(user)),
        );
    }

    /// The username picked in the one-time dialog (GEL-269). Op key
    /// `username`.
    pub fn pick_username(&self, username: String) {
        self.answer_username(ProfilePatch {
            username: Some(username),
            ..ProfilePatch::default()
        });
    }

    /// Keeps the generated username. Names none, so a stale dialog takes
    /// back none picked elsewhere. Op key `username`.
    pub fn keep_username(&self) {
        self.answer_username(ProfilePatch {
            username_chosen: Some(true),
            ..ProfilePatch::default()
        });
    }

    fn answer_username(&self, patch: ProfilePatch) {
        let http = self.http().clone();
        self.run(
            "username",
            async move { http.update_me(&patch).await },
            |s, user| s.session = Session::Authenticated(Box::new(user)),
        );
    }

    /// Op key `avatar`.
    pub fn upload_avatar(&self, content_type: &str, data: Vec<u8>) {
        let http = self.http().clone();
        let content_type = content_type.to_owned();
        self.run(
            "avatar",
            async move { http.upload_avatar(&content_type, data).await },
            |s, user| s.session = Session::Authenticated(Box::new(user)),
        );
    }

    /// The account's earlier pictures (GEL-332). Op key `recent_avatars`.
    pub fn load_recent_avatars(&self) {
        let http = self.http().clone();
        self.run(
            "recent_avatars",
            async move { http.recent_avatars().await },
            |s, list| s.recent_avatars = Some(list),
        );
    }

    /// An earlier picture becomes the account's again; the answer
    /// replaces the session user, as an upload's does. Op key `avatar`.
    pub fn use_recent_avatar(&self, file: Uuid) {
        let http = self.http().clone();
        self.run(
            "avatar",
            async move { http.use_recent_avatar(file).await },
            |s, user| s.session = Session::Authenticated(Box::new(user)),
        );
    }

    /// Deletes an earlier picture and drops it from the list; one gone
    /// already (another device removed it) is dropped too. Op key
    /// `recent_avatar_remove`, whose failure is a toast.
    pub fn remove_recent_avatar(&self, file: Uuid) {
        let http = self.http().clone();
        self.run(
            "recent_avatar_remove",
            async move {
                match http.remove_recent_avatar(file).await {
                    Err(error) if error.status() == Some(404) => Ok(()),
                    other => other,
                }
            },
            move |s, ()| {
                if let Some(list) = &mut s.recent_avatars {
                    list.retain(|a| a.file != file);
                }
            },
        );
    }

    /// Op key `banner`.
    pub fn upload_banner(&self, content_type: &str, data: Vec<u8>) {
        let http = self.http().clone();
        let content_type = content_type.to_owned();
        self.run(
            "banner",
            async move { http.upload_banner(&content_type, data).await },
            |s, user| s.session = Session::Authenticated(Box::new(user)),
        );
    }

    /// Op key `themes`; `theme_conflict` when another device saved first.
    pub fn save_themes(&self, doc: ThemeDocument) {
        let op = self.begin("themes");
        let this = self.clone();
        self.spawn(async move {
            match this.http().put_themes(&doc).await {
                Ok(doc) => {
                    this.write_in(op.epoch, |s| {
                        s.ops.insert(op.key, OpState::Done);
                        s.themes = Some(doc);
                    });
                }
                Err(error) if this.epoch() == op.epoch => this.fail_op(&op.key, error),
                Err(_) => {}
            }
            this.catch_up_themes().await;
        });
    }

    /// The gateway said the account's themes are at `revision` now.
    pub(crate) fn themes_announced(&self, revision: i64) {
        self.write(|s| s.themes_announced = s.themes_announced.max(revision));
        let this = self.clone();
        self.spawn(async move { this.catch_up_themes().await });
    }

    /// The socket is back: a `th` sent while it was down reached nobody
    /// here, so the next revision counts as announced. A save on its way
    /// brings that revision itself, or fails and reads the themes.
    pub(super) fn themes_may_have_changed(&self) {
        let next = self.with_state(|s| s.themes.as_ref().map_or(0, |t| t.revision + 1));
        self.themes_announced(next);
    }

    /// Reads the themes again when another device changed them. The own
    /// change is announced too, often before its answer: [`Self::save_themes`]
    /// ends here, so a save on its way is waited for.
    async fn catch_up_themes(&self) {
        let behind = |s: &State| {
            !matches!(s.ops.get("themes"), Some(OpState::Pending))
                && s.themes
                    .as_ref()
                    .is_none_or(|t| t.revision < s.themes_announced)
        };
        let epoch = self.epoch();
        if !self.with_state(behind) {
            return;
        }
        if let Ok(doc) = self.http().themes().await {
            self.write_in(epoch, |s| {
                if behind(s) {
                    s.themes = Some(doc);
                }
            });
        }
    }

    /// Op key `notifications`; settings and unread levels are refetched.
    /// The dialog shows a failure itself.
    pub fn set_notifications(&self, target: SettingTarget, body: NotificationSettingBody) {
        self.save_notifications("notifications", target, body, None);
    }

    /// Like `set_notifications`, from a row menu that is gone by the time
    /// the answer comes: op key `notify_menu`, whose failure is a toast;
    /// `done`, the menu's confirmation (GEL-195), shows once it is saved.
    pub fn set_notifications_from_menu(
        &self,
        target: SettingTarget,
        body: NotificationSettingBody,
        done: Option<Notice>,
    ) {
        self.save_notifications("notify_menu", target, body, done);
    }

    fn save_notifications(
        &self,
        op: &'static str,
        target: SettingTarget,
        body: NotificationSettingBody,
        done: Option<Notice>,
    ) {
        let op = self.begin(op);
        let this = self.clone();
        self.spawn(async move {
            let http = this.http().clone();
            let work = async move {
                // Would overwrite a newer server's level with a guess.
                if body.level == Some(NotificationLevel::Unknown) {
                    return Err(ApiError::Api {
                        status: 0,
                        code: "unknown_level".into(),
                        message: gelabber_i18n::shell::notify_unknown_level().into(),
                        fields: serde_json::Value::Null,
                        retry_after: None,
                        request_id: None,
                        scope: None,
                        limit: None,
                        measure: None,
                    });
                }
                match target {
                    SettingTarget::Server(id) => http.set_server_notifications(id, &body).await,
                    SettingTarget::Category(id) => http.set_category_notifications(id, &body).await,
                    SettingTarget::Channel(id) => http.set_channel_notifications(id, &body).await,
                }
            };
            if this.op(&op, work).await.is_some() {
                if let Some(done) = done {
                    this.notify(done);
                }
                this.reload_notification_settings().await;
            }
        });
    }

    pub(super) async fn reload_notification_settings(&self) {
        let http = self.http().clone();
        let epoch = self.epoch();
        // `ns` also says the account's privacy changed (GEL-235: its Live
        // notices).
        let (settings, categories, unread, privacy) = tokio::join!(
            http.notification_settings(),
            http.category_notification_settings(),
            http.unread(),
            http.notification_privacy()
        );
        self.write_in(epoch, |s| {
            s.take_notification_settings(settings, categories);
            if let Ok(privacy) = privacy {
                s.notification_privacy = Some(privacy);
            }
            if let Ok(rows) = unread {
                s.replace_read_states(rows);
            }
        });
    }

    /// Sets the account's manual presence (#590): shown at once, the
    /// server's answer kept; on failure the earlier mode comes back and op
    /// `presence_mode` says so.
    pub fn set_presence_mode(&self, mode: PresenceMode, duration: ModeDuration) {
        let before = self.write(|s| {
            let before = s.presence_mode;
            s.presence_mode = ModeState {
                mode,
                until: match mode {
                    PresenceMode::Auto => None,
                    _ => duration.until(chrono::Utc::now()),
                },
            };
            before
        });
        let http = self.http().clone();
        let epoch = self.epoch();
        let this = self.clone();
        self.write(|s| s.ops.insert("presence_mode".into(), OpState::Pending));
        self.spawn(async move {
            match http.set_presence_mode(mode, duration).await {
                Ok(saved) => {
                    this.write_in(epoch, |s| {
                        s.ops.insert("presence_mode".into(), OpState::Done);
                        // A newer choice made meanwhile keeps its own.
                        if s.presence_mode.mode == mode {
                            s.presence_mode = saved;
                        }
                    });
                }
                Err(error) => {
                    this.write_in(epoch, |s| {
                        if s.presence_mode.mode == mode {
                            s.presence_mode = before;
                        }
                    });
                    if this.epoch() == epoch {
                        this.fail_op("presence_mode", error);
                    }
                }
            }
        });
    }

    /// The mode again after a reconnect: a `pm` may have gone by.
    pub(super) async fn reload_presence_mode(&self) {
        let http = self.http().clone();
        let epoch = self.epoch();
        if let Ok(mode) = http.presence_mode().await {
            self.write_in(epoch, |s| s.presence_mode = mode);
        }
    }

    /// The account as the server has it, after a (re)connect: a change made
    /// on another device meanwhile sent this one nothing (GEL-111). Dropped
    /// when the account changed here in the meantime.
    pub(super) async fn reload_account(&self) {
        let http = self.http().clone();
        let epoch = self.epoch();
        let Some(before) = self.with_state(|s| s.me().cloned()) else {
            return;
        };
        if let Ok(user) = http.me().await {
            self.write_in(epoch, |s| {
                if s.me() == Some(&before) {
                    s.session = Session::Authenticated(Box::new(user));
                }
            });
        }
    }

    /// Op key `privacy-load`: reads those settings again where the workspace
    /// loaded without them.
    pub fn load_notification_privacy(&self) {
        let http = self.http().clone();
        self.run(
            "privacy-load",
            async move { http.notification_privacy().await },
            |s, p| s.notification_privacy = Some(p),
        );
    }

    /// Op key `privacy`: both account settings of what notifications say
    /// (`PUT /api/notification-privacy`); the answer is what the server
    /// keeps.
    pub fn set_notification_privacy(&self, privacy: NotificationPrivacy) {
        let http = self.http().clone();
        self.run(
            "privacy",
            async move { http.set_notification_privacy(privacy).await },
            |s, p| s.notification_privacy = Some(p),
        );
    }

    pub(super) fn next_display_change(&self) -> u64 {
        self.inner.display_change.fetch_add(1, Ordering::Relaxed) + 1
    }

    pub(super) fn newest_display_change(&self, change: u64) -> bool {
        self.inner.display_change.load(Ordering::Relaxed) == change
    }

    /// How messages are shown, as the server has it now; without an answer
    /// the last one stays.
    pub(super) async fn reload_display_settings(&self) {
        let http = self.http().clone();
        let epoch = self.epoch();
        let change = self.next_display_change();
        if let Ok(shown) = http.display_settings().await {
            self.write_in(epoch, |s| {
                if self.newest_display_change(change) {
                    s.display_settings = Some(shown);
                }
            });
        }
    }

    /// Changes how messages are shown (GEL-244): at once, then for the
    /// account. On failure it goes back to what the server has. Op key
    /// `set_display_settings`, the newest change's.
    pub fn set_display_settings(&self, change: DisplayChange) {
        let http = self.http().clone();
        let epoch = self.epoch();
        let this = self.clone();
        let number = self.next_display_change();
        let save = self.inner.display_save.fetch_add(1, Ordering::Relaxed) + 1;
        let before = self.write(|s| {
            s.ops
                .insert("set_display_settings".into(), OpState::Pending);
            let before = s.display_settings;
            s.display_settings = Some(change.applied_to(before.unwrap_or_default()));
            before
        });
        self.spawn(async move {
            let result = http.set_display_settings(change).await;
            let failed = result.is_err();
            this.write_in(epoch, |s| {
                let (shown, op) = match result {
                    Ok(saved) => (Some(saved), OpState::Done),
                    Err(error) => (before, OpState::Failed(error)),
                };
                // The server's `ds` about this change comes before its
                // answer, and what was read for it is at least as new.
                if this.newest_display_change(number) {
                    s.display_settings = shown;
                }
                if this.inner.display_save.load(Ordering::Relaxed) == save {
                    s.ops.insert("set_display_settings".into(), op);
                }
            });
            if failed {
                this.reload_display_settings().await;
            }
        });
    }

    /// How the account's typing looks to others (GEL-81). Op key
    /// `typing_style`.
    pub fn load_typing_style(&self) {
        let http = self.http().clone();
        self.run(
            "typing_style",
            async move { http.typing_style().await },
            |s, saved| s.typing_style = Some(saved.style),
        );
    }

    /// Op key `set_typing_style`; the answer is what the server keeps.
    pub fn set_typing_style(&self, style: TypingStyle) {
        let http = self.http().clone();
        self.run(
            "set_typing_style",
            async move { http.set_typing_style(style).await },
            |s, saved| s.typing_style = Some(saved.style),
        );
    }

    pub fn load_gif_status(&self) {
        let http = self.http().clone();
        self.run("gifs", async move { http.gif_status().await }, |s, g| {
            s.gifs = Some(g)
        });
    }

    /// Reads the favourites; a star set meanwhile reads them again itself.
    pub fn load_gif_favourites(&self) {
        let http = self.http().clone();
        let this = self.clone();
        let change = self.inner.star_change.load(Ordering::Relaxed);
        self.run(
            "gif_favourites",
            async move { http.gif_favourites().await },
            move |s, list| {
                if this.inner.star_change.load(Ordering::Relaxed) == change {
                    s.gif_favourites = Some(list);
                }
            },
        );
    }

    /// Op key `gif_star`: keeps a GIF or drops a favourite. The list
    /// changes at once; the requests go one after another, and the last one
    /// reads the list as the server has it, also when one failed.
    pub fn star_gif(&self, gif: &Gif, keep: bool) {
        let change = self.inner.star_change.fetch_add(1, Ordering::Relaxed) + 1;
        let slug = self.write(|s| {
            let Some(list) = &mut s.gif_favourites else {
                return gif.slug.clone();
            };
            let kept = list.kept(gif).map(|kept| kept.slug.clone());
            if keep && kept.is_none() {
                let slug = base_slug(&gif.slug).to_owned();
                list.gifs.insert(
                    0,
                    Gif {
                        slug,
                        ..gif.clone()
                    },
                );
            } else if !keep {
                list.gifs.retain(|g| Some(&g.slug) != kept.as_ref());
            }
            kept.unwrap_or_else(|| gif.slug.clone())
        });
        let epoch = self.epoch();
        let this = self.clone();
        self.spawn(async move {
            let _turn = this.inner.star_turn.lock().await;
            let http = this.http();
            let sent = async {
                if keep {
                    http.keep_gif(&slug).await.map(drop)
                } else {
                    http.drop_gif(&slug).await
                }
            };
            this.op_in(epoch, "gif_star", sent).await;
            let last = this.inner.star_change.load(Ordering::Relaxed) == change;
            if last && this.epoch() == epoch {
                this.load_gif_favourites();
            }
        });
    }

    /// Op key `locale`: saves the account's language, `de` or `en`, which
    /// the interface shows already.
    pub fn set_locale(&self, locale: &str) {
        self.save_choice(AccountChoice::Locale, locale);
    }

    /// Op key `time-format`: saves the clock the account reads times on,
    /// `auto`, `h12` or `h23` (GEL-260), which the interface shows already.
    pub fn set_time_format(&self, format: &str) {
        self.save_choice(AccountChoice::TimeFormat, format);
    }

    /// Only the newest change speaks for the account: an older answer that
    /// arrives late is not taken, and when the newest fails the session user
    /// keeps what the server confirmed last, an older change's or the one
    /// before.
    fn save_choice(&self, choice: AccountChoice, value: &str) {
        let this = self.clone();
        let body = choice.body(value.to_owned());
        let change = choice
            .changes(&self.inner)
            .newest
            .fetch_add(1, Ordering::Relaxed)
            + 1;
        let epoch = self.epoch();
        // At once, so the page never reads the last change's answer as this one's.
        self.write(|s| s.ops.insert(choice.op().into(), OpState::Pending));
        self.spawn(async move {
            let result = this.http().set_locale(&body).await;
            let changes = choice.changes(&this.inner);
            let newest = changes.newest.load(Ordering::Relaxed) == change;
            match result {
                Ok(saved) if newest => {
                    *changes.meanwhile.lock() = None;
                    this.write_in(epoch, |s| {
                        if let Some(saved) = choice.of(saved) {
                            choice.record(s, saved);
                        }
                        s.ops.insert(choice.op().into(), OpState::Done)
                    });
                }
                Ok(saved) => {
                    *changes.meanwhile.lock() = choice.of(saved).map(|saved| (epoch, saved));
                }
                Err(error) if newest => {
                    let meanwhile = changes.meanwhile.lock().take();
                    this.write_in(epoch, |s| {
                        if let Some((at, saved)) = meanwhile
                            && at == epoch
                        {
                            choice.record(s, saved);
                        }
                        s.ops.insert(choice.op().into(), OpState::Failed(error))
                    });
                }
                Err(_) => {}
            }
        });
    }

    /// The account's signed-in devices into `State::devices`. Op key
    /// `devices`.
    pub fn load_devices(&self) {
        let http = self.http().clone();
        self.run(
            "devices",
            async move { http.sessions().await },
            |s, list| s.devices = Some(list),
        );
    }

    /// "Abmelden" on another device's row, once the password dialog was
    /// confirmed (`signOutDevices`): ended through the API, then the list is
    /// read again; one that is gone already only refreshes the list. This
    /// device's row signs out as the user panel does ([`Self::logout`]).
    /// Op key `revoke_device:<id>`, done once the list is read again.
    pub fn revoke_device(&self, id: Uuid, current_password: String) {
        let http = self.http().clone();
        self.run(
            format!("revoke_device:{id}"),
            async move {
                match http.revoke_session(id, &current_password).await {
                    Err(e) if e.code() != "not_found" => return Err(e),
                    _ => {}
                }
                http.sessions().await
            },
            |s, list| s.devices = Some(list),
        );
    }

    /// "Alle anderen Geräte abmelden" once the password dialog was confirmed
    /// (GEL-139): every device but this one, then the list is read again.
    /// Op key `revoke_others`, done once the list is read again.
    pub fn revoke_other_devices(&self, current_password: String) {
        let http = self.http().clone();
        self.run(
            "revoke_others",
            async move {
                http.revoke_other_sessions(&current_password).await?;
                http.sessions().await
            },
            |s, list| s.devices = Some(list),
        );
    }

    /// The data export into `State::export`. While it is being built the
    /// page calls this every [`EXPORT_POLL`] while it is shown. Op key
    /// `export`.
    pub fn load_export(&self) {
        let http = self.http().clone();
        self.run(
            "export",
            async move { http.export_status().await },
            |s, e| s.export = Some(e),
        );
    }

    /// Today's uploads against the daily limit (GEL-227). Op key
    /// `upload_quota`.
    pub fn load_upload_quota(&self) {
        let http = self.http().clone();
        self.run(
            "upload_quota",
            async move { http.upload_quota().await },
            |s, q| s.upload_quota = Some(q),
        );
    }

    /// "Export anfordern" / "Erneut anfordern". `export_pending` (409) and
    /// `rate_limited` (429, with `retry_after`) fail the op. Op key
    /// `request_export`.
    pub fn request_export(&self, options: ExportOptions) {
        let http = self.http().clone();
        self.run(
            "request_export",
            async move { http.request_export(&options).await },
            |s, e| s.export = Some(e),
        );
    }

    /// "Herunterladen": streams the ready archive into `target`
    /// ([`Http::download_to`](crate::Http::download_to)) and hands the
    /// outcome to `done`, which says so wherever the person is by then.
    /// Op key `export_download`, pending while it runs and gone after.
    pub fn download_export(
        &self,
        target: std::path::PathBuf,
        done: impl FnOnce(Result<(), crate::DownloadError>) + Send + 'static,
    ) {
        let http = self.http().clone();
        self.write(|s| s.ops.insert("export_download".into(), OpState::Pending));
        let this = self.clone();
        self.spawn(async move {
            let result = http
                .download_to(EXPORT_DOWNLOAD_PATH, &target, Download::Archive, |_| {})
                .await;
            this.write(|s| s.ops.remove("export_download"));
            done(result.map(drop));
        });
    }

    /// Deletes the account (`deleteAndLeave`): at once, or deactivated
    /// until `deletion.due` (GEL-291). On `202` this client signs out as
    /// [`Self::logout`] does, without a request of its own, and
    /// `State::account_closed` with `State::deletion_due` ask the login
    /// page for its notice; the interface leaves the call. `409
    /// owns_servers` puts the servers in the way into
    /// `State::owned_servers` and fails the op with that code. Op key
    /// `delete_account`. `code`: with two-factor sign-in.
    pub fn delete_account(
        &self,
        confirmation: DeleteConfirmation,
        code: Option<String>,
        deletion: Deletion,
    ) {
        self.close_account(Some(deletion), confirmation, code);
    }

    /// Deactivates the account (GEL-287), as [`Self::delete_account`] with
    /// the same answers. Op key `deactivate_account`.
    pub fn deactivate_account(&self, confirmation: DeleteConfirmation, code: Option<String>) {
        self.close_account(None, confirmation, code);
    }

    /// Deletes the account with `deletion`, else deactivates it.
    fn close_account(
        &self,
        deletion: Option<Deletion>,
        confirmation: DeleteConfirmation,
        code: Option<String>,
    ) {
        let closed = match deletion {
            Some(_) => AccountClosed::Deleted,
            None => AccountClosed::Deactivated,
        };
        let key = closed.op_key();
        // Pending at once: a 401 from the closing socket meanwhile is this
        // request, not an expired session.
        self.write(|s| {
            s.owned_servers = None;
            s.ops.insert(key.into(), OpState::Pending)
        });
        let this = self.clone();
        self.spawn(async move {
            let epoch = this.epoch();
            let http = this.http().clone();
            let answer = match deletion {
                Some(deletion) => {
                    http.delete_account(&confirmation, code.as_deref(), deletion.keep_messages)
                        .await
                }
                None => {
                    http.deactivate_account(&confirmation, code.as_deref())
                        .await
                }
            };
            match answer {
                Ok(AccountClosing::Done) => {
                    this.stop_typing();
                    this.stop_gateway();
                    this.write(|s| {
                        s.reset_account();
                        s.session = Session::Anonymous;
                        s.account_closed = Some(closed);
                        s.deletion_due = deletion.and_then(|d| d.due);
                        s.ops.insert(key.into(), OpState::Done);
                    });
                }
                Ok(AccountClosing::OwnsServers(servers)) => {
                    this.write_in(epoch, |s| s.owned_servers = Some(servers));
                    if this.epoch() == epoch {
                        this.fail_op(key, owns_servers());
                    }
                }
                Err(error) => {
                    let ended = error.is_unauthenticated();
                    if this.epoch() == epoch {
                        this.fail_op(key, error);
                        if ended {
                            this.signed_out_by_server();
                        }
                    }
                }
            }
        });
    }
}

/// The op failure of a deletion that `409 owns_servers` refused.
fn owns_servers() -> ApiError {
    ApiError::Api {
        status: 409,
        code: "owns_servers".into(),
        message: crate::http::error_message("owns_servers").into(),
        fields: serde_json::Value::Null,
        retry_after: None,
        request_id: None,
        scope: None,
        limit: None,
        measure: None,
    }
}
