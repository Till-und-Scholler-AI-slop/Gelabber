use crate::Client;
use crate::http::ApiError;
use crate::models::{Conversation, Server};
use crate::store::{OpState, State, View};
use std::time::{Duration, Instant};
use uuid::Uuid;

/// A server's detail is refetched this long after its last "server detail
/// changed" event (GEL-278).
const DETAIL_DEBOUNCE: Duration = Duration::from_millis(250);
/// The server list and a server's detail are fetched again when shown or
/// focused after this long (the web's `staleTime`): channels, members and
/// permissions change without an event.
const SERVER_STALE: Duration = Duration::from_secs(60);

impl Client {
    /// `GET /api/notice` (GEL-308) into `State::notice`: at the start,
    /// in every recovery after a (re)connect, and on `nt`. A failed read
    /// keeps what was there; an answer older than one already written is
    /// dropped.
    pub(crate) fn load_notice(&self) {
        let http = self.http().clone();
        let epoch = self.epoch();
        let read = self.write(|s| {
            s.notice_reads_sent += 1;
            s.notice_reads_sent
        });
        let this = self.clone();
        self.spawn(async move {
            if let Ok(notice) = http.notice().await {
                this.write_in(epoch, |s| {
                    if read > s.notice_read_written {
                        s.notice_read_written = read;
                        s.notice = notice;
                    }
                });
            }
        });
    }

    /// Refetches the server list (after join/leave elsewhere).
    pub fn refresh_servers(&self) {
        let this = self.clone();
        self.spawn(async move { this.reload_servers().await });
    }

    /// `GET /api/servers` with the read's number, for
    /// [`State::show_servers`]. Reads of the list can overlap (the start,
    /// every connect and every join read it): without the number the
    /// answer to one that left before a join could take the joined server
    /// off the list again (GEL-642).
    pub(super) async fn read_servers(&self) -> Result<(u64, Vec<Server>), ApiError> {
        let read = self.write(|s| {
            s.server_list_reads_sent += 1;
            s.server_list_reads_sent
        });
        Ok((read, self.http().servers().await?))
    }

    /// `GET /api/dms` with the read's number, for [`State::show_dms`]; see
    /// [`Self::read_servers`].
    pub(crate) async fn read_dms(&self) -> Result<(u64, Vec<Conversation>), ApiError> {
        let read = self.write(|s| {
            s.dm_list_reads_sent += 1;
            s.dm_list_reads_sent
        });
        Ok((read, self.http().dms().await?))
    }

    pub(crate) async fn reload_servers(&self) {
        let epoch = self.epoch();
        if let Ok((read, list)) = self.read_servers().await {
            self.write_in(epoch, |s| s.show_servers(read, list));
            self.sync_topics();
        }
    }

    /// Reads a server's detail. Reads of one server can overlap (the
    /// gateway reads every loaded server after it connects, each write
    /// reads its server again): an answer that arrives after the answer of
    /// a read sent later is older than that one and is dropped, so a read
    /// that left before a delete was saved does not bring the deleted row
    /// back (GEL-469).
    pub(crate) async fn reload_server(&self, id: Uuid) -> Result<(), ApiError> {
        let epoch = self.epoch();
        let sent = self.write(|s| {
            s.server_reads_sent += 1;
            s.server_reads_sent
        });
        match self.http().server(id).await {
            Ok(detail) => {
                self.write_in(epoch, |s| {
                    // The server is read again after the last move.
                    if s.list_moves.contains_key(&id) {
                        return;
                    }
                    let written = s.server_read_written.entry(id).or_default();
                    if *written >= sent {
                        return;
                    }
                    *written = sent;
                    if let Some(entry) = s.servers.iter_mut().find(|v| v.id == id) {
                        *entry = detail.server.clone();
                    }
                    s.server_details.insert(id, detail);
                    s.server_fetched.insert(id, Instant::now());
                });
                self.sync_topics();
                Ok(())
            }
            Err(e) if e.is_gone() => {
                self.write_in(epoch, |s| s.forget_server(id));
                self.sync_topics();
                Err(e)
            }
            // Blocked meanwhile: it stays listed, marked, without its detail.
            Err(e) if e.code() == "server_blocked" => {
                self.write_in(epoch, |s| {
                    if let Some(entry) = s.servers.iter_mut().find(|v| v.id == id) {
                        entry.blocked = true;
                    }
                    s.server_details.remove(&id);
                    // Reads sent before must not put the detail back.
                    s.server_read_written.insert(id, s.server_reads_sent);
                });
                self.sync_topics();
                Err(e)
            }
            Err(e) => Err(e),
        }
    }

