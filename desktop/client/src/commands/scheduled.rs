//! Scheduled messages (GEL-96): the account's list, read again on every
//! `sc` frame, scheduling what the composer holds, and the changes to one
//! message of the list.

use uuid::Uuid;

use crate::Client;
use crate::http::ApiError;
use crate::models::{NewScheduled, ReplyTo, Scheduled, ScheduledList, Timestamp};
use crate::store::{
    Notice, OpState, OutgoingFile, PendingMessage, SendError, SendStage, SendStatus, State,
};

/// What [`Client::change_scheduled`] does to a scheduled message.
#[derive(Clone, Debug, PartialEq)]
pub enum ScheduledChange {
    Text(String),
    /// Another time; a failed message waits again.
    Time(Timestamp),
    Delete,
    SendNow,
}

impl Client {
    /// `GET /api/me/scheduled`. Op key `scheduled`.
    pub fn load_scheduled(&self) {
        let this = self.clone();
        self.run(
            "scheduled",
            async move { this.read_scheduled().await },
            |s, (read, list)| s.show_scheduled(read, list),
        );
    }

    /// The list with the read's number, for [`State::show_scheduled`].
    async fn read_scheduled(&self) -> Result<(u64, ScheduledList), ApiError> {
        let read = self.write(|s| {
            s.scheduled_reads_sent += 1;
            s.scheduled_reads_sent
        });
        Ok((read, self.http().scheduled().await?))
    }

    /// Uploads the files, then schedules the message for `at`. While it
    /// runs, and after it failed, `State::scheduling` has it by its
    /// conversation; op key `schedule:{channel}`. Nothing while another one
    /// of the conversation is on its way.
    pub fn schedule_message(
        &self,
        channel: Uuid,
        text: &str,
        files: Vec<OutgoingFile>,
        reply: Option<ReplyTo>,
        at: Timestamp,
    ) {
        let key = format!("schedule:{channel}");
        let pending = PendingMessage {
            reply,
            stage: if files.is_empty() {
                SendStage::Bind
            } else {
                SendStage::Presign
            },
            files,
            ..PendingMessage::new(channel, text.to_owned(), self.http().server_now())
        };
        let epoch = self.write(|s| {
            let running = |p: &PendingMessage| p.status == SendStatus::Sending;
            if s.scheduling.get(&channel).is_some_and(running) {
                return None;
            }
            s.scheduling.insert(channel, pending.clone());
            s.ops.insert(key.clone(), OpState::Pending);
            Some(s.epoch)
        });
        let Some(epoch) = epoch else { return };
        self.stop_typing();
        let this = self.clone();
        self.spawn(async move {
            let Some(result) = this.put_scheduled(epoch, &pending, at).await else {
                return;
            };
            let nonce = pending.nonce;
            this.write_in(epoch, |s| match result {
                Ok(saved) => {
                    s.scheduling.remove(&channel);
                    s.ops.insert(key, OpState::Done);
                    s.settle_scheduled(saved.id, Some(saved));
                }
                Err((stage, error)) => {
                    if let Some(row) = s.sending_mut(channel, nonce) {
                        row.stage = stage;
                        row.status = SendStatus::Failed(SendError::Request {
                            error: error.clone(),
                            at: chrono::Utc::now(),
                        });
                    }
                    s.ops.insert(key, OpState::Failed(error));
                }
            });
            // Also after a failure: its answer may be all that got lost.
            this.load_scheduled();
        });
    }

    /// `None` when it was stopped, or the account left.
    async fn put_scheduled(
        &self,
        epoch: u64,
        pending: &PendingMessage,
        at: Timestamp,
    ) -> Option<Result<Scheduled, (SendStage, ApiError)>> {
        let (channel, nonce) = (pending.channel_id, pending.nonce);
        let ids = match self.uploads_of(epoch, pending).await? {
            Ok(ids) => ids,
            Err(failure) => return Some(Err(failure)),
        };
        self.update_pending(epoch, channel, nonce, |p| p.stage = SendStage::Bind)?;
        let body = NewScheduled {
            channel_id: channel,
            send_at: at,
            message: pending.body(ids),
        };
        let saved = self.http().schedule_message(&body).await;
        Some(saved.map_err(|e| (SendStage::Bind, e)))
    }

    /// "Abbrechen" while the files of a message to schedule go up: nothing
    /// of it is scheduled. Not once its files have arrived.
    pub fn stop_scheduling(&self, channel: Uuid) {
        let nonce = self.write(|s| {
            let row = s.scheduling.get_mut(&channel).filter(|p| p.uploading())?;
            row.status = SendStatus::Failed(SendError::Stopped);
            let nonce = row.nonce;
            s.ops.remove(&format!("schedule:{channel}"));
            Some(nonce)
        });
        if let Some(nonce) = nonce {
            self.wake_upload(nonce);
        }
    }

