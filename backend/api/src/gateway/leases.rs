//! Expiring per-connection voice seats and their publications. Seat and
//! index expiry use Redis `TIME`, never an API process's clock, and a seat's
//! owner never comes from fields the client signals.
use super::hub::{ConnId, Gateway, VoiceRoster, VoiceSeat, redis_err};
use super::live_preview::preview_key;
use super::protocol::{
    CallEntry, LiveLimit, Moderated, ModeratorFlag, RemovalReason, Roster, ServerFrame, SigEvent,
    TrackKind, VoiceEntry, VoiceStatus,
};
use crate::error::ApiError;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::time::Duration;
use uuid::Uuid;

/// How long a voice seat lives without a refresh.
pub const VOICE_LEASE_MS: u64 = 5000;
/// Most Lives one seat watches at once, the media service's `WATCH_LIMIT`.
pub const WATCH_LIMIT: usize = 64;

#[derive(Clone, Serialize, Deserialize)]
struct SeatRecord {
    id: Uuid,
    u: Uuid,
    s: Uuid,
    c: Uuid,
    m: bool,
    d: bool,
    p: HashSet<TrackKind>,
    /// Owners whose Live this seat watches.
    w: HashSet<Uuid>,
    /// Live since, ms: see [`VoiceSeat::live_since`]. A seat without a Live
    /// has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ls: Option<u64>,
    /// What limits this seat's Live (GEL-226).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    q: Option<LiveLimit>,
    /// Muted by a moderator (GEL-145). A seat from an older API has none.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    sm: bool,
    /// Deafened by a moderator (GEL-145), likewise.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    sd: bool,
}

/// The time a Live starts, in ms since the epoch: later than any this
/// process handed out before, so two Lives that start within one
/// millisecond keep their order.
fn live_start() -> u64 {
    static LAST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let now = u64::try_from(chrono::Utc::now().timestamp_millis()).unwrap_or(0);
    let previous = LAST.update(
        std::sync::atomic::Ordering::Relaxed,
        std::sync::atomic::Ordering::Relaxed,
        |last| now.max(last + 1),
    );
    now.max(previous + 1)
}

/// Lives first, by when they started, then everyone else; ties by user id.
fn live_rank(ls: Option<u64>, live: bool, u: Uuid) -> (bool, Option<u64>, Uuid) {
    (!live, ls, u)
}

/// What a socket found when it sat down in a voice channel.
pub struct VoiceJoin {
    /// The others in the channel and their pubs, as replayed events.
    pub snapshot: Vec<SigEvent>,
    /// The channel held no seat before, none of this user's other sockets
    /// either: a call begins.
    pub opened: bool,
}

/// How many new statuses a voice channel takes per [`STATUS_WINDOW_MS`]
/// (GEL-162).
pub const STATUS_CHANGES: u32 = 5;
const STATUS_WINDOW_MS: u64 = 60_000;

/// What became of a change of a channel's status (GEL-162).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusChange {
    Done,
    /// Not in the channel, nor someone who may clear it from outside.
    Outside,
    /// More than [`STATUS_CHANGES`].
    Limited,
}

/// How many seats the room view has (GEL-205): two rows of twelve. Whoever
/// comes later has none until one is free.
pub const ROOM_SEATS: u8 = 24;
/// How often a person changes their seat per [`SEAT_WINDOW_MS`].
pub const SEAT_CHANGES: u32 = 10;
const SEAT_WINDOW_MS: u64 = 60_000;

/// What became of a move to another seat of the room view (GEL-205).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeatChange {
    Done,
    /// Someone else sits there, or may come back to it.
    Taken,
    /// More than [`SEAT_CHANGES`].
    Limited,
}

/// See [`Gateway::voice_occupied`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Occupied {
    pub seated: bool,
    pub held: bool,
}

pub(super) enum SeatExit {
    Leave,
    Disconnect,
}

// All indexes are leases too. Reads atomically prune expired/missing seats;
// no unbounded counter can survive an API crash or a partial join.

/// The Lua function `occupied` (GEL-162): whether anyone holds a seat in the
/// channel whose index is `room`.
macro_rules! occupied {
    () => {
        r#"
local function occupied(room)
  local now = redis.call('TIME')
  local ms = tonumber(now[1])*1000 + math.floor(tonumber(now[2])/1000)
  for _, key in ipairs(redis.call('ZRANGEBYSCORE', room, '('..ms, '+inf')) do
    if redis.call('EXISTS', key) == 1 then return true end
  end
  return false
end
"#
    };
}

/// The Lua function `people_in`: who is in a channel, and how many. A person
/// counts once, however many seats they hold, and so does a place held for
/// someone (see [`HOLD_PLACE`]).
macro_rules! people_in {
    () => {
        r#"
local now = redis.call('TIME')
local ms = tonumber(now[1])*1000 + math.floor(tonumber(now[2])/1000)
local function people_in(room, held)
  local people = {}
  local count = 0
  local function add(person)
    if not people[person] then people[person] = true; count = count + 1 end
  end
  for _, key in ipairs(redis.call('ZRANGEBYSCORE', room, '('..ms, '+inf')) do
    local raw = redis.call('GET', key)
    if raw then add(cjson.decode(raw).u) end
  end
  for _, person in ipairs(redis.call('ZRANGEBYSCORE', held, '('..ms, '+inf')) do
    add(person)
  end
  return people, count
end
"#
    };
}

/// The Lua function `room_for` (GEL-158): whether `u` fits into a channel
/// that takes `limit` people (0 for no limit). Whoever is counted already
/// fits.
macro_rules! room_for {
    () => {
        r#"
local function room_for(u, limit, room, held)
  if limit == 0 then return true end
  local people, count = people_in(room, held)
  return people[u] or count < limit
end
"#
    };
}

/// The Lua function `taken_places` (GEL-205): which seats of the room view
/// people hold. `places` maps a person to their seat; whoever is gone loses
/// it here.
macro_rules! taken_places {
    () => {
        r#"
local function taken_places(room, held, places)
  local people = people_in(room, held)
  local taken = {}
  local rows = redis.call('HGETALL', places)
  for i = 1, #rows, 2 do
    if people[rows[i]] then taken[tonumber(rows[i+1])] = true
    else redis.call('HDEL', places, rows[i]) end
  end
  return taken
end
"#
    };
}
/// The Lua function `seated` (GEL-288): whether a person holds a seat in the
/// channel whose index is `room`.
macro_rules! seated {
    () => {
        r#"
local function seated(room, person)
  local now = redis.call('TIME')
  local ms = tonumber(now[1])*1000 + math.floor(tonumber(now[2])/1000)
  for _, key in ipairs(redis.call('ZRANGEBYSCORE', room, '('..ms, '+inf')) do
    local raw = redis.call('GET', key)
    if raw and cjson.decode(raw).u == person then return true end
  end
  return false
end
"#
    };
}
const HAS_ROOM: &str = concat!(
    people_in!(),
    room_for!(),
    "return room_for(ARGV[1], tonumber(ARGV[2]), KEYS[1], KEYS[2]) and 1 or 0"
);
// Checks the user limit and takes the seat in one Redis turn: two people
// never take the last place. A new seat (ARGV[5]) in an empty channel begins
// a call (KEYS[5], GEL-162), unless it is taken by someone whose connection
// dropped, whom the channel still holds a place for: their call goes on.
// A new seat also gets the lowest free one of the ARGV[6] in the room view
// (KEYS[6], GEL-205), and so does one without, once there is a free one.
// Someone's first seat starts their time in the channel (KEYS[7], GEL-288).
const WRITE_SEAT: &str = concat!(
    people_in!(),
    room_for!(),
    taken_places!(),
    occupied!(),
    seated!(),
    r#"
if not room_for(ARGV[3], tonumber(ARGV[4]), KEYS[2], KEYS[4]) then return 0 end
if ARGV[5] == '1' and not occupied(KEYS[2]) then
  local held = redis.call('ZSCORE', KEYS[4], ARGV[3])
  if not held or tonumber(held) <= ms then redis.call('DEL', KEYS[5]) end
  redis.call('HSETNX', KEYS[5], 'since', string.format('%.0f', ms))
end
redis.call('PEXPIRE', KEYS[5], tonumber(ARGV[2])*2)
if ARGV[5] == '1' or redis.call('HEXISTS', KEYS[6], ARGV[3]) == 0 then
  local taken = taken_places(KEYS[2], KEYS[4], KEYS[6])
  if redis.call('HEXISTS', KEYS[6], ARGV[3]) == 0 then
    for place = 0, tonumber(ARGV[6]) - 1 do
      if not taken[place] then redis.call('HSET', KEYS[6], ARGV[3], place); break end
    end
  end
end
redis.call('PEXPIRE', KEYS[6], tonumber(ARGV[2])*2)
if ARGV[5] == '1' and not seated(KEYS[2], ARGV[3]) then redis.call('HDEL', KEYS[7], ARGV[3]) end
redis.call('HSETNX', KEYS[7], ARGV[3], string.format('%.0f', ms))
redis.call('PEXPIRE', KEYS[7], tonumber(ARGV[2])*2)
redis.call('ZREM', KEYS[4], ARGV[3])
local expires = ms + tonumber(ARGV[2])
redis.call('SET', KEYS[1], ARGV[1], 'PX', ARGV[2])
for i=2,3 do
  redis.call('ZADD', KEYS[i], expires, KEYS[1])
  redis.call('PEXPIRE', KEYS[i], tonumber(ARGV[2])*2)
end
return 1
"#
);
const READ_SEATS: &str = r#"
local now = redis.call('TIME')
local ms = tonumber(now[1])*1000 + math.floor(tonumber(now[2])/1000)
redis.call('ZREMRANGEBYSCORE', KEYS[1], '-inf', ms)
local rows = {}
for _, key in ipairs(redis.call('ZRANGE', KEYS[1], 0, -1)) do
  local raw = redis.call('GET', key)
  if raw then table.insert(rows, raw) else redis.call('ZREM', KEYS[1], key) end
end
return rows
"#;
// A place in a voice channel (KEYS[1]) that counts as taken by ARGV[1] for
// ARGV[2] ms without a seat (GEL-158): someone whose connection dropped, or
// whom a moderator moves there.
const HOLD_PLACE: &str = r#"
local now = redis.call('TIME')
local ms = tonumber(now[1])*1000 + math.floor(tonumber(now[2])/1000)
redis.call('ZREMRANGEBYSCORE', KEYS[1], '-inf', ms)
redis.call('ZADD', KEYS[1], ms + tonumber(ARGV[2]), ARGV[1])
redis.call('PEXPIRE', KEYS[1], tonumber(ARGV[2])*2)
return 1
"#;
// The last one to leave (ARGV[1]) ends the call (KEYS[4], GEL-162). One that
// only dropped out may come back to it: it runs out with the place held for
// them. Returns how long the person (ARGV[2]) was in the channel (KEYS[5],
// GEL-288), in ms, once this was their last seat there; else 0.
const DROP_SEAT: &str = concat!(
    occupied!(),
    seated!(),
    r#"
redis.call('DEL', KEYS[1])
redis.call('ZREM', KEYS[2], KEYS[1])
redis.call('ZREM', KEYS[3], KEYS[1])
if ARGV[1] == '1' and not occupied(KEYS[2]) then redis.call('DEL', KEYS[4]) end
if seated(KEYS[2], ARGV[2]) then return 0 end
local since = redis.call('HGET', KEYS[5], ARGV[2])
if not since then return 0 end
redis.call('HDEL', KEYS[5], ARGV[2])
local now = redis.call('TIME')
return math.max(tonumber(now[1])*1000 + math.floor(tonumber(now[2])/1000) - tonumber(since), 0)
"#
);
// Whether anyone holds a seat in the channel, and a place without one.
const OCCUPIED: &str = concat!(
    occupied!(),
    r#"
local now = redis.call('TIME')
local ms = tonumber(now[1])*1000 + math.floor(tonumber(now[2])/1000)
return {occupied(KEYS[1]) and 1 or 0, redis.call('ZCOUNT', KEYS[2], '('..ms, '+inf')}
"#
);
// A server's seats with the calls of their channels (GEL-162) and who sits
// where in their room views (GEL-205), from one Redis turn. KEYS[2] and
// KEYS[3] are the prefixes of those keys.
const READ_ROSTER: &str = r#"
local now = redis.call('TIME')
local ms = tonumber(now[1])*1000 + math.floor(tonumber(now[2])/1000)
redis.call('ZREMRANGEBYSCORE', KEYS[1], '-inf', ms)
local rows, calls, places, seen = {}, {}, {}, {}
for _, key in ipairs(redis.call('ZRANGE', KEYS[1], 0, -1)) do
  local raw = redis.call('GET', key)
  if raw then
    table.insert(rows, raw)
    local c = cjson.decode(raw).c
    if not seen[c] then
      seen[c] = true
      local call = redis.call('HMGET', KEYS[2]..c, 'since', 'status')
      if call[1] or call[2] then table.insert(calls, {c, call[1] or '', call[2] or ''}) end
      table.insert(places, {c, redis.call('HGETALL', KEYS[3]..c)})
    end
  else redis.call('ZREM', KEYS[1], key) end