    /// The "server detail changed" event (`{"k":"a"}`): the caller's
    /// rights, the channels they see, the categories or the server's name
    /// may have changed, so the server's detail and the list are read
    /// again, once [`DETAIL_DEBOUNCE`] passed without another such event
    /// of that server: a burst of edits is one refetch. An open channel
    /// that is gone takes the missing-channel path.
    pub(super) fn schedule_detail_refresh(&self, server: Uuid) {
        let token = {
            let mut refresh = self.inner.detail_refresh.lock();
            refresh.0 += 1;
            let token = refresh.0;
            refresh.1.insert(server, token);
            token
        };
        let weak = self.weak();
        let timer = self.timer();
        self.runtime().spawn(async move {
            // Held until the refetch is counted as busy.
            let _timer = timer;
            tokio::time::sleep(DETAIL_DEBOUNCE).await;
            let Some(client) = Client::from_weak(&weak) else {
                return;
            };
            let newest = {
                let mut refresh = client.inner.detail_refresh.lock();
                let newest = refresh.1.get(&server) == Some(&token);
                if newest {
                    refresh.1.remove(&server);
                }
                newest
            };
            if newest {
                let this = client.clone();
                client.spawn(async move {
                    this.reload_servers().await;
                    let _ = this.reload_server(server).await;
                });
            }
        });
    }

    /// Refetches unread counts and notification levels.
    pub fn refresh_unread(&self) {
        let this = self.clone();
        self.spawn(async move { this.reload_unread().await });
    }

    pub(super) async fn reload_unread(&self) {
        let epoch = self.epoch();
        if let Ok(rows) = self.http().unread().await {
            self.write_in(epoch, |s| {
                s.replace_read_states(rows);
            });
            // The rows say which posts the account follows.
            self.sync_topics();
        }
    }

    // --------------------------------------------------------------- views

    /// Shows a server (the route `/s/{id}`): loads its detail once and
    /// subscribes its topics. Cheap to call every frame. Op `server:<id>`.
    pub fn open_server(&self, id: Uuid) {
        let key = format!("server:{id}");
        let view = View {
            server: Some(id),
            channel: None,
        };
        self.refresh_if_stale(Some(id));
        // A failed load is not retried every frame; `refresh_server` does.
        let needed = self.with_state(|s| {
            s.view != view || (!s.server_details.contains_key(&id) && s.op(&key).is_none())
        });
        if !needed || !self.inner.opening.lock().insert(view) {
            return;
        }
        // The account the view is opened for: a sign-out meanwhile drops it.
        let epoch = self.epoch();
        let this = self.clone();
        self.spawn(async move {
            if !this.change_view(view, epoch) {
                this.inner.opening.lock().remove(&view);
                return;
            }
            // Its overview shows them, read again each time it opens.
            this.load_events(id);
            // Nor when only the view changed: the shell and a page that
            // both open it would take turns forever.
            if !this.with_state(|s| s.server_details.contains_key(&id) || s.op(&key).is_some()) {
                let work = this.reload_server(id);
                this.op_in(epoch, &key, work).await;
            }
            this.inner.opening.lock().remove(&view);
        });
    }

