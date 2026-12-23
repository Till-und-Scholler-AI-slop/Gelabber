// Puts the read state of the parity fixture back to the reference: Lena has
// read allgemein and the polls in Spieleabend and nothing else, so spiele,
// musik and the DM stay unread.
// Opening a channel marks it read, so both shot tools call this before every
// scene; otherwise each run would change what the next one sees. Themes
// (say.mjs theme), servers' accent colours (say.mjs accent), notification settings, the servers' own emoji (say.mjs
// emoji), its bots (say.mjs bot), the language (a scene's `locale`) and Google sign-in (say.mjs oidc-*)
// go back to the seeded ones too, Lena's and Kai's signed-in devices to the reference's fixed ones, and no
// fixture account has a data export (say.mjs export), a friend (say.mjs
// friends), a look of its own for its card (say.mjs profile) or badges by age
// and as operator (say.mjs badges); every presence mode is automatic again
// (call.mjs away, dnd), nobody has a folder on the rail (say.mjs folder), and
// no server has an event (say.mjs event).
// Feedback goes back to the seeded entries and threads: anything a scene
// added is deleted, and Tom's reply is unread again. The seeded running
// poll has its time again, and the forum's posts are as old as ever.
// Wohnzimmer's statistics (GEL-288) are twelve made-up weeks, whatever the
// scenes before did.
// Run in web/: node scripts/parity/reset.mjs
// GELABBER_PARITY_PSQL is the psql command line (default: the gnative-pg
// container of the local stack).
/* global process, URL */
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { join } from "node:path";

const here = new URL(".", import.meta.url).pathname;
const fixture = JSON.parse(readFileSync(join(here, "fixture.json"), "utf8"));
const psql = (process.env.GELABBER_PARITY_PSQL ??
  "docker exec -i gnative-pg psql -q -U gelabber -d gelabber -v ON_ERROR_STOP=1").split(" ");
const uuid = (v) => {
  if (!/^[0-9a-f-]{36}$/.test(v)) throw new Error(`not a uuid: ${v}`);
  return `'${v}'`;
};
const lena = uuid(fixture.users.lena.id);
const mira = uuid(fixture.users.mira.id);
const tom = uuid(fixture.users.tom.id);
const kai = uuid(fixture.users.kai.id);
const jonas = uuid(fixture.users.jonas.id);
const allgemein = uuid(fixture.servers.home.channels.allgemein);
const musik = uuid(fixture.servers.home.channels.musik);
const spiele = uuid(fixture.servers.home.channels.spiele);
const sofa = uuid(fixture.servers.home.channels.Sofa);
const kino = uuid(fixture.servers.home.channels.Kino);
const home = uuid(fixture.servers.home.id);
const polls = uuid(fixture.servers.evening.polls);
const poll = uuid(fixture.servers.evening.poll);
const posts = fixture.servers.evening.posts;
const gallery = fixture.servers.evening.gallery;
const forumPosts = [...Object.values(posts), ...Object.values(gallery)].map(uuid).join(", ");
const people = Object.values(fixture.users)
  .map((u) => uuid(u.id))
  .join(", ");
