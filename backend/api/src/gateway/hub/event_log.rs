//! The sequenced chat log: seq, epoch and replay list in Redis, written
//! and read in one Lua turn each.

use super::*;
use crate::gateway::protocol::{AUTHOR_ONLY, EventKind};

/// One Redis turn: assign seq, append the replay list, PUBLISH.
/// `ARGV[5]`, when not empty, is the message an edit or delete is about
/// (empty for an event for its author alone, GEL-21): its
/// earlier entries of this epoch take the new body under their own `n`, so no
/// old body stays replayable and the seqs stay contiguous. An edit keeps each
/// entry's kind (a create stays a create a resuming client can insert); a
/// delete turns them all into deletes. They are found in the envelope before
/// `"d":`, whose fields are ids and numbers only, without decoding the event.
/// This reads the whole log (at most `ws_replay` rows) per edit, reactions
/// included.
/// `ARGV[1]` is compact event JSON with the placeholders `"n":0` and
/// `"ep":null`. Seq and epoch are string-substituted — Lua cjson would turn
/// `[]` into `{}` — and only the FIRST match of each is replaced. That is
/// the envelope's own field only while `Event` serializes `n` and `ep`
/// before `d` (today `t,s,c,n,ep,r,i,d`) and `ep` stays `null` when unset
/// (no `skip_serializing_if`); otherwise a delta's own `"n":0` would get
/// the seq. `protocol::tests::event_placeholders_precede_delta` pins this.
const PUBLISH_LUA: &str = r#"
for i=1,5 do
  local expected=({'string','list','none','string','hash'})[i]
  if i~=3 then
    local actual=redis.call('TYPE',KEYS[i]).ok
    if actual~='none' and actual~=expected then return redis.error_reply('wrong realtime key type') end
  end
end
local epoch = redis.call('GET', KEYS[4])
if not epoch then epoch = ARGV[3]; redis.call('SET', KEYS[4], epoch) end
if tonumber(ARGV[4]) > 0 then
  local last = tonumber(redis.call('HGET', KEYS[5], 'r') or '0')
  if last >= tonumber(ARGV[4]) then return {0, redis.call('HGET', KEYS[5], 'raw')} end
end
local n = redis.call('INCR', KEYS[1])
local raw = string.gsub(ARGV[1], '"n":0', '"n":' .. n, 1)
raw = string.gsub(raw, '"ep":null', '"ep":"' .. epoch .. '"', 1)
redis.call('LPUSH', KEYS[2], raw)
redis.call('LTRIM', KEYS[2], 0, tonumber(ARGV[2]))
if ARGV[5] ~= '' then
  local entity = '"i":"' .. ARGV[5] .. '"'
  local same_epoch = '"ep":"' .. epoch .. '"'
  for index, row in ipairs(redis.call('LRANGE', KEYS[2], 1, -1)) do
    local cut = string.find(row, ',"d":', 1, true)
    local head = cut and string.sub(row, 1, cut) or row
    local old = string.match(head, '"n":(%d+)')
    if old and string.find(head, entity, 1, true) and string.find(head, same_epoch, 1, true) then
      local copy = string.gsub(ARGV[1], '"n":0', '"n":' .. old, 1)
      copy = string.gsub(copy, '"ep":null', '"ep":"' .. epoch .. '"', 1)
      local kind = string.match(head, '^{"t":"(%a)"')
      if kind and string.sub(ARGV[1], 1, 9) == '{"t":"e",' then
        copy = '{"t":"' .. kind .. '",' .. string.sub(copy, 10)
      end
      redis.call('LSET', KEYS[2], index, copy)
    end
  end