end
return {rows, calls, places}
"#;
// Sets the status (ARGV[2], empty for none) of the call in a channel
// (GEL-162). Whoever sits there (ARGV[1]) may; ARGV[3] is 1 for someone who
// may clear it from outside. At most ARGV[4] new texts in ARGV[5] ms;
// clearing is free, so a status never outlasts the limit. The frame
// (ARGV[7]) goes out in the same turn, so frames keep the changes' order.
const SET_STATUS: &str = r#"
local now = redis.call('TIME')
local ms = tonumber(now[1])*1000 + math.floor(tonumber(now[2])/1000)
local inside = false
for _, key in ipairs(redis.call('ZRANGEBYSCORE', KEYS[1], '('..ms, '+inf')) do
  local raw = redis.call('GET', key)
  if raw and cjson.decode(raw).u == ARGV[1] then inside = true end
end
if not inside and (ARGV[3] ~= '1' or ARGV[2] ~= '') then return 'outside' end
if (redis.call('HGET', KEYS[2], 'status') or '') == ARGV[2] then return 'ok' end
if ARGV[2] == '' then
  redis.call('HDEL', KEYS[2], 'status')
else
  local changes = tonumber(redis.call('GET', KEYS[3]) or '0')
  if changes >= tonumber(ARGV[4]) then return 'limited' end
  redis.call('INCR', KEYS[3])
  if changes == 0 then redis.call('PEXPIRE', KEYS[3], ARGV[5]) end
  redis.call('HSET', KEYS[2], 'status', ARGV[2])
  redis.call('PEXPIRE', KEYS[2], tonumber(ARGV[6])*2)
end
redis.call('PUBLISH', KEYS[4], ARGV[7])
return 'ok'
"#;
// Moves a person (ARGV[1]) to the seat ARGV[2] of the room view (KEYS[3],
// GEL-205) if it is free, at most ARGV[3] times in ARGV[4] ms. The frame
// (ARGV[6]) goes out in the same turn, so everyone hears the moves in order.
const TAKE_PLACE: &str = concat!(
    people_in!(),
    taken_places!(),
    r#"
local taken = taken_places(KEYS[1], KEYS[2], KEYS[3])
if redis.call('HGET', KEYS[3], ARGV[1]) == ARGV[2] then return 'ok' end
if taken[tonumber(ARGV[2])] then return 'taken' end
local changes = tonumber(redis.call('GET', KEYS[4]) or '0')
if changes >= tonumber(ARGV[3]) then return 'limited' end
redis.call('INCR', KEYS[4])
if changes == 0 then redis.call('PEXPIRE', KEYS[4], ARGV[4]) end
redis.call('HSET', KEYS[3], ARGV[1], ARGV[2])
redis.call('PEXPIRE', KEYS[3], tonumber(ARGV[5])*2)
redis.call('PUBLISH', KEYS[5], ARGV[6])
return 'ok'
"#
);
// Read aggregate and publish in one Redis turn. A concurrent tab cannot make
// a delta stale between the aggregate read and Pub/Sub publication. A Live's
// preview image (KEYS[5], GEL-222) goes in the same turn as the Live.
const AGGREGATE_SIGNAL: &str = r#"
local now=redis.call('TIME')
local ms=tonumber(now[1])*1000+math.floor(tonumber(now[2])/1000)
redis.call('ZREMRANGEBYSCORE',KEYS[1],'-inf',ms)
local count=0
local muted=true
local deafened=true
local modmuted=false
local moddeafened=false
local pubs={}
local watch={}
local limit=nil
for _,key in ipairs(redis.call('ZRANGE',KEYS[1],0,-1)) do
  local seat=redis.call('GET',key)
  if seat then
    local row=cjson.decode(seat)
    if row.u==ARGV[1] then
      count=count+1; muted=muted and row.m; deafened=deafened and row.d
      if row.sm==true then modmuted=true end
      if row.sd==true then moddeafened=true end
      for _,kind in ipairs(row.p) do pubs[kind]=true end
      if row.q and limit~='cpu' then limit=row.q end
      if type(row.w)=='table' then for _,owner in ipairs(row.w) do watch[owner]=true end end
    end
  else redis.call('ZREM',KEYS[1],key) end
end
local base='"s":"'..ARGV[2]..'","c":"'..ARGV[3]..'","u":"'..ARGV[1]..'"'
local function send(t,extra) redis.call('PUBLISH',KEYS[2],'{"t":"'..t..'",'..base..(extra or '')..'}') end
local function flags() send('m',',"on":'..tostring(muted)); send('d',',"on":'..tostring(deafened)) end
-- By hand: cjson encodes an empty table as {}, and the set must read [].
local function watches()
  local owners={}
  for owner in pairs(watch) do table.insert(owners,owner) end
  table.sort(owners)
  local list='['
  for i,owner in ipairs(owners) do list=list..(i>1 and ',' or '')..'"'..owner..'"' end
  send('w',',"w":'..list..']')
end
local function limits() send('q',limit and ',"r":"'..limit..'"') end
-- A lost socket may reannounce its Live from another API process. Keep
-- only the pending unpublishes, never a departed seat. Each kind carries
-- the seat id so an older timer cannot end a later reconnect.
local pending=0
local function unpublish(kind)
  if kind=='s' then redis.call('DEL',KEYS[5]) end
  if pubs[kind] then return end
  if kind=='s' or kind=='sa' then
    if ARGV[4]=='detach' then
      redis.call('HSET',KEYS[3],kind,ARGV[7])
      redis.call('PEXPIRE',KEYS[3],tonumber(ARGV[8])*2)
      pending=1
      return
    end
    redis.call('HDEL',KEYS[3],kind)
  end
  send('u',',"k":"'..kind..'"')
end
if ARGV[4]=='j' and count>0 then
  local place=redis.call('HGET',KEYS[4],ARGV[1])
  send('j',',"m":'..tostring(muted)..',"d":'..tostring(deafened)..
    (modmuted and ',"sm":true' or '')..(moddeafened and ',"sd":true' or '')..
    (place and ',"seat":'..place or ''))
elseif ARGV[4]=='m' and count>0 then send('m',',"on":'..tostring(muted))
elseif ARGV[4]=='sm' and count>0 then send('sm',',"on":'..tostring(modmuted))
elseif ARGV[4]=='sd' and count>0 then send('sd',',"on":'..tostring(moddeafened))
elseif (ARGV[4]=='d' or ARGV[4]=='d+') and count>0 then
  send('d',',"on":'..tostring(deafened)); if ARGV[4]=='d+' then send('m',',"on":'..tostring(muted)) end
elseif ARGV[4]=='leave' or ARGV[4]=='detach' then
  if count==0 then redis.call('DEL',KEYS[3],KEYS[5]); send('l') else
    flags()
    for _,kind in ipairs(cjson.decode(ARGV[6])) do unpublish(kind) end
    watches()
  end
elseif ARGV[4]=='expire' and count>0 then
  for _,kind in ipairs({'s','sa'}) do
    if redis.call('HGET',KEYS[3],kind)==ARGV[7] then unpublish(kind) end
  end
elseif ARGV[4]=='u' then
  for _,kind in ipairs(cjson.decode(ARGV[6])) do unpublish(kind) end
elseif ARGV[4]=='p' and pubs[ARGV[5]] then
  if ARGV[5]=='s' or ARGV[5]=='sa' then redis.call('HDEL',KEYS[3],ARGV[5]) end
  -- What a Live of a crashed API left behind is not the new one's.
  if ARGV[5]=='s' then redis.call('DEL',KEYS[5]) end
  send('p',',"k":"'..ARGV[5]..'"')
elseif ARGV[4]=='w' and count>0 then watches()
elseif ARGV[4]=='q' and pubs['s'] then limits()
end
return pending
"#;

// A take-over's stamp (Redis `TIME`, µs) and its notice in one Redis turn:
// the notices go out in the order of their stamps, so the later take-over
// wins on every API process. Digits by hand: Lua prints a large number in
// exponent form.
const TAKE_OVER: &str = r#"
local now=redis.call('TIME')
local n=now[1]..string.format('%06d',tonumber(now[2]))
redis.call('PUBLISH',KEYS[1],'{"op":"vm","s":"'..ARGV[1]..'","c":"'..ARGV[2]..'","n":'..n..'}')
return n
"#;

// Whether the user was idle for ARGV[1] ms, by Redis `TIME`; yes to one
// caller only, for `AFK_CLAIM_MS`. Nothing known of them starts the time.
const CLAIM_AFK_MOVE: &str = r#"
local now=redis.call('TIME')
now=now[1]*1000+math.floor(now[2]/1000)
local active=redis.call('GET',KEYS[1])
if not active then
  redis.call('SET',KEYS[1],string.format('%.0f',now),'PX',ARGV[2])
  return false
end
if now-tonumber(active)<tonumber(ARGV[1]) then return false end
return redis.call('SET',KEYS[2],'1','NX','PX',ARGV[3])
"#;
const NOTE_ACTIVITY: &str = r#"
local now=redis.call('TIME')
redis.call('SET',KEYS[1],string.format('%.0f',now[1]*1000+math.floor(now[2]/1000)),'PX',ARGV[1])
"#;
/// Longer than the longest AFK time, or a user idle that long reads as one
/// nothing is known of.
const ACTIVITY_KEPT_MS: u64 = 2 * 60 * 60 * 1000;
/// Another process's sweep runs into the claim; the next one finds the user
/// in the AFK channel.
const AFK_CLAIM_MS: u64 = 10_000;

/// The earlier of two start times that may be missing.
fn earliest(a: Option<u64>, b: Option<u64>) -> Option<u64> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

/// The limit of someone's Lives together, where both devices have one: the
/// device before the connection, as `AGGREGATE_SIGNAL` counts them.
fn weightier(a: Option<LiveLimit>, b: Option<LiveLimit>) -> Option<LiveLimit> {
    match (a, b) {
        (Some(LiveLimit::Cpu), _) | (_, Some(LiveLimit::Cpu)) => Some(LiveLimit::Cpu),
        (a, b) => a.or(b),
    }
}

