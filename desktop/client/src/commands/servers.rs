use crate::Client;
use crate::http::ApiError;
use crate::models::{
    AudioQuality, CategoryPatch, Channel, ChannelPatch, ContentNotice, DeleteMessages,
    ListingSettings, NewChannel, NewRole, NotificationLevel, PauseJoins, Permission, RolePatch,
    Server, ServerPatch, ServerPicture, ServerProfile, ServerProfilePatch, UpdatedServer,
};
use crate::store::{Notice, OpState, State};
use uuid::Uuid;

impl Client {
    /// Op key `create_server`; the new server joins the list. Its picture,
    /// with its content type, goes up once the server exists, under
    /// `server_picture:<id>` (GEL-115): the server stays when that fails.
    /// `template` as for [`crate::Http::create_server`].
    pub fn create_server(
        &self,
        name: &str,
        template: Option<&str>,
        picture: Option<(Vec<u8>, &'static str)>,
    ) {
        let name = name.to_owned();
        let template = template.map(str::to_owned);
        let op = self.begin("create_server");
        let epoch = op.epoch;
        let this = self.clone();
        self.spawn(async move {
            let http = this.http().clone();
            // In the list before the operation is done: the dialog then opens
            // the newest server there.
            let work = async {
                let detail = http.create_server(&name, template.as_deref()).await?;
                let id = detail.server.id;
                this.write_in(epoch, |s| {
                    if s.server(id).is_none() {
                        s.servers.push(detail.server.clone());
                    }
                    s.server_details.insert(id, detail);
                });
                Ok(id)
            };
            if let Some(id) = this.op(&op, work).await {
                // Now that the state has it.
                this.sync_topics();
                if let Some((data, kind)) = picture {
                    let work = http.upload_server_icon(id, kind, data);
                    if let Some(server) = this
                        .op_in(epoch, &format!("server_picture:{id}"), work)
                        .await
                    {
                        this.write_in(epoch, |s| apply_server(s, id, server));
                    }
                }
            }
        });
    }

    /// Op key `join`; refetches the list.
    pub fn join_invite(&self, code: &str) {
        let op = self.begin("join");
        let this = self.clone();
        let code = code.to_owned();
        self.spawn(async move {
            let http = this.http().clone();
            if this.op(&op, http.join_invite(&code)).await.is_some() {
                this.reload_servers().await;
                this.reload_unread().await;
            }
        });
    }

    /// Op key `server_update:<id>`.
    pub fn update_server(&self, id: Uuid, patch: ServerPatch) {
        self.server_update(format!("server_update:{id}"), id, patch);
    }

    /// The level members without their own setting get (GEL-203). Op key
    /// `default_notify_level:<id>`, apart from the name's save.
    pub fn set_default_notify_level(&self, id: Uuid, level: NotificationLevel) {
        let patch = ServerPatch {
            default_notify_level: Some(level),
            ..Default::default()
        };
        self.server_update(format!("default_notify_level:{id}"), id, patch);
    }

    /// Where the server moves idle members (GEL-198), `None` for nowhere.
    /// Op key `afk:<id>`, as for the time.
    pub fn set_afk_channel(&self, id: Uuid, channel: Option<Uuid>) {
        let patch = ServerPatch {
            afk_channel_id: Some(channel.map(|c| c.to_string()).unwrap_or_default()),
            ..Default::default()
        };
        self.server_update(format!("afk:{id}"), id, patch);
    }

    /// After how many seconds, one of [`crate::models::AFK_TIMES`].
    pub fn set_afk_timeout(&self, id: Uuid, seconds: u32) {
        let patch = ServerPatch {
            afk_timeout_s: Some(seconds),
            ..Default::default()
        };
        self.server_update(format!("afk:{id}"), id, patch);
    }

    /// Where a line says who joined (GEL-138), `None` for nowhere. Op key
    /// `system_channel:<id>`.
    pub fn set_system_channel(&self, id: Uuid, channel: Option<Uuid>) {
        let patch = ServerPatch {
            system_channel_id: Some(channel.map(|c| c.to_string()).unwrap_or_default()),
            ..Default::default()
        };
        self.server_update(format!("system_channel:{id}"), id, patch);
    }

    /// The text on top of the overview (GEL-156), "" for none. Op key
    /// `welcome_text:<id>`.
    pub fn set_welcome_text(&self, id: Uuid, text: String) {
        let patch = ServerPatch {
            welcome_text: Some(text),
            ..Default::default()
        };
        self.server_update(format!("welcome_text:{id}"), id, patch);
    }

    /// The rules (GEL-160), "" for none. Op key `rules_text:<id>`.
    pub fn set_rules_text(&self, id: Uuid, text: String) {
        let patch = ServerPatch {
            rules_text: Some(text),
            ..Default::default()
        };
        self.server_update(format!("rules_text:{id}"), id, patch);
    }

    /// Whether new members have to accept the rules. Op key
    /// `rules_required:<id>`.
    pub fn set_rules_required(&self, id: Uuid, required: bool) {
        let patch = ServerPatch {
            rules_required: Some(required),
            ..Default::default()
        };
        self.server_update(format!("rules_required:{id}"), id, patch);
    }

    /// Accepts the rules of the `version` the user read (GEL-160). When the
    /// owner asked everyone again since, the server is read again and so
    /// shows the newer ones. Op key `accept_rules:<server>`.
    pub fn accept_rules(&self, server: Uuid, version: i32) {
        let op = self.begin(format!("accept_rules:{server}"));
        let this = self.clone();
        self.spawn(async move {
            let http = this.http().clone();
            let accepted = this.op(&op, http.accept_rules(server, version)).await;
            if accepted.is_some() {
                this.write_in(op.epoch, |s| rules_accepted(s, server));
            } else {
                let _ = this.reload_server(server).await;
            }
        });
    }

    /// Whether the server is an 18+ one (GEL-264). Op key `adult:<id>`.
    pub fn set_adult(&self, id: Uuid, adult: bool) {
        let patch = ServerPatch {
            adult: Some(adult),
            ..Default::default()
        };
        self.server_update(format!("adult:{id}"), id, patch);
    }

    /// Confirms a content notice of `server` (GEL-264). When the channel
    /// warns of something else by now, the server is read again and so
    /// shows the newer notice. Op key `acknowledge:<server>`.
    pub fn acknowledge_content(&self, server: Uuid, notice: ContentNotice) {
        let op = self.begin(format!("acknowledge:{server}"));
        let this = self.clone();
        self.spawn(async move {
            if this.epoch() != op.epoch {
                return;
            }
            let http = this.http().clone();
            if let Err(error) = http.acknowledge_content(server, notice).await {
                if this.epoch() == op.epoch {
                    let _ = this.reload_server(server).await;
                    this.fail_op(&op.key, error);
                }
                return;
            }
            let channel = match notice {
                ContentNotice::Server => None,
                ContentNotice::Channel(channel, _) => Some(channel),
            };
            // In one write: whoever waits for the operation finds no notice.
            this.write_in(op.epoch, |s| {
                content_acknowledged(s, server, channel);
                s.ops.insert(op.key, OpState::Done);
            });
            this.refresh_unread();
        });
    }

    /// Has every member but the owner accept the rules again (GEL-160). Op
    /// key `ask_rules_again:<server>`.
    pub fn ask_rules_again(&self, server: Uuid) {
        let http = self.http().clone();
        self.run(
            format!("ask_rules_again:{server}"),
            async move { http.ask_rules_again(server).await },
            move |s, rules| {
                if let Some(detail) = s.server_details.get_mut(&server) {
                    detail.rules = Some(rules);
                }
            },
        );
    }

    /// "Alle Mitglieder": the members' permissions, one op per write so
    /// quick toggles each get their own answer. Op key
    /// `member_permissions:<id>:<seq>`; see
    /// [`Self::member_permissions_answered`].
    pub fn update_member_permissions(&self, id: Uuid, permissions: Vec<Permission>, seq: u64) {
        let patch = ServerPatch {
            member_permissions: Some(permissions),
            ..Default::default()
        };
        let http = self.http().clone();
        let op = format!("member_permissions:{id}:{seq}");
        let epoch = self.write(|s| {
            s.ops.insert(op, OpState::Pending);
            s.epoch
        });
        let this = self.clone();
        self.spawn(async move {
            let result = http.update_server(id, &patch).await;
            if this.epoch() != epoch {
                return;
            }
            let result = result.map(|answer| {
                this.write_in(epoch, |s| apply_update(s, id, answer));
            });
            this.member_permissions_answered(id, seq, result);
        });
    }

    /// An "Alle Mitglieder" write answered, also for the pages' tests: its
    /// op, and for a refusal the error toast's notice, unless a newer write
    /// of the server's member permissions was taken already. Each write
    /// sends the whole list, so the newer one holds this one's change
    /// (GEL-452). A write whose outcome is unknown always gets its notice:
    /// the server may still apply it after the newer one. The client says
    /// it, not the roles panel, which a refusal after the page was left
    /// would no longer reach.
    pub fn member_permissions_answered(
        &self,
        server: Uuid,
        seq: u64,
        result: Result<(), ApiError>,
    ) {
        let op = format!("member_permissions:{server}:{seq}");
        match result {
            Ok(()) => self.write(|s| {
                let taken = s.member_permissions_taken.entry(server).or_default();
                *taken = (*taken).max(seq);
                s.ops.insert(op, OpState::Done);
            }),
            Err(error) => {
                let moot = !error.outcome_unknown()
                    && self.with_state(|s| {
                        s.member_permissions_taken
                            .get(&server)
                            .is_some_and(|taken| *taken > seq)
                    });
                if moot {
                    self.write(|s| {
                        *s.failures.entry(op.clone()).or_default() += 1;
                        s.ops.insert(op, OpState::Failed(error));
                    });
                } else {
                    self.fail_op(&op, error);
                }
            }
        }
    }

    /// What a write of its own answered about the server.
    pub fn server_saved(&self, server: Server) {
        self.write(|s| apply_server(s, server.id, server));
    }

    /// The listing form saved the server's description (GEL-130) and what a
    /// request to join is asked (GEL-153).
    pub fn listing_saved(&self, id: Uuid, settings: &ListingSettings) {
        self.write(|s| {
            let listed = s.servers.iter_mut().find(|v| v.id == id);
            let detail = s.server_details.get_mut(&id).map(|d| &mut d.server);
            for server in listed.into_iter().chain(detail) {
                server.description.clone_from(&settings.description);
                server
                    .join_request_prompt
                    .clone_from(&settings.request_prompt);
                server.join_message_required = settings.message_required;
            }
        });
    }

    fn server_update(&self, op: String, id: Uuid, patch: ServerPatch) {
        let http = self.http().clone();
        self.run(
            op,
            async move { http.update_server(id, &patch).await },
            move |s, answer| apply_update(s, id, answer),
        );
    }

    pub fn leave_server(&self, id: Uuid) {
        self.drop_server(id, false);
    }

    /// Owner only.
    pub fn delete_server(&self, id: Uuid) {
        self.drop_server(id, true);
    }

    fn drop_server(&self, id: Uuid, delete: bool) {
        let key = if delete {
            format!("delete_server:{id}")
        } else {
            format!("leave:{id}")
        };
        let op = self.begin(key);
        let this = self.clone();
        self.spawn(async move {
            let http = this.http().clone();
            let work = async move {
                if delete {
                    http.delete_server(id).await
                } else {
                    http.leave_server(id).await
                }
            };
            if this.op(&op, work).await.is_some() {
                this.write(|s| s.forget_server(id));
                this.sync_topics();
            }
        });
    }

    /// Changes on a server, then its detail is fetched again. Op key `op`.
    /// A refusal for a role deleted or a member gone in the meantime reads
    /// it again as well.
    pub fn server_change<T, F>(&self, op: impl Into<String>, server: Uuid, work: F)
    where
        T: Send + 'static,
        F: Future<Output = Result<T, ApiError>> + Send + 'static,
    {
        let this = self.clone();
        let op = self.begin(op);
        self.spawn(async move {
            if this.op(&op, work).await.is_some() || this.failed_on_stale_ids(&op.key) {
                let _ = this.reload_server(server).await;
            }
        });
    }

    /// Whether the op `key` failed because one of the roles it sent no
    /// longer exists, or one of a channel's single members left the server
    /// (GEL-99), before this client heard of it: the server's roles and
    /// members are read again (GEL-135).
    fn failed_on_stale_ids(&self, key: &str) -> bool {
        self.with_state(|s| {
            matches!(
                s.op(key),
                Some(OpState::Failed(error))
                    if error.code() == "validation_failed"
                        && ["role_ids", "member_ids"]
                            .iter()
                            .any(|field| error.field(field) == Some("invalid"))
            )
        })
    }

    /// The channel once the server has it and its detail is fetched again;
    /// `None` when creating it failed. If only its voice settings or its
    /// tags fail, it is there without them.
    pub async fn create_channel(&self, server: Uuid, new: NewChannel) -> Option<Channel> {
        let epoch = self.epoch();
        let http = self.http();
        let create = http.create_channel(
            server,
            &new.name,
            new.kind,
            new.category,
            &new.lists,
            new.topic.as_deref(),
            new.content_warning,
        );
        let created = self.op_in(epoch, "create_channel", create).await;
        if let Some(channel) = &created {
            let voice = new.user_limit.is_some() || new.audio_quality != AudioQuality::Standard;
            let settings = ChannelPatch {
                user_limit: new.user_limit,
                audio_quality: voice.then_some(new.audio_quality),
                require_tag: new.require_tag.then_some(true),
                ..ChannelPatch::default()
            };
            if settings != ChannelPatch::default() {
                let save = http.update_channel(channel.id, &settings);
                self.op_in(epoch, &format!("channel:{}", channel.id), save)
                    .await;
            }
            self.apply_forum_tags(epoch, channel.id, new.tags).await;
        }
        if created.is_some() || self.failed_on_stale_ids("create_channel") {
            let _ = self.reload_server(server).await;
        }
        created
    }

    pub fn update_channel(&self, server: Uuid, channel: Uuid, patch: ChannelPatch) {
        let http = self.http().clone();
        self.server_change(format!("channel:{channel}"), server, async move {
            http.update_channel(channel, &patch).await
        });
    }

    pub fn delete_channel(&self, server: Uuid, channel: Uuid) {
        let http = self.http().clone();
        self.server_change(format!("delete_channel:{channel}"), server, async move {
            http.delete_channel(channel).await
        });
    }

    pub fn create_category(&self, server: Uuid, category: CategoryPatch) {
        let http = self.http().clone();
        self.server_change("create_category", server, async move {
            http.create_category(server, &category).await
        });
    }

    /// Saves the category's dialog (GEL-95): the `patch` when there is
    /// one, then the category's lists onto the `apply` channels, in this
    /// order, as the apply copies what the category holds once patched.
    pub fn update_category(
        &self,
        server: Uuid,
        category: Uuid,
        patch: Option<CategoryPatch>,
        apply: Vec<Uuid>,
    ) {
        let http = self.http().clone();
        self.server_change(format!("category:{category}"), server, async move {
            if let Some(patch) = patch {
                http.update_category(category, &patch).await?;
            }
            if !apply.is_empty() {
                http.apply_category_access(category, &apply).await?;
            }
            Ok(())
        });
    }

    pub fn delete_category(&self, server: Uuid, category: Uuid) {
        let http = self.http().clone();
        self.server_change(format!("delete_category:{category}"), server, async move {
            http.delete_category(category).await
        });
    }

    /// A kick; once through, "{name} wurde entfernt" (GEL-126). `reason`
    /// goes to the audit log (GEL-140); blank is none.
    pub fn kick(&self, server: Uuid, user: Uuid, reason: String) {
        let http = self.http().clone();
        let announce = self.removal_notice(server, user, gelabber_i18n::servers::member_kicked);
        self.server_change(format!("kick:{user}"), server, async move {
            http.kick(server, user, Some(&reason)).await?;
            announce();
            Ok(())
        });
    }

    /// A ban; once through, "{name} wurde gesperrt" (GEL-126). `reason` as
    /// in [`Self::kick`]; `delete` deletes the member's recent messages in
    /// the server too (GEL-118).
    pub fn ban(&self, server: Uuid, user: Uuid, reason: String, delete: DeleteMessages) {
        let http = self.http().clone();
        let announce = self.removal_notice(server, user, gelabber_i18n::servers::member_banned);
        self.server_change(format!("ban:{user}"), server, async move {
            http.ban(server, user, Some(&reason), delete).await?;
            announce();
            Ok(())
        });
    }

    /// A timeout of `seconds` for `user` (GEL-113); `reason` as in
    /// [`Self::kick`]. The detail read again shows its end.
    pub fn timeout_member(&self, server: Uuid, user: Uuid, seconds: u32, reason: String) {
        let http = self.http().clone();
        self.server_change(format!("timeout:{user}"), server, async move {
            http.timeout(server, user, seconds, Some(&reason)).await
        });
    }

    /// Ends `user`'s timeout before its time (GEL-113).
    pub fn lift_timeout(&self, server: Uuid, user: Uuid) {
        let http = self.http().clone();
        self.server_change(format!("lift_timeout:{user}"), server, async move {
            http.lift_timeout(server, user).await
        });
    }

    /// The account's own texts in `server` (GEL-91, GEL-94). Op key
    /// `server_profile:{server}`, whose failure the dialog shows; the
    /// pictures below share it.
    pub fn set_server_texts(&self, server: Uuid, texts: ServerProfilePatch) {
        let http = self.http().clone();
        self.server_profile_op(server, async move {
            http.set_server_texts(server, &texts).await
        });
    }

    pub fn upload_server_picture(
        &self,
        server: Uuid,
        picture: ServerPicture,
        content_type: &str,
        data: Vec<u8>,
    ) {
        let (http, content_type) = (self.http().clone(), content_type.to_owned());
        self.server_profile_op(server, async move {
            http.upload_server_picture(server, picture, &content_type, data)
                .await
        });
    }

    pub fn remove_server_picture(&self, server: Uuid, picture: ServerPicture) {
        let http = self.http().clone();
        self.server_profile_op(server, async move {
            http.remove_server_picture(server, picture).await
        });
    }

    fn server_profile_op(
        &self,
        server: Uuid,
        work: impl Future<Output = Result<ServerProfile, ApiError>> + Send + 'static,
    ) {
        let me = self.with_state(|s| s.me().map(|u| u.id));
        self.run(format!("server_profile:{server}"), work, move |s, kept| {
            if let Some(me) = me {
                s.keep_server_profile(server, me, kept);
            }
        });
    }

    /// A moderator takes `user`'s nickname in `server` away (GEL-91). Op
    /// key `nickname_reset:{user}`.
    pub fn reset_server_nickname(&self, server: Uuid, user: Uuid) {
        let http = self.http().clone();
        self.run(
            format!("nickname_reset:{user}"),
            async move { http.reset_server_nickname(server, user).await },
            move |s, ()| s.set_server_nickname(server, user, None),
        );
    }

    /// A moderator ends `user`'s seat in `server`'s voice (GEL-145).
    pub fn voice_disconnect(&self, server: Uuid, user: Uuid) {
        let http = self.http().clone();
        self.voice_moderation(format!("voice_disconnect:{user}"), async move {
            http.voice_disconnect(server, user).await
        });
    }

    /// A moderator moves `user`'s seat in `server` to `channel` (GEL-145).
    pub fn voice_move(&self, server: Uuid, user: Uuid, channel: Uuid) {
        let http = self.http().clone();
        self.voice_moderation(format!("voice_move:{user}"), async move {
            http.voice_move(server, user, channel).await
        });
    }

    /// A moderator mutes `user` for everyone in `server`, or lifts it
    /// (GEL-145); the gateway's `sm` shows it.
    pub fn voice_mute(&self, server: Uuid, user: Uuid, muted: bool) {
        let http = self.http().clone();
        self.voice_moderation(format!("voice_mute:{user}"), async move {
            http.voice_mute(server, user, Some(muted), None).await
        });
    }

    /// As [`Self::voice_mute`] for deafen (`sd`).
    pub fn voice_deafen(&self, server: Uuid, user: Uuid, deafened: bool) {
        let http = self.http().clone();
        self.voice_moderation(format!("voice_deafen:{user}"), async move {
            http.voice_mute(server, user, None, Some(deafened)).await
        });
    }

    /// The request of a voice moderation; a refusal toasts (`failure_text`).
    fn voice_moderation<T: Send + 'static>(
        &self,
        op: String,
        work: impl Future<Output = Result<T, ApiError>> + Send + 'static,
    ) {
        let op = self.begin(op);
        let this = self.clone();
        self.spawn(async move {
            this.op(&op, work).await;
        });
    }