    /// Fetches the list and `server`'s detail again in the background when
    /// they are older than [`SERVER_STALE`]. Cheap to call every frame.
    pub(super) fn refresh_if_stale(&self, server: Option<Uuid>) {
        let stale = |at: Option<&Instant>| at.is_some_and(|t| t.elapsed() >= SERVER_STALE);
        let (list, detail) = self.with_state(|s| {
            (
                stale(s.servers_fetched.as_ref()),
                server.filter(|id| stale(s.server_fetched.get(id))),
            )
        });
        if !list && detail.is_none() {
            return;
        }
        // Once per period, also when it fails.
        self.write(|s| {
            let now = Instant::now();
            if list {
                s.servers_fetched = Some(now);
            }
            if let Some(id) = detail {
                s.server_fetched.insert(id, now);
            }
        });
        let this = self.clone();
        self.spawn(async move {
            if list {
                this.reload_servers().await;
            }
            if let Some(id) = detail {
                let _ = this.reload_server(id).await;
            }
        });
    }

    /// How long until [`Self::refresh_if_stale`] or [`Self::load_server_names`]
    /// may next have something to read: an idle interface draws again then.
    pub fn next_refresh(&self) -> Option<Duration> {
        self.with_state(|s| {
            let fetched = s.servers_fetched.iter().chain(s.server_fetched.values());
            fetched
                .chain(s.server_names_asked.values())
                .map(|at| SERVER_STALE.saturating_sub(at.elapsed()))
                .filter(|left| !left.is_zero())
                .min()
        })
    }

    /// Reads a server's detail without showing the server: the rail names
    /// the channel and the people of a call there (GEL-173). Nothing while
    /// the detail is there or on its way; a read that failed is tried
    /// again after [`SERVER_STALE`]. A detail that old is read again while
    /// its tile is `pointed` at (hovered or focused), as an open server's
    /// is ([`Self::refresh_if_stale`]): no event tells of a new channel in
    /// a server that is not open. A call's marker alone reads it once.
    /// Cheap to call every frame.
    pub fn load_server_names(&self, id: Uuid, pointed: bool) {
        let due = |s: &State| {
            let old = pointed
                && s.server_fetched
                    .get(&id)
                    .is_some_and(|at| at.elapsed() >= SERVER_STALE);
            (old || !s.server_details.contains_key(&id))
                && s.server(id).is_some_and(|server| !server.blocked)
                && !matches!(s.op(&format!("server:{id}")), Some(OpState::Pending))
                && s.server_names_asked
                    .get(&id)
                    .is_none_or(|at| at.elapsed() >= SERVER_STALE)
        };
        // Read first: a write would ask for a repaint on every frame.
        if !self.with_state(due) {
            return;
        }
        let asked = self.write(|s| {
            let asked = due(s);
            if asked {
                s.server_names_asked.insert(id, Instant::now());
            }
            asked
        });
        if !asked {
            return;
        }
        let this = self.clone();
        self.spawn(async move {
            let _ = this.reload_server(id).await;
        });
    }

    /// Reads the names in the calls of all servers, or only where `user`
    /// sits (GEL-241, web `useCallServers`), as [`Self::load_server_names`].
    /// A call in a channel the loaded detail does not list, one made since,
    /// reads that detail again, once per channel. Cheap to call every frame.
    pub fn load_calls(&self, user: Option<Uuid>) {
        for (server, unlisted) in self.with_state(|s| s.servers_in_call(user)) {
            self.load_server_names(server, false);
            let new = |s: &State| unlisted.iter().any(|c| !s.call_channels_asked.contains(c));
            if self.with_state(new) {
                self.write(|s| s.call_channels_asked.extend(unlisted));
                let this = self.clone();
                self.spawn(async move {
                    let _ = this.reload_server(server).await;
                });
            }
        }
    }

    /// Fetches a server's detail again (retry after an error).
    pub fn refresh_server(&self, id: Uuid) {
        let op = self.begin(format!("server:{id}"));
        let this = self.clone();
        self.spawn(async move {
            this.op(&op, this.reload_server(id)).await;
        });
    }
}