fn seat_key(id: Uuid) -> String {
    format!("gb:voice:seat:{id}")
}
pub(super) fn room_key(c: Uuid) -> String {
    format!("gb:voice:channel:{c}")
}
fn held_key(c: Uuid) -> String {
    format!("gb:voice:held:{c}")
}
/// A channel's call (GEL-162), a hash of `since` (ms, Redis `TIME`) and
/// `status`. It lives as long as a seat in the channel is refreshed.
const CALL_PREFIX: &str = "gb:voice:call:";
fn call_key(c: Uuid) -> String {
    format!("{CALL_PREFIX}{c}")
}
/// When the account last had input or spoke, on any device (GEL-198).
fn activity_key(u: Uuid) -> String {
    format!("gb:voice:active:{u}")
}
/// Who sits where in a channel's room view (GEL-205), a hash of the seat by
/// person. A seat there is called a place in this file: a voice seat is one
/// device's lease, and a person's devices share their place.
const PLACES_PREFIX: &str = "gb:voice:places:";
fn places_key(c: Uuid) -> String {
    format!("{PLACES_PREFIX}{c}")
}
/// Since when (ms, Redis `TIME`) each person in a channel is there
/// (GEL-288), a hash by person, whatever number of seats they hold.
fn since_key(c: Uuid) -> String {
    format!("gb:voice:since:{c}")
}
const SERVER_PREFIX: &str = "gb:voice:server:";
fn server_key(s: Uuid) -> String {
    format!("{SERVER_PREFIX}{s}")
}
fn by_person(places: HashMap<String, u8>) -> HashMap<Uuid, u8> {
    places
        .into_iter()
        .filter_map(|(u, place)| Some((u.parse().ok()?, place)))
        .collect()
}
fn decode_seats(rows: Vec<String>) -> Result<Vec<SeatRecord>, ApiError> {
    rows.into_iter()
        .map(|raw| {
            serde_json::from_str(&raw)
                .map_err(|err| ApiError::Internal(format!("voice lease: {err}")))
        })
        .collect()
}
fn encode<T: Serialize>(value: &T) -> Result<String, ApiError> {
    serde_json::to_string(value).map_err(|err| ApiError::Internal(format!("voice state: {err}")))
}

fn shows_picture(pubs: &HashSet<TrackKind>) -> bool {
    pubs.contains(&TrackKind::S) || pubs.contains(&TrackKind::V)
}