end
redis.call('PUBLISH', KEYS[3], raw)
if tonumber(ARGV[4]) > 0 then redis.call('HSET', KEYS[5], 'r', ARGV[4], 'raw', raw) end
return {n, raw}
"#;
/// Seq, epoch and the rows a client at `ARGV[2]` of epoch `ARGV[3]` misses,
/// newest first. None for a client without a position, of another epoch or
/// behind what the log still holds: [`plan_catch_up`] needs no rows to tell.
const SNAPSHOT_LUA: &str = r#"
local epoch = redis.call('GET', KEYS[3])
if not epoch then epoch = ARGV[1]; redis.call('SET', KEYS[3], epoch) end
redis.call('SET', KEYS[1], '0', 'NX')
local current = redis.call('GET', KEYS[1])
local held = redis.call('LLEN', KEYS[2])
local missed = 0
if ARGV[2] ~= '' and (ARGV[3] == '' or ARGV[3] == epoch) then
  missed = tonumber(current) - tonumber(ARGV[2])
end
local rows = {}
if missed > 0 and missed <= held then
  rows = redis.call('LRANGE', KEYS[2], 0, missed - 1)
end
return {current, epoch, rows}
"#;

/// The keys and arguments of one [`PUBLISH_LUA`] call, and the event it
/// publishes, without its seq and epoch.
struct Turn {
    keys: [String; 5],
    args: [String; 5],
    placeholder: Event,
}

/// Sequenced chat log (`publish` / `catch_up_epoch`). Messages live in Postgres;
/// this is the replay buffer and the fan-out, not voice and not RTP.
#[derive(Clone)]
pub struct EventLog {
    pub(super) replay: usize,
    pub(super) connections: ConnTable,
}

impl EventLog {
    /// Assign seq, append the replay buffer, PUBLISH — one Lua turn so a
    /// concurrent writer cannot `PUBLISH` 2 before 1.
    pub async fn publish(&self, draft: EventDraft) -> Result<Event, ApiError> {
        self.publish_revision(draft, None).await
    }

    /// [`Self::publish`] for many events of one change, in their order and
    /// many per round trip. Returns the servers whose event failed.
    pub async fn publish_all(&self, drafts: Vec<EventDraft>) -> Vec<(Uuid, ApiError)> {
        self.connections.ensure_subscriber();
        let script = redis::Script::new(PUBLISH_LUA);
        // Every round trip brings the script: Redis forgets it on a restart,
        // and `EVALSHA` in a pipeline cannot load it and try again.
        let mut load = redis::cmd("SCRIPT");
        load.arg("LOAD").arg(PUBLISH_LUA);
        let mut failed = Vec::new();
        let mut commands = Vec::with_capacity(drafts.len());
        for draft in drafts {
            let server_id = draft.server_id;
            match self.turn(draft, None) {
                Ok(turn) => {
                    let mut command = redis::cmd("EVALSHA");
                    command
                        .arg(script.get_hash())
                        .arg(turn.keys.len())
                        .arg(&turn.keys)
                        .arg(&turn.args);
                    commands.push((server_id, command));
                }
                Err(err) => failed.push((server_id, err)),
            }
        }
        failed.extend(self.connections.run_all(Some(load), commands).await);
        failed
    }

    /// The call of [`PUBLISH_LUA`] that publishes `draft`.
    fn turn(&self, draft: EventDraft, revision: Option<i64>) -> Result<Turn, ApiError> {
        let topic = draft.topic();
        let placeholder = Event {
            t: draft.kind,
            s: draft.server_id,
            c: draft.channel_id,
            n: 0,
            ep: None,
            r: revision,
            i: draft.entity_id,
            d: draft.delta.map(std::sync::Arc::new),
        };
        let template = serde_json::to_string(&placeholder)
            .map_err(|err| ApiError::Internal(format!("serialize event: {err}")))?;
        // An event for its author alone (GEL-21) rewrites nothing: the
        // earlier entries hold what everyone else reads, and its own entry
        // is replayed to the author after them.
        let author_only = placeholder
            .d
            .as_ref()
            .is_some_and(|delta| delta.get(AUTHOR_ONLY).is_some());
        let rewrites = match (draft.kind, draft.channel_id, draft.entity_id) {
            (EventKind::E | EventKind::D, Some(_), Some(entity)) if !author_only => {
                entity.to_string()
            }
            _ => String::new(),
        };
        Ok(Turn {
            keys: [
                topic.seq_key(),
                topic.log_key(),
                topic.redis_channel(),
                topic.epoch_key(),
                topic.delivery_key(),
            ],
            args: [
                template,
                (self.replay - 1).to_string(),
                Uuid::new_v4().to_string(),
                revision.unwrap_or(0).to_string(),
                rewrites,
            ],
            placeholder,
        })
    }