    /// Pauses every way into `server` (GEL-157). The detail read again
    /// shows the pause.
    pub fn pause_joins(&self, server: Uuid, pause: PauseJoins) {
        let http = self.http().clone();
        self.server_change(format!("pause_joins:{server}"), server, async move {
            http.pause_joins(server, pause).await
        });
    }

    /// Ends the pause of `server`'s ways in (GEL-157).
    pub fn resume_joins(&self, server: Uuid) {
        let http = self.http().clone();
        self.server_change(format!("resume_joins:{server}"), server, async move {
            http.resume_joins(server).await
        });
    }

    /// The info toast that names a removed member, read before the request
    /// goes: once it is through, the member is gone from the detail. Says
    /// nothing for someone this client does not know by name.
    pub fn removal_notice(
        &self,
        server: Uuid,
        user: Uuid,
        text: fn(&str) -> String,
    ) -> impl FnOnce() + Send + 'static {
        let this = self.clone();
        let name = self.with_state(|s| {
            s.detail(server)?
                .members
                .iter()
                .find(|m| m.user_id == user)
                .map(|m| m.name.clone())
        });
        move || {
            if let Some(name) = name {
                this.notify(Notice::Info(text(&name)));
            }
        }
    }

    /// A role write, then the server's detail and the list are read again:
    /// the caller's own rights may have changed. Op key `op`.
    fn role_change<T, F>(&self, op: String, server: Uuid, work: F)
    where
        T: Send + 'static,
        F: Future<Output = Result<T, ApiError>> + Send + 'static,
    {
        let op = self.begin(op);
        let this = self.clone();
        self.spawn(async move {
            if this.op(&op, work).await.is_some() {
                this.reload_servers().await;
                let _ = this.reload_server(server).await;
            } else if this.failed_on_stale_ids(&op.key) {
                let _ = this.reload_server(server).await;
            }
        });
    }

    /// Op key `create_role:<server>`. The new role is in the detail at once.
    pub fn create_role(&self, server: Uuid, role: NewRole) {
        let http = self.http().clone();
        let this = self.clone();
        self.role_change(format!("create_role:{server}"), server, async move {
            let epoch = this.epoch();
            let created = http.create_role(server, &role).await?;
            this.write_in(epoch, |s| {
                if let Some(detail) = s.server_details.get_mut(&server)
                    && !detail.roles.iter().any(|r| r.id == created.id)
                {
                    detail.roles.push(created.clone());
                }
            });
            Ok(created)
        });
    }

    /// "Rolle duplizieren": a copy of `source` named `name`. Op key
    /// `create_role:<server>`, as a new role's. The copy is in the detail
    /// at once, right below its source.
    pub fn duplicate_role(&self, server: Uuid, source: Uuid, name: String) {
        let http = self.http().clone();
        let this = self.clone();
        self.role_change(format!("create_role:{server}"), server, async move {
            let epoch = this.epoch();
            let copy = http.duplicate_role(source, &name).await?;
            this.write_in(epoch, |s| {
                if let Some(detail) = s.server_details.get_mut(&server)
                    && !detail.roles.iter().any(|r| r.id == copy.id)
                {
                    for role in &mut detail.roles {
                        if role.position >= copy.position {
                            role.position += 1;
                        }
                    }
                    detail.roles.push(copy.clone());
                }
            });
            Ok(copy)
        });
    }

    /// Op key `role:<id>:<seq>`: each write its own answer.
    pub fn update_role(&self, server: Uuid, role: Uuid, patch: RolePatch, seq: u64) {
        let http = self.http().clone();
        self.role_change(format!("role:{role}:{seq}"), server, async move {
            http.update_role(role, &patch).await
        });
    }

    /// Op key `delete_role:<id>`.
    pub fn delete_role(&self, server: Uuid, role: Uuid) {
        let http = self.http().clone();
        self.role_change(format!("delete_role:{role}"), server, async move {
            http.delete_role(role).await
        });
    }

    /// The custom roles' new order, highest first. Op key
    /// `role_order:<server>:<seq>`: each write its own answer. The answer's
    /// positions are in the detail before the op ends.
    pub fn reorder_roles(&self, server: Uuid, role_ids: Vec<Uuid>, seq: u64) {
        let http = self.http().clone();
        let this = self.clone();
        self.role_change(format!("role_order:{server}:{seq}"), server, async move {
            let epoch = this.epoch();
            let roles = http.reorder_roles(server, &role_ids).await?;
            this.write_in(epoch, |s| {
                if let Some(detail) = s.server_details.get_mut(&server) {
                    detail.roles = roles;
                }
            });
            Ok(())
        });
    }

    /// Full replacement of a member's custom roles. Op key
    /// `member_roles:<user>:<seq>`: each write its own answer.
    pub fn set_member_roles(&self, server: Uuid, user: Uuid, role_ids: Vec<Uuid>, seq: u64) {
        let http = self.http().clone();
        self.role_change(format!("member_roles:{user}:{seq}"), server, async move {
            http.set_member_roles(server, user, &role_ids).await
        });
    }

    /// Gives `role` to `add` and takes it from `remove`, in one write. Op
    /// key `role_members:<role>:<seq>`: each write its own answer. The
    /// answer's holders are in the detail's members before the op ends.
    pub fn set_role_members(
        &self,
        server: Uuid,
        role: Uuid,
        add: Vec<Uuid>,
        remove: Vec<Uuid>,
        seq: u64,
    ) {
        let http = self.http().clone();
        let this = self.clone();
        self.role_change(format!("role_members:{role}:{seq}"), server, async move {
            let epoch = this.epoch();
            let holders = http.set_role_members(role, &add, &remove).await?;
            this.write_in(epoch, |s| {
                if let Some(detail) = s.server_details.get_mut(&server) {
                    for member in &mut detail.members {
                        let holds = holders.user_ids.contains(&member.user_id);
                        member.role_ids.retain(|id| *id != role);
                        if holds {
                            member.role_ids.push(role);
                        }
                    }
                }
            });
            Ok(())
        });
    }

    /// The signed-in member picks `role` or hands it back (GEL-163), shown
    /// at once ([`State::role_choices`]). Op key `choose_role:<role>`. One
    /// request at a time per role: a choice made meanwhile goes after it, so
    /// the last one stands. The channels follow with the read after it; a
    /// refusal reads the server again too, the role may be gone.
    pub fn choose_role(&self, server: Uuid, role: Uuid, chosen: bool) {
        let under_way = self.write(|s| s.role_choices.insert(role, chosen).is_some());
        if under_way {
            return;
        }
        let op = self.begin(format!("choose_role:{role}"));
        let epoch = op.epoch;
        let http = self.http().clone();
        let this = self.clone();
        self.spawn(async move {
            let work = async {
                let mut sending = chosen;
                loop {
                    let answer = http.choose_role(server, role, sending).await;
                    let newer = this.write_in(epoch, |s| {
                        if let Ok(held) = &answer
                            && let Some(detail) = s.server_details.get_mut(&server)
                            && let Some(me) = detail
                                .members
                                .iter_mut()
                                .find(|m| m.user_id == held.user_id)
                        {
                            me.role_ids.retain(|id| *id != role);
                            if held.role_ids.contains(&role) {
                                me.role_ids.push(role);
                            }
                        }
                        let newest = s.role_choices.get(&role).copied();
                        let newer = newest.filter(|on| answer.is_ok() && *on != sending);
                        if newer.is_none() {
                            s.role_choices.remove(&role);
                        }
                        newer
                    });
                    match newer.flatten() {
                        Some(on) => sending = on,
                        None => return answer.map(|_| ()),
                    }
                }
            };
            if this.op(&op, work).await.is_some() {
                this.reload_servers().await;
            }
            let _ = this.reload_server(server).await;
        });
    }

    /// The "Choose roles" step of the join is done or skipped (GEL-163). Op
    /// key `role_choice:<server>`.
    pub fn close_role_choice(&self, server: Uuid) {
        let http = self.http().clone();
        self.run(
            format!("role_choice:{server}"),
            async move { http.close_role_choice(server).await },
            move |s, ()| {
                if let Some(entry) = s.servers.iter_mut().find(|v| v.id == server) {
                    entry.role_choice = false;
                }
                if let Some(detail) = s.server_details.get_mut(&server) {
                    detail.server.role_choice = false;
                }
            },
        );
    }

    /// Revokes an invite link in the background (one a dialog made and
    /// nobody got). Op key `revoke:<code>`.
    pub fn revoke_invite(&self, code: &str) {
        let http = self.http().clone();
        let code = code.to_owned();
        self.run(
            format!("revoke:{code}"),
            async move { http.revoke_invite(&code).await },
            |_, ()| {},
        );
    }

    // ------------------------------------------------- account & settings

    /// "Übergeben": `user` becomes the server's owner. The answer (the
    /// caller now a member) goes into the list and the detail in the same
    /// write that settles the op, as the web's `mergeServer`, so the
    /// owner's Gefahrenzone is gone at once; then the detail is read
    /// again. Op key `transfer:<server>`.
    pub fn transfer_server(&self, server: Uuid, user: Uuid) {
        let http = self.http().clone();
        let op = format!("transfer:{server}");
        let epoch = self.write(|s| {
            s.ops.insert(op.clone(), OpState::Pending);
            s.epoch
        });
        let this = self.clone();
        self.spawn(async move {
            match http.transfer_server(server, user).await {
                Ok(view) => {
                    this.write_in(epoch, |s| {
                        s.ops.insert(op, OpState::Done);
                        if let Some(entry) = s.servers.iter_mut().find(|v| v.id == server) {
                            *entry = view.clone();
                        }
                        if let Some(detail) = s.server_details.get_mut(&server) {
                            detail.server = view;
                        }
                    });
                    let _ = this.reload_server(server).await;
                }
                Err(error) => {
                    if this.epoch() == epoch {
                        this.fail_op(&op, error);
                    }
                }
            }
        });
    }

    /// "Beitreten" in Entdecken (`useJoinListing`): the server is in the
    /// list as soon as the op is done (`rememberJoinedServer`), then the
    /// list and the unread counts are read again. Op key
    /// `join_listing:<server>`.
    pub fn join_listing(&self, server: Uuid) {
        let key = format!("join_listing:{server}");
        let epoch = self.write(|s| {
            s.ops.insert(key.clone(), OpState::Pending);
            s.epoch
        });
        let this = self.clone();
        self.spawn(async move {
            let http = this.http().clone();
            match http.join_listing(server).await {
                Ok(joined) => {
                    let kept = this.write_in(epoch, |s| {
                        if s.server(joined.id).is_none() {
                            s.servers.push(joined);
                        }
                        s.ops.insert(key, OpState::Done);
                    });
                    if kept.is_some() {
                        this.sync_topics();
                        this.reload_servers().await;
                        this.reload_unread().await;
                    }
                }
                Err(error) => {
                    if this.epoch() == epoch {
                        this.fail_op(&key, error);
                    }
                }
            }
        });
    }

    // ------------------------------------------------------------- gateway
}