impl VoiceRoster {
    pub async fn in_voice(&self, id: ConnId, s: Uuid, c: Uuid) -> bool {
        self.connections
            .inner
            .sockets
            .read()
            .await
            .get(&id)
            .is_some_and(|socket| socket.rooms.get(&c).is_some_and(|seat| seat.server_id == s))
    }
    /// This socket holds a voice seat it can hear in (not deafened): its
    /// user stays online without input (#566). Not in the AFK channel.
    pub async fn listening(&self, id: ConnId) -> bool {
        self.connections
            .inner
            .sockets
            .read()
            .await
            .get(&id)
            .is_some_and(|socket| {
                socket
                    .rooms
                    .values()
                    .any(|seat| !seat.deafened && !seat.afk)
            })
    }
    fn lease_ms(&self) -> u64 {
        self.connections
            .inner
            .voice_lease_ms
            .load(std::sync::atomic::Ordering::Relaxed)
    }
    async fn write_seat(&self, u: Uuid, c: Uuid, seat: &VoiceSeat) -> Result<(), ApiError> {
        self.take_seat(u, c, seat, None, false).await
    }
    /// [`ApiError::ChannelFull`], and no seat, when `limit` other people are
    /// in the channel (GEL-158). `fresh`: the socket sits down, rather than
    /// renewing its seat; in an empty channel a call begins (GEL-162).
    async fn take_seat(
        &self,
        u: Uuid,
        c: Uuid,
        seat: &VoiceSeat,
        limit: Option<i16>,
        fresh: bool,
    ) -> Result<(), ApiError> {
        let raw = encode(&SeatRecord {
            id: seat.id,
            u,
            s: seat.server_id,
            c,
            m: seat.muted,
            d: seat.deafened,
            p: seat.pubs.clone(),
            w: seat.watches.clone(),
            ls: seat.live_since,
            q: seat.limit,
            sm: seat.moderated.muted,
            sd: seat.moderated.deafened,
        })?;
        let lease = self.lease_ms();
        let taken = self
            .connections
            .with_conn(|mut conn| {
                let raw = raw.clone();
                async move {
                    redis::Script::new(WRITE_SEAT)
                        .key(seat_key(seat.id))
                        .key(room_key(c))
                        .key(server_key(seat.server_id))
                        .key(held_key(c))
                        .key(call_key(c))
                        .key(places_key(c))
                        .key(since_key(c))
                        .arg(raw)
                        .arg(lease)
                        .arg(u.to_string())
                        .arg(limit.unwrap_or(0))
                        .arg(i32::from(fresh))
                        .arg(ROOM_SEATS)
                        .invoke_async::<bool>(&mut conn)
                        .await
                }
            })
            .await
            .map_err(redis_err)?;
        if taken {
            Ok(())
        } else {
            Err(ApiError::ChannelFull)
        }
    }
    /// Whether `u` is in channel `c`, or fits in under its user limit.
    pub(super) async fn has_room(&self, u: Uuid, c: Uuid, limit: i16) -> Result<bool, ApiError> {
        self.connections
            .with_conn(|mut conn| async move {
                redis::Script::new(HAS_ROOM)
                    .key(room_key(c))
                    .key(held_key(c))
                    .arg(u.to_string())
                    .arg(limit)
                    .invoke_async::<bool>(&mut conn)
                    .await
            })
            .await
            .map_err(redis_err)
    }
    pub(super) async fn occupied(&self, c: Uuid) -> Result<Occupied, ApiError> {
        let (seated, held): (bool, u32) = self
            .connections
            .with_conn(|mut conn| async move {
                redis::Script::new(OCCUPIED)
                    .key(room_key(c))
                    .key(held_key(c))
                    .invoke_async(&mut conn)
                    .await
            })
            .await
            .map_err(redis_err)?;
        Ok(Occupied {
            seated,
            held: held > 0,
        })
    }
    pub(super) async fn hold_place(&self, u: Uuid, c: Uuid) -> Result<(), ApiError> {
        let lease = self.lease_ms();
        self.connections
            .with_conn(|mut conn| async move {
                redis::Script::new(HOLD_PLACE)
                    .key(held_key(c))
                    .arg(u.to_string())
                    .arg(lease)
                    .invoke_async::<i32>(&mut conn)
                    .await
            })
            .await
            .map_err(redis_err)?;
        Ok(())
    }
    async fn records(&self, key: String) -> Result<Vec<SeatRecord>, ApiError> {
        let rows: Vec<String> = self
            .connections
            .with_conn(|mut conn| {
                let key = key.clone();
                async move {
                    redis::Script::new(READ_SEATS)
                        .key(key)
                        .invoke_async(&mut conn)
                        .await
                }
            })
            .await
            .map_err(redis_err)?;
        decode_seats(rows)
    }
    async fn places(&self, c: Uuid) -> Result<HashMap<Uuid, u8>, ApiError> {
        self.connections
            .with_conn(|mut conn| async move {
                redis::cmd("HGETALL")
                    .arg(places_key(c))
                    .query_async(&mut conn)
                    .await
            })
            .await
            .map(by_person)
            .map_err(redis_err)
    }
    /// Returns true only when a disconnected seat needs a check after
    /// the reconnect grace. Redis also sees publications on other gateways.
    async fn aggregate_signal(
        &self,
        u: Uuid,
        s: Uuid,
        c: Uuid,
        mode: &str,
        kinds: &HashSet<TrackKind>,
        seat_id: Option<Uuid>,
    ) -> Result<bool, ApiError> {
        let lease = self.lease_ms();
        let mode = mode.to_owned();
        let kinds_raw = encode(kinds)?;
        let kind = kinds
            .iter()
            .next()
            .map(|kind| kind.as_str())
            .unwrap_or("")
            .to_owned();
        self.connections
            .with_conn(|mut conn| {
                let (mode, kinds_raw, kind) = (mode.clone(), kinds_raw.clone(), kind.clone());
                async move {
                    redis::Script::new(AGGREGATE_SIGNAL)
                        .key(room_key(c))
                        .key(super::hub::voice_redis_channel(c))
                        .key(format!("gb:voice:pending:{c}:{u}"))
                        .key(places_key(c))
                        .key(preview_key(c, u))
                        .arg(u.to_string())
                        .arg(s.to_string())
                        .arg(c.to_string())
                        .arg(mode)
                        .arg(kind)
                        .arg(kinds_raw)
                        .arg(seat_id.map(|id| id.to_string()).unwrap_or_default())
                        .arg(lease)
                        .invoke_async::<bool>(&mut conn)
                        .await
                }
            })
            .await
            .map_err(redis_err)
    }
    #[allow(clippy::too_many_arguments)]
    pub async fn join_voice(
        &self,
        id: ConnId,
        u: Uuid,
        s: Uuid,
        c: Uuid,
        take_over: bool,
        moderated: Moderated,
        limit: Option<i16>,
    ) -> Result<VoiceJoin, ApiError> {
        let _guard = self.connections.inner.voice_ops.lock().await;
        let (seat, fresh) = {
            let mut sockets = self.connections.inner.sockets.write().await;
            let socket = sockets.get_mut(&id).ok_or(ApiError::Unauthenticated)?;
            let fresh = !socket.rooms.contains_key(&c);
            let seat = socket.rooms.entry(c).or_insert(VoiceSeat {
                id: Uuid::new_v4(),
                server_id: s,
                pubs: HashSet::new(),
                muted: false,
                deafened: false,
                watches: HashSet::new(),
                live_since: None,
                limit: None,
                taken: None,
                moderated,
                afk: false,
            });
            // The join read the stored state: no older than a kept seat's.
            if seat.server_id == s {
                seat.moderated = moderated;
            }
            (seat.clone(), fresh)
        };
        if seat.server_id != s {
            return Err(ApiError::NotFound);
        }
        // Before the old seat goes: a full channel leaves the call as it is.
        // The limit is for a new seat, not for one this socket keeps.
        let limit = limit.filter(|_| fresh);
        if let Err(err) = self.take_seat(u, c, &seat, limit, fresh).await {
            if let Some(socket) = self.connections.inner.sockets.write().await.get_mut(&id) {
                socket.rooms.remove(&c);
            }
            return Err(err);
        }
        let result = async {
            let old: Vec<_> = self
                .connections
                .inner
                .sockets
                .write()
                .await
                .get_mut(&id)
                .map(|socket| socket.rooms.extract_if(|cid, _| *cid != c).collect())
                .unwrap_or_default();
            for (cid, seat) in old {
                self.drop_seat(u, cid, seat, SeatExit::Leave).await?;
            }
            let rows = self.records(room_key(c)).await?;
            // The rows include the seat just written; any other, this
            // user's other sockets too, was there before.
            let opened = fresh && rows.iter().all(|row| row.id == seat.id);
            let places = self.places(c).await?;
            /// One occupant, all of their seats in the room together.
            struct Peer {
                muted: bool,
                deafened: bool,
                moderated: Moderated,
                pubs: HashSet<TrackKind>,
                watches: HashSet<Uuid>,
                live_since: Option<u64>,
                limit: Option<LiveLimit>,
            }
            let mut peers: HashMap<Uuid, Peer> = HashMap::new();
            for row in rows.into_iter().filter(|row| row.u != u) {
                let peer = peers.entry(row.u).or_insert(Peer {
                    muted: true,
                    deafened: true,
                    moderated: Moderated::default(),
                    pubs: HashSet::new(),
                    watches: HashSet::new(),
                    live_since: None,
                    limit: None,
                });
                peer.muted &= row.m;
                peer.deafened &= row.d;
                peer.moderated.muted |= row.sm;
                peer.moderated.deafened |= row.sd;
                peer.pubs.extend(row.p);
                peer.watches.extend(row.w);
                peer.live_since = earliest(peer.live_since, row.ls);
                peer.limit = weightier(peer.limit, row.q);
            }
            // Replayed in the order the Lives started, as they happened.
            let mut peers: Vec<_> = peers.into_iter().collect();
            peers.sort_by_key(|(uid, peer)| {
                live_rank(peer.live_since, peer.pubs.contains(&TrackKind::S), *uid)
            });
            let mut events = Vec::new();
            for (uid, peer) in peers {
                let Peer {
                    muted,
                    deafened,
                    moderated,
                    pubs,
                    watches,
                    limit,
                    ..
                } = peer;
                let mut joined =
                    SigEvent::join_state(s, c, uid, muted, deafened).moderated(moderated);
                joined.seat = places.get(&uid).copied();
                joined.replay = true;
                events.push(joined);
                for kind in pubs {
                    let mut published = SigEvent::published(s, c, uid, kind);
                    published.replay = true;
                    events.push(published);
                }
                if limit.is_some() {
                    let mut limited = SigEvent::limited(s, c, uid, limit);
                    limited.replay = true;
                    events.push(limited);
                }
                // Also an empty set: a rejoin after a reconnect gets the whole room.
                let mut watching = SigEvent::watching(s, c, uid, watches.into_iter().collect());
                watching.replay = true;
                events.push(watching);
            }
            self.aggregate_signal(u, s, c, "j", &HashSet::new(), None)
                .await?;
            // Stamped before `voice_ops` is free: this process's handling of
            // the notice ([`super::hub::ConnTable::voice_moved`]) waits for
            // it and finds this seat the taker.
            if take_over {
                let n = self.take_over(u, s, c).await?;
                if let Some(seat) = self
                    .connections
                    .inner
                    .sockets
                    .write()
                    .await
                    .get_mut(&id)
                    .and_then(|socket| socket.rooms.get_mut(&c))
                {
                    seat.taken = Some(n);
                }
            }
            Ok(VoiceJoin {
                snapshot: events,
                opened,
            })
        }
        .await;
        if result.is_err() {
            if let Some(socket) = self.connections.inner.sockets.write().await.get_mut(&id) {
                socket.rooms.remove(&c);
            }
            let _ = self.drop_seat(u, c, seat, SeatExit::Leave).await;
        }
        result
    }
    /// Publishes the take-over notice to every socket of `u`; returns its
    /// stamp.
    async fn take_over(&self, u: Uuid, s: Uuid, c: Uuid) -> Result<u64, ApiError> {
        self.connections
            .with_conn(|mut conn| async move {
                redis::Script::new(TAKE_OVER)
                    .key(format!("{}{u}", super::hub::USER_PREFIX))
                    .arg(s.to_string())
                    .arg(c.to_string())
                    .invoke_async::<u64>(&mut conn)
                    .await
            })
            .await
            .map_err(redis_err)
    }
    pub async fn leave_voice(
        &self,
        id: ConnId,
        u: Uuid,
        s: Uuid,
        c: Uuid,
    ) -> Result<bool, ApiError> {
        let _guard = self.connections.inner.voice_ops.lock().await;
        let seat = {
            let mut sockets = self.connections.inner.sockets.write().await;
            let Some(socket) = sockets.get_mut(&id) else {
                return Ok(false);
            };
            if !socket.rooms.get(&c).is_some_and(|seat| seat.server_id == s) {
                return Ok(false);
            }
            socket.rooms.remove(&c).expect("checked")
        };
        self.drop_seat(u, c, seat, SeatExit::Leave).await?;
        Ok(true)
    }
    pub(super) async fn drop_seat(
        &self,
        u: Uuid,
        c: Uuid,
        seat: VoiceSeat,
        exit: SeatExit,
    ) -> Result<(), ApiError> {
        // Whoever dropped out finds their place again within a lease.
        if matches!(exit, SeatExit::Disconnect) {
            self.hold_place(u, c).await?;
        }
        let left = i32::from(matches!(exit, SeatExit::Leave));
        let spent = self
            .connections
            .with_conn(|mut conn| async move {
                redis::Script::new(DROP_SEAT)
                    .key(seat_key(seat.id))
                    .key(room_key(c))
                    .key(server_key(seat.server_id))
                    .key(call_key(c))
                    .key(since_key(c))
                    .arg(left)
                    .arg(u.to_string())
                    .invoke_async::<u64>(&mut conn)
                    .await
            })
            .await
            .map_err(redis_err)?;
        let (s, id) = (seat.server_id, seat.id);
        // Only a server's channels have statistics, no conversation.
        if s != c && spent > 0 {
            let week = crate::servers::stats::week_of(chrono::Utc::now());
            self.connections.inner.add_voice_time(c, week, spent);
        }
        if s == c && matches!(exit, SeatExit::Leave) {
            let inner = &self.connections.inner;
            inner
                .calls_left
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .insert(c);
            inner.call_left.notify_one();
        }
        let limited = seat.limit.is_some();
        let mode = match exit {
            SeatExit::Leave => "leave",
            SeatExit::Disconnect => "detach",
        };
        if self
            .aggregate_signal(u, s, c, mode, &seat.pubs, Some(id))
            .await?
        {
            let voice = self.clone();
            let grace = std::time::Duration::from_millis(self.lease_ms());
            tokio::spawn(async move {
                tokio::time::sleep(grace).await;
                if let Err(err) = voice
                    .aggregate_signal(u, s, c, "expire", &HashSet::new(), Some(id))
                    .await
                {
                    tracing::warn!(
                        error = err.code(),
                        "voice unpublish after disconnect failed"
                    );
                }
            });
        }
        if limited {
            self.relay_limit(u, s, c).await?;
        }
        Ok(())
    }
    pub async fn set_voice_mute(
        &self,
        id: ConnId,
        u: Uuid,
        s: Uuid,
        c: Uuid,
        on: bool,
    ) -> Result<bool, ApiError> {
        self.set_flag(id, u, s, c, on, false).await
    }
    pub async fn set_voice_deafen(
        &self,
        id: ConnId,
        u: Uuid,
        s: Uuid,
        c: Uuid,
        on: bool,
    ) -> Result<bool, ApiError> {
        self.set_flag(id, u, s, c, on, true).await
    }
    async fn set_flag(
        &self,
        id: ConnId,
        u: Uuid,
        s: Uuid,
        c: Uuid,
        on: bool,
        deafen: bool,
    ) -> Result<bool, ApiError> {
        let _guard = self.connections.inner.voice_ops.lock().await;
        let seat = {
            let mut sockets = self.connections.inner.sockets.write().await;
            let Some(seat) = sockets
                .get_mut(&id)
                .and_then(|socket| socket.rooms.get_mut(&c))
                .filter(|seat| seat.server_id == s)
            else {
                return Ok(false);
            };
            if deafen {
                seat.deafened = on;
                if on {
                    seat.muted = true;
                }
            } else {
                seat.muted = on;
            }
            seat.clone()
        };
        self.write_seat(u, c, &seat).await?;
        self.aggregate_signal(
            u,
            s,
            c,
            if deafen {
                if on { "d+" } else { "d" }
            } else {
                "m"
            },
            &HashSet::new(),
            None,
        )
        .await?;
        Ok(true)
    }
    /// The connection's seat in room `c` of server `s`.
    async fn seat_of(&self, id: ConnId, s: Uuid, c: Uuid) -> Option<VoiceSeat> {
        let sockets = self.connections.inner.sockets.read().await;
        let seat = sockets.get(&id)?.rooms.get(&c)?;
        (seat.server_id == s).then(|| seat.clone())
    }
    /// `false` when the seat may not change this publication.
    pub async fn set_voice_pub(
        &self,
        id: ConnId,
        u: Uuid,
        s: Uuid,
        c: Uuid,
        kind: TrackKind,
        on: bool,
    ) -> Result<bool, ApiError> {
        let _guard = self.connections.inner.voice_ops.lock().await;
        let Some(mut seat) = self.seat_of(id, s, c).await else {
            return Ok(false);
        };
        let previous = seat.clone();
        if on
            && let Some(parent) = kind.source_parent()
            && !seat.pubs.contains(&parent)
        {
            return Ok(false);
        }
        if on {
            seat.pubs.insert(kind);
        } else {
            seat.pubs.remove(&kind);
            if let Some(audio) = kind.source_audio() {
                seat.pubs.remove(&audio);
            }
        }
        if kind == TrackKind::S {
            seat.limit = None;
        }
        if !seat.pubs.contains(&TrackKind::S) {
            seat.live_since = None;
        } else if seat.live_since.is_none() {
            seat.live_since = Some(live_start());
        }
        self.write_seat(u, c, &seat).await?;
        if let Some(socket) = self.connections.inner.sockets.write().await.get_mut(&id) {
            socket.rooms.insert(c, seat.clone());
        }
        if on {
            if let Err(err) = self
                .aggregate_signal(u, s, c, "p", &HashSet::from([kind]), None)
                .await
            {
                if let Some(socket) = self.connections.inner.sockets.write().await.get_mut(&id) {
                    socket.rooms.insert(c, previous.clone());
                }
                let _ = self.write_seat(u, c, &previous).await;
                return Err(err);
            }
        } else {
            let mut removed = HashSet::from([kind]);
            if let Some(audio) = kind.source_audio()
                && previous.pubs.contains(&audio)
            {
                removed.insert(audio);
            }
            self.aggregate_signal(u, s, c, "u", &removed, None).await?;
            if previous.limit.is_some() && seat.limit.is_none() {
                self.relay_limit(u, s, c).await?;
            }
        }
        Ok(true)
    }
    /// `false` when the connection has no seat in `c` on `s`, or when it
    /// would watch more than [`WATCH_LIMIT`] Lives.
    pub async fn set_voice_watch(
        &self,
        id: ConnId,
        u: Uuid,
        s: Uuid,
        c: Uuid,
        owner: Uuid,
        on: bool,
    ) -> Result<bool, ApiError> {
        let _guard = self.connections.inner.voice_ops.lock().await;
        let Some(mut seat) = self.seat_of(id, s, c).await else {
            return Ok(false);
        };
        // A frame that changes nothing writes and publishes nothing: the set
        // others hold is already current.
        if seat.watches.contains(&owner) == on {
            return Ok(true);
        }
        if on {
            if seat.watches.len() >= WATCH_LIMIT {
                return Ok(false);
            }
            seat.watches.insert(owner);
        } else {
            seat.watches.remove(&owner);
        }
        self.write_seat(u, c, &seat).await?;
        if let Some(socket) = self.connections.inner.sockets.write().await.get_mut(&id) {
            socket.rooms.insert(c, seat);
        }
        self.aggregate_signal(u, s, c, "w", &HashSet::new(), None)
            .await?;
        Ok(true)
    }
    /// What limits the Live of this connection's seat in `c` (GEL-226);
    /// `false` when it has none there.
    pub async fn set_live_limit(
        &self,
        id: ConnId,
        u: Uuid,
        s: Uuid,
        c: Uuid,
        limit: Option<LiveLimit>,
    ) -> Result<bool, ApiError> {
        let _guard = self.connections.inner.voice_ops.lock().await;
        let Some(mut seat) = self.seat_of(id, s, c).await else {
            return Ok(false);
        };
        if !seat.pubs.contains(&TrackKind::S) {
            return Ok(false);
        }
        if seat.limit == limit {
            return Ok(true);
        }
        seat.limit = limit;
        self.write_seat(u, c, &seat).await?;
        if let Some(socket) = self.connections.inner.sockets.write().await.get_mut(&id) {
            socket.rooms.insert(c, seat);
        }
        self.relay_limit(u, s, c).await?;
        Ok(true)
    }
    /// Tells the call what limits the Live of `u` now, where one still runs
    /// on any of their devices.
    async fn relay_limit(&self, u: Uuid, s: Uuid, c: Uuid) -> Result<(), ApiError> {
        self.aggregate_signal(u, s, c, "q", &HashSet::new(), None)
            .await?;
        Ok(())
    }
    pub(super) async fn note_activity(&self, u: Uuid) -> Result<(), ApiError> {
        self.connections
            .with_conn(|mut conn| async move {
                redis::Script::new(NOTE_ACTIVITY)
                    .key(activity_key(u))
                    .arg(ACTIVITY_KEPT_MS)
                    .invoke_async::<()>(&mut conn)
                    .await
            })
            .await
            .map_err(redis_err)
    }
    pub(super) async fn claim_afk_move(
        &self,
        s: Uuid,
        u: Uuid,
        timeout: Duration,
    ) -> Result<bool, ApiError> {
        let timeout = u64::try_from(timeout.as_millis()).unwrap_or(u64::MAX);
        self.connections
            .with_conn(|mut conn| async move {
                redis::Script::new(CLAIM_AFK_MOVE)
                    .key(activity_key(u))
                    .key(format!("gb:voice:afk:{s}:{u}"))
                    .arg(timeout)
                    .arg(ACTIVITY_KEPT_MS)
                    .arg(AFK_CLAIM_MS)
                    .invoke_async::<bool>(&mut conn)
                    .await
            })
            .await
            .map_err(redis_err)
    }
    /// The users of this process's seats outside an AFK channel, by server,
    /// without those who are live or show their camera.
    pub(super) async fn movable_seats(&self) -> HashMap<Uuid, HashSet<Uuid>> {
        let mut movable: HashMap<Uuid, HashSet<Uuid>> = HashMap::new();
        let mut kept = HashSet::new();
        for socket in self.connections.inner.sockets.read().await.values() {
            for seat in socket.rooms.values() {
                if shows_picture(&seat.pubs) {
                    kept.insert((seat.server_id, socket.user_id));
                } else if !seat.afk {
                    movable
                        .entry(seat.server_id)
                        .or_default()
                        .insert(socket.user_id);
                }
            }
        }
        for (s, u) in kept {
            if let Some(users) = movable.get_mut(&s) {
                users.remove(&u);
            }
        }
        movable
    }
    /// Whether `u` is live or shows their camera in server `s`, on any
    /// process.
    pub(super) async fn shows_picture(&self, s: Uuid, u: Uuid) -> Result<bool, ApiError> {
        let rows = self.records(server_key(s)).await?;
        Ok(rows.iter().any(|row| row.u == u && shows_picture(&row.p)))
    }
    /// The channels of server `s` where `u` holds a seat, on any process.
    pub async fn voice_channels_of(&self, s: Uuid, u: Uuid) -> Result<Vec<Uuid>, ApiError> {
        let mut channels: Vec<Uuid> = self
            .records(server_key(s))
            .await?
            .into_iter()
            .filter(|row| row.u == u)
            .map(|row| row.c)
            .collect();
        channels.sort();
        channels.dedup();
        Ok(channels)
    }
    /// A moderator's mute or deafen of `u` in server `s` changed (GEL-145):
    /// this process's seats of `u` there take it, a mute ends their
    /// microphone, and each room hears what changed.
    pub(super) async fn apply_moderation(&self, u: Uuid, s: Uuid, moderated: Moderated) {
        let _guard = self.connections.inner.voice_ops.lock().await;
        let mut seats = Vec::new();
        let mut mics = HashSet::new();
        let mut flags = HashSet::new();
        for socket in self.connections.inner.sockets.write().await.values_mut() {
            if socket.user_id != u {
                continue;
            }
            for (c, seat) in socket.rooms.iter_mut() {
                if seat.server_id != s || seat.moderated == moderated {
                    continue;
                }
                if seat.moderated.muted != moderated.muted {
                    flags.insert((*c, ModeratorFlag::Mute));
                }
                if seat.moderated.deafened != moderated.deafened {
                    flags.insert((*c, ModeratorFlag::Deafen));
                }
                seat.moderated = moderated;
                if moderated.muted && seat.pubs.remove(&TrackKind::A) {
                    mics.insert(*c);
                }
                seats.push((*c, seat.clone()));
            }
        }
        for (c, seat) in seats {
            if let Err(err) = self.write_seat(u, c, &seat).await {
                tracing::warn!(error = err.code(), "moderated voice seat not written");
            }
        }
        let microphone = HashSet::from([TrackKind::A]);
        for c in mics {
            if let Err(err) = self.aggregate_signal(u, s, c, "u", &microphone, None).await {
                tracing::warn!(error = err.code(), "muted microphone not unpublished");
            }
        }
        for (c, flag) in flags {
            let mode = match flag {
                ModeratorFlag::Mute => "sm",
                ModeratorFlag::Deafen => "sd",
            };
            if let Err(err) = self
                .aggregate_signal(u, s, c, mode, &HashSet::new(), None)
                .await
            {
                tracing::warn!(error = err.code(), "moderator voice flag not announced");
            }
        }
    }
    /// A moderator (GEL-145) or the AFK sweep (GEL-198) took `u` out of
    /// channel `c` of server `s`, with `to` into that channel: this
    /// process's seats of `u` there go, and their sockets hear why.
    pub(super) async fn remove_seats(
        &self,
        u: Uuid,
        s: Uuid,
        c: Uuid,
        to: Option<Uuid>,
        r: Option<RemovalReason>,
    ) {
        let _guard = self.connections.inner.voice_ops.lock().await;
        let mut seats = Vec::new();
        for (id, socket) in self.connections.inner.sockets.write().await.iter_mut() {
            if socket.user_id == u && socket.rooms.get(&c).is_some_and(|seat| seat.server_id == s) {
                seats.extend(socket.rooms.remove(&c).map(|seat| (*id, seat)));
            }
        }
        let mut removed = Vec::new();
        for (id, seat) in seats {
            if let Err(err) = self.drop_seat(u, c, seat, SeatExit::Leave).await {
                tracing::warn!(error = err.code(), "voice seat not dropped");
            }
            removed.push(id);
        }
        let sockets = self.connections.inner.sockets.read().await;
        for id in removed {
            if let Some(socket) = sockets.get(&id) {
                socket.send(ServerFrame::VoiceRemoved { s, c, to, r });
            }
        }
    }
    /// Sets or clears the status of the call in channel `c` (GEL-162) for
    /// `u`, who holds a seat there on any process, or with `clears` may take
    /// the status away from outside.
    pub async fn set_voice_status(
        &self,
        u: Uuid,
        s: Uuid,
        c: Uuid,
        text: Option<String>,
        clears: bool,
    ) -> Result<StatusChange, ApiError> {
        let lease = self.lease_ms();
        let frame = encode(&VoiceStatus {
            s,
            c,
            text: text.clone(),
        })?;
        let text = text.unwrap_or_default();
        let change: String = self
            .connections
            .with_conn(|mut conn| {
                let (text, frame) = (text.clone(), frame.clone());
                async move {
                    redis::Script::new(SET_STATUS)
                        .key(room_key(c))
                        .key(call_key(c))
                        .key(format!("gb:voice:status_changes:{c}"))
                        .key(super::hub::voice_status_channel(c))
                        .arg(u.to_string())
                        .arg(text)
                        .arg(i32::from(clears))
                        .arg(STATUS_CHANGES)
                        .arg(STATUS_WINDOW_MS)
                        .arg(lease)
                        .arg(frame)
                        .invoke_async(&mut conn)
                        .await
                }
            })
            .await
            .map_err(redis_err)?;
        Ok(match change.as_str() {
            "outside" => StatusChange::Outside,
            "limited" => StatusChange::Limited,
            _ => StatusChange::Done,
        })
    }
    /// Moves `u`, who is in channel `c`, to the seat `place` of its room view
    /// (GEL-205).
    pub async fn take_place(
        &self,
        u: Uuid,
        s: Uuid,
        c: Uuid,
        place: u8,
    ) -> Result<SeatChange, ApiError> {
        let lease = self.lease_ms();
        let frame = encode(&SigEvent::seated(s, c, u, place))?;
        let change: String = self
            .connections
            .with_conn(|mut conn| {
                let frame = frame.clone();
                async move {
                    redis::Script::new(TAKE_PLACE)
                        .key(room_key(c))
                        .key(held_key(c))
                        .key(places_key(c))
                        .key(format!("gb:voice:place_changes:{u}"))
                        .key(super::hub::voice_redis_channel(c))
                        .arg(u.to_string())
                        .arg(place)
                        .arg(SEAT_CHANGES)
                        .arg(SEAT_WINDOW_MS)
                        .arg(lease)
                        .arg(frame)
                        .invoke_async(&mut conn)
                        .await
                }
            })
            .await
            .map_err(redis_err)?;
        Ok(match change.as_str() {
            "taken" => SeatChange::Taken,
            "limited" => SeatChange::Limited,
            _ => SeatChange::Done,
        })
    }
    pub async fn voice_snapshot(&self, s: Uuid) -> Result<Vec<VoiceEntry>, ApiError> {
        Ok(self.roster(s).await?.seats)
    }
    /// Who sits in the voice channels of server `s`, and their calls.
    pub async fn roster(&self, s: Uuid) -> Result<Roster, ApiError> {
        type Rows = (
            Vec<String>,
            Vec<(String, String, String)>,
            Vec<(String, HashMap<String, u8>)>,
        );
        let (rows, calls, places): Rows = self
            .connections
            .with_conn(|mut conn| async move {
                redis::Script::new(READ_ROSTER)
                    .key(server_key(s))
                    .key(CALL_PREFIX)
                    .key(PLACES_PREFIX)
                    .invoke_async(&mut conn)
                    .await
            })
            .await
            .map_err(redis_err)?;
        let rows = decode_seats(rows)?;
        let mut calls: Vec<CallEntry> = calls
            .into_iter()
            .filter_map(|(c, since, status)| {
                Some(CallEntry {
                    c: c.parse().ok()?,
                    since: since.parse().ok(),
                    status: Some(status).filter(|text| !text.is_empty()),
                })
            })
            .collect();
        calls.sort_by_key(|call| call.c);
        let places: HashMap<Uuid, HashMap<Uuid, u8>> = places
            .into_iter()
            .filter_map(|(c, places)| Some((c.parse().ok()?, by_person(places))))
            .collect();
        // Each person's seats in one channel together.
        let mut groups: HashMap<(Uuid, Uuid), VoiceEntry> = HashMap::new();
        for row in rows {
            let entry = groups.entry((row.u, row.c)).or_insert(VoiceEntry {
                u: row.u,
                c: row.c,
                m: true,
                d: true,
                s: false,
                ls: None,
                v: false,
                sm: false,
                sd: false,
                seat: places.get(&row.c).and_then(|c| c.get(&row.u)).copied(),
            });
            entry.m &= row.m;
            entry.d &= row.d;
            entry.s |= row.p.contains(&TrackKind::S);
            entry.v |= row.p.contains(&TrackKind::V);
            entry.ls = earliest(entry.ls, row.ls);
            entry.sm |= row.sm;
            entry.sd |= row.sd;
        }
        // One row per person: where they are live, else the first channel.
        let rank = |entry: &VoiceEntry| (!entry.s, entry.c);
        let mut users: HashMap<Uuid, VoiceEntry> = HashMap::new();
        for mut entry in groups.into_values() {
            if !entry.s {
                entry.ls = None;
            }
            match users.entry(entry.u) {
                std::collections::hash_map::Entry::Vacant(slot) => {
                    slot.insert(entry);
                }
                std::collections::hash_map::Entry::Occupied(mut slot)
                    if rank(&entry) < rank(slot.get()) =>
                {
                    slot.insert(entry);
                }
                _ => {}
            }
        }
        let mut rows: Vec<_> = users.into_values().collect();
        // Older clients take the Lives' order from the rows.
        rows.sort_by_key(|row| live_rank(row.ls, row.s, row.u));
        Ok(Roster { seats: rows, calls })
    }
    pub async fn refresh(&self, id: ConnId) -> Result<(), ApiError> {
        // Most sockets hold no seat; they skip the process-wide mutex. A join
        // racing this read writes its own seat, and the next tick renews it.
        // Seats are read again under the lock, so a refresh never brings back
        // one that leave or detach removed.
        if self
            .connections
            .inner
            .sockets
            .read()
            .await
            .get(&id)
            .is_none_or(|socket| socket.rooms.is_empty())
        {
            return Ok(());
        }
        let _guard = self.connections.inner.voice_ops.lock().await;
        let Some((u, rooms)) = self
            .connections
            .inner
            .sockets
            .read()
            .await
            .get(&id)
            .map(|socket| (socket.user_id, socket.rooms.clone()))
        else {
            return Ok(());
        };
        for (c, seat) in rooms {
            self.write_seat(u, c, &seat).await?;
        }
        Ok(())
    }
    /// The servers of every `gb:voice:server:*` index (`SCAN`, so Redis is
    /// never blocked). An index may hold only expired seats; its
    /// [`Self::voice_snapshot`] is then empty.
    pub async fn voice_servers(&self) -> Result<Vec<Uuid>, ApiError> {
        let pattern = format!("{SERVER_PREFIX}*");
        let mut servers = HashSet::new();
        let mut cursor: u64 = 0;
        loop {
            let (next, keys): (u64, Vec<String>) = self
                .connections
                .with_conn(|mut conn| {
                    let pattern = pattern.clone();
                    async move {
                        redis::cmd("SCAN")
                            .arg(cursor)
                            .arg("MATCH")
                            .arg(pattern)
                            .arg("COUNT")
                            .arg(500)
                            .query_async(&mut conn)
                            .await
                    }
                })
                .await
                .map_err(redis_err)?;
            servers.extend(
                keys.iter()
                    .filter_map(|key| key.strip_prefix(SERVER_PREFIX)?.parse::<Uuid>().ok()),
            );
            if next == 0 {
                break;
            }
            cursor = next;
        }
        let mut servers: Vec<Uuid> = servers.into_iter().collect();
        servers.sort();
        Ok(servers)
    }
}
impl VoiceRoster {
    /// One roster pass a second for the whole process, not one per socket.
    pub(super) async fn run_rosters(&self) {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(1));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            self.refresh_rosters().await;
        }
    }

    /// Read each watched server's roster once and queue it to every local
    /// socket on that server whose last roster differs. A conversation has
    /// one only while a call runs there (GEL-322) and once after it, to
    /// empty it; its subscribe already sent the empty one. Frames are
    /// authorized again at dequeue like every other scoped frame. A server whose read fails
    /// keeps its last roster until the next pass.
    pub async fn refresh_rosters(&self) {
        use futures_util::StreamExt;
        let calls = self
            .connections
            .inner
            .calls
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        let wants = |socket: &super::hub::Socket, s: &Uuid| {
            !socket.dms.contains(s)
                || calls.contains(s)
                || (socket.voice_rosters.get(s)).is_some_and(|roster| !roster.seats.is_empty())
        };
        let servers: HashSet<Uuid> = self
            .connections
            .inner
            .sockets
            .read()
            .await
            .values()
            .flat_map(|socket| socket.servers.iter().filter(|s| wants(socket, s)).copied())
            .collect();
        if servers.is_empty() {
            return;
        }
        let snapshots: Vec<(Uuid, Roster)> = futures_util::stream::iter(servers)
            .map(|server| async move {
                let snapshot =
                    tokio::time::timeout(std::time::Duration::from_secs(1), self.roster(server))
                        .await;
                match snapshot {
                    Ok(Ok(snapshot)) => Some((server, snapshot)),
                    Ok(Err(err)) => {
                        tracing::debug!(error = err.code(), %server, "voice roster not read");
                        None
                    }
                    Err(_) => {
                        tracing::debug!(%server, "voice roster read timed out");
                        None
                    }
                }
            })
            .buffer_unordered(16)
            .filter_map(std::future::ready)
            .collect()
            .await;
        let mut sockets = self.connections.inner.sockets.write().await;
        for socket in sockets.values_mut() {
            for (server, snapshot) in &snapshots {
                if socket.servers.contains(server)
                    && wants(socket, server)
                    && socket.voice_rosters.get(server) != Some(snapshot)
                {
                    socket.voice_rosters.insert(*server, snapshot.clone());
                    socket.send(ServerFrame::voice_snap(*server, snapshot.clone()));
                }
            }
        }
    }
}
impl Gateway {
    /// Renew this socket's voice seats. Rosters go out from the process-wide
    /// pass ([`VoiceRoster::refresh_rosters`]).
    pub async fn refresh_voice(&self, id: ConnId) -> Result<(), ApiError> {
        self.voice.refresh(id).await
    }

