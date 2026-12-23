//! What a server plans (GEL-280): its events, read when its overview opens
//! and while it shows on every change of the server, and the account's
//! changes to them.

use std::future::Future;

use uuid::Uuid;

use crate::Client;
use crate::http::ApiError;
use crate::models::{EventFrame, EventKind, EventPlan, ServerEvent};
use crate::store::State;

/// The op key of [`Client::save_event`] and [`Client::cancel_event`]; the
/// dialog shows how it ended.
pub const SAVE_EVENT: &str = "event_save";

impl Client {
    /// Reads the server's events. Op key `events:{server}`.
    pub fn load_events(&self, server: Uuid) {
        let read = self.write(|s| {
            s.event_reads_sent += 1;
            s.event_reads_sent
        });
        let http = self.http().clone();
        self.run(
            format!("events:{server}"),
            async move { http.server_events(server).await },
            move |s, events| s.show_events(read, server, events),
        );
    }

    /// Creates an event, or with `event` changes that one.
    pub fn save_event(&self, server: Uuid, event: Option<Uuid>, plan: EventPlan) {
        let http = self.http().clone();
        let work = async move {
            match event {
                Some(event) => http.update_event(event, &plan).await,
                None => http.create_event(server, &plan).await,
            }
        };
        self.change_events(server, SAVE_EVENT.into(), work, State::settle_event);
    }

    pub fn cancel_event(&self, server: Uuid, event: Uuid) {
        let http = self.http().clone();
        let work = async move { http.cancel_event(event).await };
        self.change_events(server, SAVE_EVENT.into(), work, move |s, ()| {
            if let Some(events) = s.events.get_mut(&server) {
                events.retain(|known| known.id != event);
            }
        });
    }

    /// Marks the account as going or not, shown at once. Op key
    /// `event_going:{event}`.
    pub fn set_going(&self, server: Uuid, event: Uuid, going: bool) {
        self.write(|s| {
            // A read on its way does not know the mark yet.
            s.event_read_written = s.event_reads_sent;
            let known = s.events.get_mut(&server).into_iter().flatten();
            for known in known.filter(|known| known.id == event && known.going != going) {
                known.going = going;
                known.going_count = if going {
                    known.going_count + 1
                } else {
                    known.going_count.saturating_sub(1)
                };
            }
        });
        let http = self.http().clone();
        let work = async move { http.set_going(event, going).await };
        let key = format!("event_going:{event}");
        self.change_events(server, key, work, State::settle_event);
    }

    /// Runs a change as the operation `key`, then reads the events again:
    /// what shows after a failure may be what was wrong.
    fn change_events<T: Send + 'static>(
        &self,
        server: Uuid,
        key: String,
        work: impl Future<Output = Result<T, ApiError>> + Send + 'static,
        apply: impl FnOnce(&mut State, T) + Send + 'static,
    ) {
        let pending = self.begin(key);
        let this = self.clone();
        self.spawn(async move {
            if let Some(answer) = this.op(&pending, work).await {
                this.write_in(pending.epoch, |s| {
                    // Reads sent before the answer do not know the change.
                    s.event_read_written = s.event_reads_sent;
                    apply(s, answer);
                });
            }
            if this.epoch() == pending.epoch {
                this.load_events(server);
            }
        });
    }

    /// Reads the events on screen again when `event` may have changed them:
    /// they did, or roles and channels, which decide who sees one.
    pub(super) fn events_event(&self, event: &EventFrame) {
        if event.t == EventKind::E
            && event.c.is_none()
            && event.kind() != Some("m")
            && self.with_state(State::overview_shown) == Some(event.s)
        {
            self.load_events(event.s);
        }
    }
}

impl State {
    /// The server whose overview is on screen.
    pub(crate) fn overview_shown(&self) -> Option<Uuid> {
        self.view.server.filter(|_| self.view.channel.is_none())
    }

    fn show_events(&mut self, read: u64, server: Uuid, events: Option<Vec<ServerEvent>>) {
        if read <= self.event_read_written {
            return;
        }
        self.event_read_written = read;
        match events {
            Some(events) => self.events.insert(server, events),
            None => self.events.remove(&server),
        };
    }

    /// The event as the server answered to a change.
    fn settle_event(&mut self, event: ServerEvent) {
        let events = self.events.entry(event.server_id).or_default();
        events.retain(|known| known.id != event.id);
        events.push(event);
        events.sort_by_key(|known| (known.starts_at, known.id));
    }
}