    pub(in crate::gateway) async fn publish_revision(
        &self,
        draft: EventDraft,
        revision: Option<i64>,
    ) -> Result<Event, ApiError> {
        self.connections.ensure_subscriber();
        let Turn {
            keys,
            args,
            placeholder,
        } = self.turn(draft, revision)?;
        let (keys, args) = (&keys, &args);
        let (n, raw): (u64, String) = self
            .connections
            .with_conn(|mut conn| async move {
                redis::Script::new(PUBLISH_LUA)
                    .key(keys)
                    .arg(args)
                    .invoke_async(&mut conn)
                    .await
            })
            .await
            .map_err(redis_err)?;

        match serde_json::from_str::<Event>(&raw) {
            Ok(event) => Ok(event),
            Err(_) => Ok(Event { n, ..placeholder }),
        }
    }

    pub async fn current_seq(&self, topic: Topic) -> Result<u64, ApiError> {
        let n: Option<u64> = self
            .connections
            .with_conn(|mut conn| {
                let key = topic.seq_key();
                async move { redis::cmd("GET").arg(key).query_async(&mut conn).await }
            })
            .await
            .map_err(redis_err)?;
        Ok(n.unwrap_or(0))
    }

    pub async fn load_log(&self, topic: Topic) -> Result<Vec<Event>, ApiError> {
        let rows: Vec<String> = self
            .connections
            .with_conn(|mut conn| {
                let key = topic.log_key();
                async move {
                    redis::cmd("LRANGE")
                        .arg(key)
                        .arg(0)
                        .arg(-1)
                        .query_async(&mut conn)
                        .await
                }
            })
            .await
            .map_err(redis_err)?;
        let mut events = Vec::with_capacity(rows.len());
        for raw in rows {
            match serde_json::from_str::<Event>(&raw) {
                Ok(event) => events.push(event),
                Err(err) => warn!(error = %err, "dropping unreadable replay row"),
            }
        }
        Ok(events)
    }

    pub async fn catch_up_epoch(
        &self,
        topic: Topic,
        client_n: Option<u64>,
        client_epoch: Option<Uuid>,
    ) -> Result<(u64, Uuid, CatchUp<Event>), ApiError> {
        let (current, epoch, rows): (u64, String, Vec<String>) = self
            .connections
            .with_conn(|mut conn| async move {
                redis::Script::new(SNAPSHOT_LUA)
                    .key(topic.seq_key())
                    .key(topic.log_key())
                    .key(topic.epoch_key())
                    .arg(Uuid::new_v4().to_string())
                    .arg(client_n.map(|n| n.to_string()).unwrap_or_default())
                    .arg(client_epoch.map(|ep| ep.to_string()).unwrap_or_default())
                    .invoke_async(&mut conn)
                    .await
            })
            .await
            .map_err(redis_err)?;
        let epoch: Uuid = epoch
            .parse()
            .map_err(|_| ApiError::Internal("invalid Redis epoch".into()))?;
        let events: Vec<Event> = rows
            .into_iter()
            .filter_map(|row| serde_json::from_str(&row).ok())
            .filter(|event: &Event| event.ep == Some(epoch) && event.n <= current)
            .collect();
        let plan = if client_epoch.is_some_and(|previous| previous != epoch) {
            CatchUp::Gap
        } else {
            plan_catch_up(client_n, current, &events, |e| e.n)
        };
        Ok((current, epoch, plan))
    }
}