/// A server's new settings, in the list and its detail.
fn apply_server(s: &mut State, id: Uuid, server: Server) {
    if let Some(entry) = s.servers.iter_mut().find(|v| v.id == id) {
        *entry = server.clone();
    }
    if let Some(detail) = s.server_details.get_mut(&id) {
        detail.server = server;
    }
}

/// [`apply_server`] for what a [`ServerPatch`] answers.
fn apply_update(s: &mut State, id: Uuid, answer: UpdatedServer) {
    apply_server(s, id, answer.server);
    if let Some(detail) = s.server_details.get_mut(&id) {
        detail.welcome = answer.welcome;
        detail.rules = answer.rules;
    }
}

/// The user confirmed the content notice of `channel`, or without one that
/// of `server` itself, here or on another device (GEL-264).
pub(super) fn content_acknowledged(s: &mut State, server: Uuid, channel: Option<Uuid>) {
    if let Some(channel) = channel {
        if let Some(detail) = s.server_details.get_mut(&server) {
            detail.channel_notices.retain(|c| *c != channel);
        }
        return;
    }
    if let Some(entry) = s.servers.iter_mut().find(|v| v.id == server) {
        entry.adult_notice = false;
    }
    if let Some(detail) = s.server_details.get_mut(&server) {
        detail.server.adult_notice = false;
    }
}

/// The user accepted the rules of `server`, here or on another device.
pub(super) fn rules_accepted(s: &mut State, server: Uuid) {
    if let Some(entry) = s.servers.iter_mut().find(|v| v.id == server) {
        entry.needs_rules = false;
    }
    if let Some(detail) = s.server_details.get_mut(&server) {
        detail.server.needs_rules = false;
    }
}