    pub async fn refresh_rosters(&self) {
        self.voice.refresh_rosters().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use tokio::sync::mpsc;

    /// How long a call may take that must not wait on a lock the test
    /// holds: one that waits never ends, so this only has to outlast Redis.
    const NOT_WAITING: Duration = Duration::from_secs(5);

    fn gateway() -> Gateway {
        Gateway::new(
            redis::Client::open(std::env::var("REDIS_URL").unwrap()).unwrap(),
            8,
            Duration::from_secs(10),
        )
    }
    async fn socket(g: &Gateway, u: Uuid) -> (ConnId, mpsc::Receiver<ServerFrame>) {
        // Initial subscriber readiness emits resync; this fixture attaches only
        // after that handshake, like the API integration fixtures do.
        g.wait_ready(Duration::from_secs(2)).await.unwrap();
        let (tx, rx) = mpsc::channel(128);
        let (id, _) = g.attach_session(u, Uuid::new_v4().to_string(), tx).await;
        (id, rx)
    }
    /// The next frame for a socket, within 5 s.
    async fn roster(rx: &mut mpsc::Receiver<ServerFrame>) -> ServerFrame {
        tokio::time::timeout(Duration::from_secs(5), rx.recv())
            .await
            .expect("a roster frame within 5 s")
            .expect("socket channel open")
    }
    /// The next voice roster for a socket, past live voice events and
    /// resyncs. Every test gateway reads all Pub/Sub traffic of the shared
    /// Redis, and Redis drops a subscriber that falls behind; its reconnect
    /// resyncs every socket (GEL-597).
    async fn next_roster(rx: &mut mpsc::Receiver<ServerFrame>) -> Vec<VoiceEntry> {
        loop {
            if let ServerFrame::Sig {
                snap: Some(rows), ..
            } = roster(rx).await
            {
                return rows;
            }
        }
    }
    /// Until no seat in channel `c` is left, within `wait`: their lease ran
    /// out.
    async fn until_no_seat_in(g: &Gateway, c: Uuid, wait: Duration) {
        tokio::time::timeout(wait, async {
            while !g.voice.records(room_key(c)).await.unwrap().is_empty() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("the seat's lease runs out");
    }
    async fn redis() -> redis::aio::MultiplexedConnection {
        redis::Client::open(std::env::var("REDIS_URL").unwrap())
            .unwrap()
            .get_multiplexed_async_connection()
            .await
            .unwrap()
    }
    async fn corrupt_aggregate(c: Uuid) -> String {
        let key = seat_key(Uuid::new_v4());
        // WRITE_SEAT can still update both indexes, but AGGREGATE_SIGNAL fails
        // decoding this other seat after the requested seat has been written.
        redis::pipe()
            .atomic()
            .cmd("SET")
            .arg(&key)
            .arg("invalid JSON")
            .arg("PX")
            .arg(VOICE_LEASE_MS)
            .ignore()
            .cmd("ZADD")
            .arg(room_key(c))
            .arg("+inf")
            .arg(&key)
            .ignore()
            .query_async::<()>(&mut redis().await)
            .await
            .unwrap();
        key
    }
    async fn assert_seat_restored(g: &Gateway, id: ConnId, u: Uuid, c: Uuid, expected: &VoiceSeat) {
        let seat = g.connections.inner.sockets.read().await[&id].rooms[&c].clone();
        assert_eq!(seat.id, expected.id);
        assert_eq!(seat.server_id, expected.server_id);
        assert_eq!(seat.muted, expected.muted);
        assert_eq!(seat.deafened, expected.deafened);
        assert_eq!(seat.pubs, expected.pubs);
        let raw: String = redis::cmd("GET")
            .arg(seat_key(expected.id))
            .query_async(&mut redis().await)
            .await
            .unwrap();
        let record: SeatRecord = serde_json::from_str(&raw).unwrap();
        assert_eq!(record.id, expected.id);
        assert_eq!((record.u, record.s, record.c), (u, expected.server_id, c));
        assert_eq!((record.m, record.d), (expected.muted, expected.deafened));
        assert_eq!(record.p, expected.pubs);
    }

    /// A seat keeps the user online while they can hear it (#566).
    #[tokio::test]
    async fn listening_follows_seat_and_deafen() {
        let g = gateway();
        let (u, s, c) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let (id, _rx) = socket(&g, u).await;
        assert!(!g.listening(id).await, "no seat");
        g.join_voice(id, u, s, c).await.unwrap();
        assert!(g.listening(id).await);
        g.set_voice_mute(id, u, s, c, true).await.unwrap();
        assert!(g.listening(id).await, "muted still hears");
        g.set_voice_deafen(id, u, s, c, true).await.unwrap();
        assert!(!g.listening(id).await, "deafened");
        g.set_voice_deafen(id, u, s, c, false).await.unwrap();
        assert!(g.listening(id).await);
        g.leave_voice(id, u, s, c).await.unwrap();
        assert!(!g.listening(id).await, "left");
        g.detach(id).await;
    }

    #[tokio::test]
    async fn failed_screen_start_restores_previous_seat() {
        let g = gateway();
        let (u, s, c) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let (id, _rx) = socket(&g, u).await;
        g.join_voice(id, u, s, c).await.unwrap();
        g.set_voice_deafen(id, u, s, c, true).await.unwrap();
        g.set_voice_pub(id, u, s, c, TrackKind::V, true)
            .await
            .unwrap();
        let previous = g.connections.inner.sockets.read().await[&id].rooms[&c].clone();
        let corrupt = corrupt_aggregate(c).await;
        let error = g
            .set_voice_pub(id, u, s, c, TrackKind::S, true)
            .await
            .unwrap_err();
        assert!(
            matches!(error, ApiError::Internal(ref message) if message.contains("Expected value"))
        );
        assert_seat_restored(&g, id, u, c, &previous).await;
        redis::cmd("DEL")
            .arg(corrupt)
            .query_async::<i32>(&mut redis().await)
            .await
            .unwrap();
        assert!(!g.voice_snapshot(s).await.unwrap()[0].s);
        assert!(
            g.set_voice_pub(id, u, s, c, TrackKind::S, true)
                .await
                .unwrap()
        );
        g.detach(id).await;
    }

    #[tokio::test]
    async fn partial_join_failure_is_not_renewed_and_all_indexes_are_bounded() {
        let g = gateway().with_voice_lease(Duration::from_millis(300));
        let (u, s, c) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let (id, _rx) = socket(&g, u).await;
        // Redis script writes the seat then fails on a corrupt server index.
        redis::cmd("SET")
            .arg(server_key(s))
            .arg("wrong type")
            .arg("PX")
            .arg(1000)
            .query_async::<()>(&mut redis().await)
            .await
            .unwrap();
        assert!(g.join_voice(id, u, s, c).await.is_err());
        assert!(!g.in_voice(id, s, c).await);
        // The seat the script wrote before it failed runs out with its lease,
        // the corrupt index after its second.
        until_no_seat_in(&g, c, Duration::from_secs(5)).await;
        tokio::time::timeout(Duration::from_secs(5), async {
            while redis::cmd("EXISTS")
                .arg(server_key(s))
                .query_async::<bool>(&mut redis().await)
                .await
                .unwrap()
            {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("the corrupt index runs out");
        g.refresh_voice(id).await.unwrap();
        assert!(g.voice_snapshot(s).await.unwrap().is_empty());
        assert!(g.voice.records(room_key(c)).await.unwrap().is_empty());
        g.detach(id).await;
    }

    #[tokio::test]
    async fn passive_watcher_gets_replacement_roster_after_crash_lease_expires() {
        // Long enough for the watcher's first roster to see the seat on a
        // busy machine, and short enough to tell from the default 5 s one.
        let a = gateway().with_voice_lease(Duration::from_secs(2));
        let b = gateway();
        let (u, s, c) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let (id, _rx) = socket(&a, u).await;
        // Watching before the seat is taken, so only the roster pass runs
        // within its lease. The empty roster comes first: here, or from the
        // process's own pass once a second.
        let (watcher, mut rx) = socket(&b, Uuid::new_v4()).await;
        b.watch_server(watcher, s).await;
        b.refresh_rosters().await;
        assert!(next_roster(&mut rx).await.is_empty());
        a.join_voice(id, u, s, c).await.unwrap();
        // The seat runs out on this lease, read on Redis's clock: a test
        // process that a loaded machine stalls cannot time it (GEL-597).
        let seat = a.connections.inner.sockets.read().await[&id].rooms[&c].id;
        let left: i64 = a
            .with_redis(|mut conn| async move {
                redis::cmd("PTTL")
                    .arg(seat_key(seat))
                    .query_async(&mut conn)
                    .await
            })
            .await
            .unwrap();
        assert!((1..=2000).contains(&left), "{left} ms left on the seat");
        b.refresh_rosters().await;
        let seen: Vec<_> = next_roster(&mut rx).await.iter().map(|row| row.u).collect();
        assert_eq!(seen, vec![u]);
        // Only bounds a hang: the lease above is already proven.
        until_no_seat_in(&b, c, Duration::from_secs(10)).await;
        b.refresh_rosters().await;
        assert!(next_roster(&mut rx).await.is_empty());
        a.detach(id).await;
        b.detach(watcher).await;
    }

    #[tokio::test]
    async fn refresh_without_a_seat_does_not_wait_on_voice_ops() {
        let g = gateway();
        let (u, s) = (Uuid::new_v4(), Uuid::new_v4());
        let (id, mut rx) = socket(&g, u).await;
        g.watch_server(id, s).await;
        // Held for the rest of the test: a call that waits on it never
        // ends, so the deadline only has to outlast one that does not.
        let busy = g.connections.inner.voice_ops.lock().await;
        assert!(matches!(
            tokio::time::timeout(NOT_WAITING, g.refresh_voice(id)).await,
            Ok(Ok(()))
        ));
        // The roster pass does not wait on it either, and still reaches a
        // socket without a seat.
        assert!(
            tokio::time::timeout(NOT_WAITING, g.refresh_rosters())
                .await
                .is_ok()
        );
        assert!(
            matches!(rx.try_recv(), Ok(ServerFrame::Sig { s: got, snap: Some(rows), .. }) if got == s && rows.is_empty())
        );
        drop(busy);
        g.detach(id).await;
    }

    #[tokio::test]
    async fn roster_refresh_skips_dms_and_marks_who_is_live() {
        let g = gateway();
        let (s, dm) = (Uuid::new_v4(), Uuid::new_v4());
        let (a, b, c1, c2) = (
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
        );
        let (sa, _ra) = socket(&g, a).await;
        let (sb, _rb) = socket(&g, b).await;
        g.join_voice(sa, a, s, c1).await.unwrap();
        g.join_voice(sb, b, s, c2).await.unwrap();
        assert!(
            g.set_voice_pub(sa, a, s, c1, TrackKind::S, true)
                .await
                .unwrap()
        );
        // A seat under the DM id's server key: without the skip, the watcher
        // would get a roster for the DM.
        let other = Uuid::new_v4();
        let (sd, _rd) = socket(&g, other).await;
        g.join_voice(sd, other, dm, Uuid::new_v4()).await.unwrap();
        assert_eq!(g.voice_snapshot(dm).await.unwrap().len(), 1);

        let (watcher, mut rx) = socket(&g, Uuid::new_v4()).await;
        g.mark_dm(watcher, dm).await;
        g.watch_server(watcher, dm).await;
        g.watch_server(watcher, s).await;
        g.refresh_rosters().await;
        let mut snaps = HashMap::new();
        while let Ok(frame) = rx.try_recv() {
            // Pub/Sub join and publish frames carry no snapshot.
            if let ServerFrame::Sig {
                s,
                snap: Some(rows),
                ..
            } = frame
            {
                snaps.insert(s, rows);
            }
        }
        assert_eq!(snaps.keys().collect::<Vec<_>>(), vec![&s]);
        let live: HashMap<Uuid, bool> = snaps[&s].iter().map(|row| (row.u, row.s)).collect();
        assert_eq!(live, HashMap::from([(a, true), (b, false)]));
        for id in [sa, sb, sd, watcher] {
            g.detach(id).await;
        }
    }

    /// One pass reads the roster once for every socket on the server and
    /// sends each socket only what changed for it.
    #[tokio::test]
    async fn roster_pass_reaches_every_watcher_once_per_change() {
        let g = gateway();
        let (s, c) = (Uuid::new_v4(), Uuid::new_v4());
        let (first, mut rx1) = socket(&g, Uuid::new_v4()).await;
        let (second, mut rx2) = socket(&g, Uuid::new_v4()).await;
        for id in [first, second] {
            g.watch_server(id, s).await;
        }
        let snaps = |rx: &mut mpsc::Receiver<ServerFrame>| {
            let mut rows = Vec::new();
            while let Ok(frame) = rx.try_recv() {
                if let ServerFrame::Sig {
                    s: got,
                    snap: Some(snap),
                    ..
                } = frame
                {
                    assert_eq!(got, s);
                    rows.push(snap.len());
                }
            }
            rows
        };
        g.refresh_rosters().await;
        g.refresh_rosters().await;
        assert_eq!(snaps(&mut rx1), vec![0]);
        assert_eq!(snaps(&mut rx2), vec![0]);
        let u = Uuid::new_v4();
        let (member, _rx) = socket(&g, u).await;
        g.join_voice(member, u, s, c).await.unwrap();
        g.refresh_rosters().await;
        g.refresh_rosters().await;
        assert_eq!(snaps(&mut rx1), vec![1]);
        assert_eq!(snaps(&mut rx2), vec![1]);
        for id in [first, second, member] {
            g.detach(id).await;
        }
    }

    #[tokio::test]
    async fn screen_audio_is_same_seat_and_ends_with_its_screen_without_clearing_microphone() {
        let g = gateway();
        let (u, s, c) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let (owner, _rx) = socket(&g, u).await;
        let (other_tab, _rx) = socket(&g, u).await;
        for id in [owner, other_tab] {
            g.join_voice(id, u, s, c).await.unwrap();
        }
        for (id, kind, on, ok) in [
            (owner, TrackKind::A, true, true),
            (owner, TrackKind::S, true, true),
            // Screen sound belongs to the seat that shares the screen.
            (other_tab, TrackKind::Sa, true, false),
            (owner, TrackKind::Sa, true, true),
            (owner, TrackKind::S, false, true),
        ] {
            assert_eq!(
                g.set_voice_pub(id, u, s, c, kind, on).await.unwrap(),
                ok,
                "{kind:?} {on}"
            );
        }
        let seat = g.connections.inner.sockets.read().await[&owner].rooms[&c].clone();
        assert_eq!(seat.pubs, HashSet::from([TrackKind::A]));
        g.detach(owner).await;
        g.detach(other_tab).await;
    }

    /// Everything a join replays to the newcomer is marked as replay, the
    /// occupants' publications too: clients announce none of it.
    #[tokio::test]
    async fn join_marks_every_replayed_event() {
        let g = gateway();
        let (a, b, s, c) = (
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
        );
        let (sa, _ra) = socket(&g, a).await;
        let (sb, _rb) = socket(&g, b).await;
        g.join_voice(sa, a, s, c).await.unwrap();
        assert!(
            g.set_voice_pub(sa, a, s, c, TrackKind::S, true)
                .await
                .unwrap()
        );
        let replayed = g.join_voice(sb, b, s, c).await.unwrap().snapshot;
        let kinds: Vec<_> = replayed.iter().map(|event| event.t).collect();
        assert_eq!(
            kinds,
            [
                super::super::protocol::SigKind::J,
                super::super::protocol::SigKind::P,
                super::super::protocol::SigKind::W
            ]
        );
        assert!(replayed.iter().all(|event| event.replay));
        for id in [sa, sb] {
            g.detach(id).await;
        }
    }

    #[tokio::test]
    async fn late_seat_cleanup_cannot_delete_rejoin_generation() {
        let g = gateway();
        let (u, s, c) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let (id, _rx) = socket(&g, u).await;
        g.join_voice(id, u, s, c).await.unwrap();
        let old = g.connections.inner.sockets.read().await[&id].rooms[&c].clone();
        g.leave_voice(id, u, s, c).await.unwrap();
        g.join_voice(id, u, s, c).await.unwrap();
        let new = g.connections.inner.sockets.read().await[&id].rooms[&c].clone();
        assert_ne!(old.id, new.id);
        g.voice.drop_seat(u, c, old, SeatExit::Leave).await.unwrap();
        assert_eq!(g.voice_snapshot(s).await.unwrap().len(), 1);
        g.detach(id).await;
    }

    /// Only a seat in an empty room opens it: not a second socket of the
    /// same user, nor a join again on the same socket (#616).
    #[tokio::test]
    async fn a_join_opens_only_an_empty_room() {
        let g = gateway();
        let (u, other, s, c) = (
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
        );
        let (phone, _rp) = socket(&g, u).await;
        let (laptop, _rl) = socket(&g, u).await;
        let (peer, _ro) = socket(&g, other).await;
        assert!(g.join_voice(phone, u, s, c).await.unwrap().opened);
        let second = g.join_voice(laptop, u, s, c).await.unwrap();
        assert!(!second.opened);
        assert!(second.snapshot.is_empty(), "the own seats are no peers");
        assert!(!g.join_voice(phone, u, s, c).await.unwrap().opened);
        assert!(!g.join_voice(peer, other, s, c).await.unwrap().opened);
        for id in [phone, laptop, peer] {
            g.leave_voice(id, if id == peer { other } else { u }, s, c)
                .await
                .unwrap();
        }
        assert!(g.join_voice(laptop, u, s, c).await.unwrap().opened);
        for id in [phone, laptop, peer] {
            g.detach(id).await;
        }
    }

    #[tokio::test]
    async fn screen_shows_in_the_snapshot_while_it_is_shared() {
        let g = gateway();
        let (u, s, c) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let (id, _rx) = socket(&g, u).await;
        g.join_voice(id, u, s, c).await.unwrap();
        for kind in [TrackKind::S, TrackKind::S, TrackKind::Sa] {
            assert!(g.set_voice_pub(id, u, s, c, kind, true).await.unwrap());
        }
        assert!(g.voice_snapshot(s).await.unwrap()[0].s);
        assert!(
            g.set_voice_pub(id, u, s, c, TrackKind::S, false)
                .await
                .unwrap()
        );
        assert!(!g.voice_snapshot(s).await.unwrap()[0].s);
        assert!(
            g.set_voice_pub(id, u, s, c, TrackKind::S, true)
                .await
                .unwrap()
        );
        assert!(g.voice_snapshot(s).await.unwrap()[0].s);
        g.detach(id).await;
    }

    /// GEL-109: Lives stand in the order they started, not by user id, in
    /// the snapshot and in what a join replays; the start time is kept
    /// while the screen stays and goes with it.
    #[tokio::test]
    async fn lives_keep_their_start_order() {
        let g = gateway();
        let (s, c) = (Uuid::new_v4(), Uuid::new_v4());
        // The first to go live has the higher user id.
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        let (first, second) = if a > b { (a, b) } else { (b, a) };
        let (one, _rx1) = socket(&g, first).await;
        let (two, _rx2) = socket(&g, second).await;
        let (quiet_user, joiner_user) = (Uuid::new_v4(), Uuid::new_v4());
        let (quiet, _rx3) = socket(&g, quiet_user).await;
        for (id, u) in [(quiet, quiet_user), (one, first), (two, second)] {
            g.join_voice(id, u, s, c).await.unwrap();
        }
        assert!(
            g.set_voice_pub(one, first, s, c, TrackKind::S, true)
                .await
                .unwrap()
        );
        assert!(
            g.set_voice_pub(two, second, s, c, TrackKind::S, true)
                .await
                .unwrap()
        );
        // Screen sound changes nothing about when the Live began.
        assert!(
            g.set_voice_pub(one, first, s, c, TrackKind::Sa, true)
                .await
                .unwrap()
        );

        let rows = g.voice_snapshot(s).await.unwrap();
        let order: Vec<_> = rows.iter().map(|row| row.u).collect();
        assert_eq!(
            order,
            vec![first, second, quiet_user],
            "Lives first, in start order"
        );
        assert!(rows[0].ls.unwrap() < rows[1].ls.unwrap());
        assert_eq!(rows[2].ls, None, "no Live, no start time");
        let wire = serde_json::to_value(&rows[0]).unwrap();
        assert_eq!(wire["ls"], serde_json::json!(rows[0].ls.unwrap()));

        let (joiner, _rx4) = socket(&g, joiner_user).await;
        let join = g.join_voice(joiner, joiner_user, s, c).await.unwrap();
        let replayed: Vec<_> = join
            .snapshot
            .iter()
            .filter(|event| event.k == Some(TrackKind::S))
            .map(|event| event.u)
            .collect();
        assert_eq!(replayed, vec![first, second]);

        // Ending the Live and starting again puts it behind the other one.
        assert!(
            g.set_voice_pub(one, first, s, c, TrackKind::S, false)
                .await
                .unwrap()
        );
        let rows = g.voice_snapshot(s).await.unwrap();
        let first_row = rows.iter().find(|row| row.u == first).unwrap();
        assert_eq!((first_row.s, first_row.ls), (false, None));
        assert!(
            g.set_voice_pub(one, first, s, c, TrackKind::S, true)
                .await
                .unwrap()
        );
        let order: Vec<_> = g
            .voice_snapshot(s)
            .await
            .unwrap()
            .iter()
            .filter(|row| row.s)
            .map(|row| row.u)
            .collect();
        assert_eq!(order, vec![second, first]);
        for id in [one, two, quiet, joiner] {
            g.detach(id).await;
        }
    }

    use super::super::protocol::SigKind;

    /// The next sig frame about `u` on this socket, skipping others.
    async fn next_about(rx: &mut mpsc::Receiver<ServerFrame>, u: Uuid) -> ServerFrame {
        loop {
            let frame = tokio::time::timeout(Duration::from_secs(3), rx.recv())
                .await
                .expect("a sig frame")
                .expect("socket open");
            if matches!(&frame, ServerFrame::Sig { u: Some(who), .. } if *who == u) {
                return frame;
            }
        }
    }

    /// The next watch set published for `u`.
    async fn next_watch(rx: &mut mpsc::Receiver<ServerFrame>, u: Uuid) -> Vec<Uuid> {
        loop {
            if let ServerFrame::Sig {
                t: SigKind::W,
                w: Some(set),
                ..
            } = next_about(rx, u).await
            {
                return set;
            }
        }
    }

    fn sorted(mut ids: Vec<Uuid>) -> Vec<Uuid> {
        ids.sort();
        ids
    }

    #[tokio::test]
    async fn watch_writes_the_seat_publishes_the_set_and_stops_at_the_limit() {
        let g = gateway();
        let (u, s, c) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let (id, mut rx) = socket(&g, u).await;
        // No seat yet: nothing to watch from.
        assert!(
            !g.set_voice_watch(id, u, s, c, Uuid::new_v4(), true)
                .await
                .unwrap()
        );
        g.join_voice(id, u, s, c).await.unwrap();
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        assert!(g.set_voice_watch(id, u, s, c, a, true).await.unwrap());
        assert_eq!(next_watch(&mut rx, u).await, vec![a]);
        assert!(g.set_voice_watch(id, u, s, c, b, true).await.unwrap());
        assert_eq!(next_watch(&mut rx, u).await, sorted(vec![a, b]));
        let rows = g.voice.records(room_key(c)).await.unwrap();
        assert_eq!(rows[0].w, HashSet::from([a, b]));
        // Another server's id for the same room is no seat either.
        assert!(
            !g.set_voice_watch(id, u, Uuid::new_v4(), c, a, true)
                .await
                .unwrap()
        );
        // Frames that change nothing still succeed but publish nothing.
        assert!(g.set_voice_watch(id, u, s, c, a, true).await.unwrap());
        assert!(
            g.set_voice_watch(id, u, s, c, Uuid::new_v4(), false)
                .await
                .unwrap()
        );
        assert!(g.set_voice_watch(id, u, s, c, a, false).await.unwrap());
        assert_eq!(next_watch(&mut rx, u).await, vec![b]);
        for _ in 1..WATCH_LIMIT {
            assert!(
                g.set_voice_watch(id, u, s, c, Uuid::new_v4(), true)
                    .await
                    .unwrap()
            );
        }
        let full = g.connections.inner.sockets.read().await[&id].rooms[&c]
            .watches
            .clone();
        assert_eq!(full.len(), WATCH_LIMIT);
        // The 65th owner is refused; one already watched still is fine.
        assert!(
            !g.set_voice_watch(id, u, s, c, Uuid::new_v4(), true)
                .await
                .unwrap()
        );
        assert!(g.set_voice_watch(id, u, s, c, b, true).await.unwrap());
        assert_eq!(
            g.connections.inner.sockets.read().await[&id].rooms[&c].watches,
            full
        );
        g.detach(id).await;
    }

    /// A seat is in a room of one server. The same room named with another
    /// server's id is no seat to publish from or to limit.
    #[tokio::test]
    async fn another_servers_id_is_no_seat_to_publish_from() {
        let g = gateway();
        let (u, s, c, other) = (
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
        );
        let (id, _rx) = socket(&g, u).await;
        g.join_voice(id, u, s, c).await.unwrap();
        for (server, seated) in [(other, false), (s, true)] {
            let live = g.set_voice_pub(id, u, server, c, TrackKind::S, true).await;
            assert_eq!(live.unwrap(), seated);
        }
        for (server, seated) in [(other, false), (s, true)] {
            let limited = g
                .set_live_limit(id, u, server, c, Some(LiveLimit::Bw))
                .await;
            assert_eq!(limited.unwrap(), seated);
        }
        g.detach(id).await;
    }

    #[tokio::test]
    async fn two_tabs_watch_as_one_and_only_the_last_leave_drops_the_set() {
        let g = gateway();
        let (u, s, c) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let owner = Uuid::new_v4();
        let (first, _r1) = socket(&g, u).await;
        let (second, _r2) = socket(&g, u).await;
        let other = Uuid::new_v4();
        let (peer, mut rx) = socket(&g, other).await;
        for id in [first, second] {
            g.join_voice(id, u, s, c).await.unwrap();
        }
        g.join_voice(peer, other, s, c).await.unwrap();
        for id in [first, second] {
            assert!(g.set_voice_watch(id, u, s, c, owner, true).await.unwrap());
            assert_eq!(next_watch(&mut rx, u).await, vec![owner]);
        }
        // The other tab still watches.
        assert!(
            g.set_voice_watch(first, u, s, c, owner, false)
                .await
                .unwrap()
        );
        assert_eq!(next_watch(&mut rx, u).await, vec![owner]);
        // Leaving one seat republishes the set from the seat that stays.
        assert!(g.leave_voice(second, u, s, c).await.unwrap());
        assert_eq!(next_watch(&mut rx, u).await, Vec::<Uuid>::new());
        // Leaving the last one sends only `l`.
        assert!(g.leave_voice(first, u, s, c).await.unwrap());
        let ServerFrame::Sig { t, .. } = next_about(&mut rx, u).await else {
            unreachable!()
        };
        assert_eq!(t, SigKind::L);
        // A seat taken after the leave: its announcement reaches the peer
        // after anything the leave published, so nothing about `u` may
        // come before it.
        let newcomer = Uuid::new_v4();
        let (marker, _rm) = socket(&g, newcomer).await;
        g.join_voice(marker, newcomer, s, c).await.unwrap();
        loop {
            let frame = roster(&mut rx).await;
            match &frame {
                ServerFrame::Sig { u: Some(who), .. } if *who == newcomer => break,
                ServerFrame::Sig { u: Some(who), .. } => {
                    assert_ne!(*who, u, "more about {u} after its `l`: {frame:?}")
                }
                _ => {}
            }
        }
        for id in [first, second, peer, marker] {
            g.detach(id).await;
        }
    }

    #[tokio::test]
    async fn join_replays_one_watch_set_per_peer_even_an_empty_one() {
        let g = gateway();
        let (s, c) = (Uuid::new_v4(), Uuid::new_v4());
        let (a, b, newcomer) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let (sa, _ra) = socket(&g, a).await;
        let (sb, _rb) = socket(&g, b).await;
        let (sn, _rn) = socket(&g, newcomer).await;
        g.join_voice(sa, a, s, c).await.unwrap();
        g.join_voice(sb, b, s, c).await.unwrap();
        assert!(
            g.set_voice_pub(sa, a, s, c, TrackKind::S, true)
                .await
                .unwrap()
        );
        assert!(g.set_voice_watch(sb, b, s, c, a, true).await.unwrap());
        let replayed = g.join_voice(sn, newcomer, s, c).await.unwrap().snapshot;
        assert!(replayed.iter().all(|event| event.replay));
        let watches: HashMap<Uuid, Vec<Uuid>> = replayed
            .iter()
            .filter(|event| event.t == SigKind::W)
            .map(|event| (event.u, event.w.clone().unwrap()))
            .collect();
        assert_eq!(watches, HashMap::from([(a, vec![]), (b, vec![a])]));
        assert_eq!(
            replayed
                .iter()
                .filter(|event| event.t == SigKind::W)
                .count(),
            2
        );
        // Each peer's set follows its own j and p.
        for peer in [a, b] {
            let kinds: Vec<_> = replayed
                .iter()
                .filter(|event| event.u == peer)
                .map(|event| event.t)
                .collect();
            assert_eq!(kinds.first(), Some(&SigKind::J));
            assert_eq!(kinds.last(), Some(&SigKind::W));
        }
        for id in [sa, sb, sn] {
            g.detach(id).await;
        }
    }
}