    /// Changes, sends or deletes the scheduled message `id`. Op key
    /// `scheduled:{id}`; the list is read again either way. One that is
    /// gone was sent or deleted meanwhile, which a notice says.
    pub fn change_scheduled(&self, id: Uuid, change: ScheduledChange) {
        let key = format!("scheduled:{id}");
        let epoch = self.write(|s| {
            s.ops.insert(key.clone(), OpState::Pending);
            s.epoch
        });
        let this = self.clone();
        self.spawn(async move {
            match this.put_change(id, change).await {
                Ok(saved) => {
                    this.write_in(epoch, |s| {
                        s.ops.insert(key, OpState::Done);
                        s.settle_scheduled(id, saved);
                    });
                    this.load_scheduled();
                }
                Err(error) if error.code() == "not_found" => {
                    let list = this.read_scheduled().await;
                    let gone = this.write_in(epoch, |s| {
                        if let Ok((read, list)) = list {
                            s.show_scheduled(read, list);
                        }
                        let listed = |l: &ScheduledList| l.get(id).is_some();
                        // Still there: no access to its conversation.
                        let gone = !s.scheduled.as_ref().is_some_and(listed);
                        if gone {
                            s.ops.remove(&key);
                        } else {
                            s.ops.insert(key, OpState::Failed(error));
                        }
                        gone
                    });
                    if gone == Some(true) {
                        this.notify(Notice::Info(
                            gelabber_i18n::chat::schedule_gone().to_owned(),
                        ));
                    }
                }
                Err(error) => {
                    this.write_in(epoch, |s| s.ops.insert(key, OpState::Failed(error)));
                    this.load_scheduled();
                }
            }
        });
    }

    /// The message as it is now; `None` once it left the list.
    async fn put_change(
        &self,
        id: Uuid,
        change: ScheduledChange,
    ) -> Result<Option<Scheduled>, ApiError> {
        let http = self.http();
        match change {
            ScheduledChange::Text(text) => {
                http.edit_scheduled(id, Some(&text), None).await.map(Some)
            }
            ScheduledChange::Time(at) => http.edit_scheduled(id, None, Some(at)).await.map(Some),
            ScheduledChange::Delete => http.delete_scheduled(id).await.map(|()| None),
            // The message itself comes as any other does, in its frame.
            ScheduledChange::SendNow => {
                let sent = http.send_scheduled(id).await?;
                self.say_dropped(&sent.dropped_mentions);
                Ok(None)
            }
        }
    }
}

impl State {
    /// The answer to read number `read`, unless a later one or a change
    /// here was written meanwhile.
    fn show_scheduled(&mut self, read: u64, list: ScheduledList) {
        if read > self.scheduled_read_written {
            self.scheduled_read_written = read;
            self.scheduled = Some(list);
        }
    }

    /// What the server answered to a change of `id`, before the list is
    /// read again: reads sent before do not know it.
    fn settle_scheduled(&mut self, id: Uuid, saved: Option<Scheduled>) {
        self.scheduled_read_written = self.scheduled_reads_sent;
        if let Some(list) = &mut self.scheduled {
            list.messages.retain(|m| m.id != id);
            list.messages.extend(saved);
            list.messages.sort_by_key(|m| m.send_at);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{ScheduledFailure, ScheduledTarget};
    use serde_json::{Value, json};

    fn row(id: u128, more: Value) -> Value {
        let mut row = json!({
            "id": Uuid::from_u128(id), "channel_id": Uuid::from_u128(5),
            "target": {"kind": "dm", "peer": null}, "content": "Hallo", "attachments": [],
            "reply_to": null, "send_at": "2026-12-20T08:00:00Z",
            "created_at": "2026-12-19T08:00:00Z", "failure": null,
        });
        for (key, value) in more.as_object().unwrap() {
            row[key] = value.clone();
        }
        row
    }

    fn list(rows: Value) -> ScheduledList {
        serde_json::from_value(json!({"messages": rows, "max": 25})).unwrap()
    }

    /// A newer server's kinds cost neither their message nor the others.
    #[test]
    fn an_unknown_failure_or_target_keeps_its_message() {
        let list = list(json!([
            row(1, json!({"failure": "mailbox_full"})),
            row(2, json!({"target": {"kind": "thread", "name": "x"}})),
            row(
                3,
                json!({
                    "failure": "no_access",
                    "target": {"kind": "channel", "server_id": null,
                               "server_name": "Wohnzimmer", "channel_name": "allgemein"},
                })
            ),
        ]));
        let [failed, target, known] = &list.messages[..] else {
            panic!("{list:?}");
        };
        assert_eq!(failed.failure, Some(ScheduledFailure::Rejected));
        assert_eq!(target.target, ScheduledTarget::Unknown);
        assert_eq!(known.failure, Some(ScheduledFailure::NoAccess));
        assert!(matches!(
            &known.target,
            ScheduledTarget::Channel {
                server_id: None,
                ..
            }
        ));
        assert_eq!(list.counts(Uuid::from_u128(5)), (1, 2));
    }

    /// A group's target keeps its name, and one without a name reads as a
    /// group, not as a kind this client does not know (GEL-311).
    #[test]
    fn a_group_target_reads_with_and_without_a_name() {
        let list = list(json!([
            row(
                1,
                json!({"target": {"kind": "group", "name": "Wanderfreunde"}})
            ),
            row(2, json!({"target": {"kind": "group"}})),
        ]));
        let [named, unnamed] = &list.messages[..] else {
            panic!("{list:?}");
        };
        assert_eq!(
            named.target,
            ScheduledTarget::Group {
                name: Some("Wanderfreunde".into())
            }
        );
        assert_eq!(unnamed.target, ScheduledTarget::Group { name: None });
    }

    /// The list's answer from before a deletion comes after it: the deleted
    /// message stays away.
    #[test]
    fn an_older_read_does_not_bring_a_deleted_message_back() {
        let mut state = State::default();
        let all = || list(json!([row(1, json!({})), row(2, json!({}))]));
        state.scheduled_reads_sent = 2;
        state.show_scheduled(1, all());
        state.settle_scheduled(Uuid::from_u128(1), None);
        state.show_scheduled(2, all());
        assert_eq!(state.scheduled.unwrap().messages.len(), 1);
    }
}