// The document of the seeded accounts: "Gelabber Dunkel", no own themes.
const seededTheme = `'{"active": "dark", "version": 1, "revision": 1, "customThemes": []}'::jsonb`;
const sql = `
update account_themes set revision = 1, document = ${seededTheme}, updated_at = now()
where user_id in (${people})
  and (document->>'active' <> 'dark' or document->'customThemes' <> '[]'::jsonb
    or coalesce(document->'system' <> '{"light": "light", "dark": "dark"}'::jsonb, false)
    or document->>'useServerAccents' = 'false');
update servers set accent = null where accent is not null;
delete from notification_settings where user_id in (${people});
update users set notifications_hide_content = false
where id in (${people}) and notifications_hide_content;
update users set locale = 'de' where id in (${people}) and locale <> 'de';
-- The look of a card (say.mjs profile).
update users set accent_color = null, avatar_decoration = null, profile_effect = null,
  card_frame = null, card_tinted = false
where id in (${people});
delete from channel_read_state where user_id = ${lena} and channel_id not in (${allgemein}, ${polls});
update channel_read_state r set message_id = m.id, message_at = m.created_at, created_order = m.created_order
from (select id, created_at, created_order from messages where channel_id = ${allgemein}
      order by created_order desc limit 1) m
where r.user_id = ${lena} and r.channel_id = ${allgemein};
insert into channel_read_state (user_id, channel_id, membership_at, message_at, message_id, created_order)
select distinct on (m.channel_id) ${lena}::uuid, m.channel_id, sm.joined_at, m.created_at, m.id, m.created_order
from messages m join channels c on c.id = m.channel_id
  join server_members sm on sm.server_id = c.server_id and sm.user_id = ${lena}
where m.channel_id in (${forumPosts})
order by m.channel_id, m.created_order desc;
-- The cards tell how long ago the last reply was.
update posts p set last_activity_at = now() - v.age, created_at = now() - v.age - interval '1 hour'
from (values (${uuid(posts.followed)}::uuid, interval '2 hours 5 minutes'),
             (${uuid(posts.own)}::uuid, interval '5 hours 5 minutes'),
             (${uuid(posts.closed)}::uuid, interval '2 days 5 minutes'),
             (${uuid(posts.pinned)}::uuid, interval '9 days 5 minutes'),
             (${uuid(gallery.picture)}::uuid, interval '1 hour 5 minutes'),
             (${uuid(gallery.untitled)}::uuid, interval '3 hours 5 minutes'),
             (${uuid(gallery.spoiler)}::uuid, interval '1 day 5 minutes'),
             (${uuid(gallery.file)}::uuid, interval '4 days 5 minutes')) v(id, age)
where p.channel_id = v.id;
-- The running poll always has the same time left, also after it ran out.
delete from messages where reply_to = ${poll} and system is not null;
update polls set ended_at = null, ends_at = now() + interval '6 days 12 hours'
where message_id = ${poll};
set client_min_messages = warning;
drop trigger if exists parity_drop_password on sessions;
drop function if exists parity_drop_password();
-- Every fixture account has the same password, so another's hash restores it.
update users set password_hash = (select password_hash from users
                                  where id in (${people}) and password_hash is not null limit 1)
where id in (${people}) and password_hash is null;
delete from user_identities where user_id in (${people});
-- A server's own emoji (say.mjs emoji); the trigger queues its picture.
delete from server_emoji;
-- Bots, webhooks and what they wrote (say.mjs bot, webhook).
delete from messages where author_id in (select id from users where kind = 'bot');
delete from users where kind = 'bot';
delete from oidc_results where subject = 'parity-neu';
-- Signed-in devices: Lena's two other devices of the reference, and nothing
-- else; the scene's own sign-in adds the current one.
delete from sessions where user_id in (${lena}, ${kai});
insert into sessions (token_hash, user_id, created_at, last_used_at, expires_at, device_client, device_os)
values (sha256(convert_to('parity-lena-firefox', 'UTF8')), ${lena}, now() - interval '1 day',
        now() - interval '1 day', now() + interval '14 days', 'firefox', 'windows'),
       (sha256(convert_to('parity-lena-desktop', 'UTF8')), ${lena}, now() - interval '12 days',
        now() - interval '12 days', now() + interval '14 days', 'desktop', 'windows');
-- With no device recorded, the scene's sign-in is a first one, not "Neu".
delete from account_devices_seen where user_id in (${lena}, ${kai});
-- A data export (say.mjs export); the trigger queues its archive key.
delete from account_exports where user_id in (${people});
-- Friends (say.mjs friends) and presence modes (call.mjs away, dnd).
delete from friendships where user_low in (${people}) or user_high in (${people});
update users set presence_mode = 'auto', presence_mode_until = null
where id in (${people}) and presence_mode <> 'auto';
-- The rail (say.mjs folder).
delete from rail_folders where user_id in (${people});
update server_members set rail_position = null, rail_folder_id = null
where user_id in (${people}) and rail_position is not null;
-- Events (say.mjs event).
delete from server_events;
-- Badges (say.mjs badges); Jonas' account is as old as every seeded one.
delete from operator_preferences where user_id in (${people});
update users set created_at = (select created_at from users where id = ${jonas})
where id in (${people}) and created_at < '2021-01-01';
-- Feedback (seed.mjs): Tom's problem with Lena's one reply, unread; Jonas'
-- idea; Mira's praise, done. Anything else a scene added goes.
delete from feedback where not ((user_id = ${tom} and kind = 'problem')
                             or (user_id = ${jonas} and kind = 'idea')
                             or (user_id = ${mira} and kind = 'praise'));
delete from feedback_messages m using feedback f
where m.feedback_id = f.id
  and (f.user_id <> ${tom}
       or m.id <> (select id from feedback_messages where feedback_id = f.id
                   order by created_at, id limit 1));
update feedback f set last_activity_at = coalesce(
  (select max(created_at) from feedback_messages where feedback_id = f.id), f.created_at);
update feedback f set status = 'open', done_at = null, done_by = null,
  person_unread_since = (select min(created_at) from feedback_messages
                         where feedback_id = f.id and author_kind = 'operator')
where user_id in (${tom}, ${jonas});
update feedback set status = 'done', done_at = coalesce(done_at, last_activity_at),
  done_by = coalesce(done_by, ${lena}), person_unread_since = null
where user_id = ${mira};
-- The statistics of Wohnzimmer: twelve weeks, the last one running.
update servers set stats_since = date_trunc('week', now() at time zone 'utc') at time zone 'utc'
  - interval '11 weeks' + interval '12 hours'
where id = ${home};
delete from server_stats_weekly where server_id = ${home};
insert into server_stats_weekly (server_id, week, joins, leaves, requests, active_members)
select ${home}, (date_trunc('week', now() at time zone 'utc') - (12 - n) * interval '1 week')::date,
  joins, leaves, requests, active
from unnest(array[4, 7, 3, 0, 5, 9, 12, 6, 2, 8, 5, 3], array[0, 1, 3, 0, 0, 4, 3, 2, 5, 0, 3, 0],
  array[5, 8, 4, 0, 6, 11, 14, 7, 1, 9, 6, 4], array[12, 18, 21, 17, 22, 28, 36, 38, 35, 41, 43, 19])
  with ordinality as w (joins, leaves, requests, active, n);
delete from channel_stats_weekly where channel_id in (${allgemein}, ${spiele}, ${musik}, ${sofa}, ${kino});
insert into channel_stats_weekly (channel_id, week, messages, voice_ms)
select id::uuid, date_trunc('week', now() at time zone 'utc')::date, messages, minutes * 60000
from (values (${allgemein}, 1284, 0), (${spiele}, 412, 0), (${musik}, 2, 0),
  (${sofa}, 0, 2350), (${kino}, 0, 640)) as c (id, messages, minutes);
`;
execFileSync(psql[0], psql.slice(1), { input: sql, stdio: ["pipe", "inherit", "inherit"] });
