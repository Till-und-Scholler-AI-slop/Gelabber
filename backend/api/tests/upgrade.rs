//! A server upgrades from the previous release in one step (GEL-364): its
//! database, with rows in it, takes the migrations that came after that
//! release, the way a server runs them, and the current code reads the rows
//! back (GEL-413).
//!
//! The boundary is the highest migration of the newest tag of the previous
//! minor version (`.github/workflows/scripts/previous_release.sh`). CI and
//! `backend/build/run-native-ci.sh` pass it as `UPGRADE_FROM` and
//! `UPGRADE_FROM_MIGRATION`; elsewhere the test asks the script. The rows
//! are written as that release's schema has them ([`ROWS`]), so they need
//! updating when the boundary moves past a migration that changes these
//! tables; the test then fails on its own inserts. The boundary moves when
//! the next version branch is cut (`.claude/skills/release/SKILL.md`,
//! "Next line").

use crate::common;

use std::borrow::Cow;
use std::path::Path;
use std::process::Command;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;
use sqlx::migrate::Migrator;

use common::{Client, SESSION};

const PASSWORD: &str = "correct horse";

// Ada owns the server; Bob is a member with a role; Cara signed up through
// a provider, has no password, came in through the directory and is timed
// out; Dora asked to join through the directory and is disabled; Eve is
// banned and blocked; Finn's account is being deleted.
const ADA: &str = "00000000-0000-4000-8000-00000000000a";
const BOB: &str = "00000000-0000-4000-8000-00000000000b";
const CARA: &str = "00000000-0000-4000-8000-00000000000c";
const EVE: &str = "00000000-0000-4000-8000-00000000000e";
const SERVER: &str = "00000000-0000-4000-8000-000000000101";
const CATEGORY: &str = "00000000-0000-4000-8000-000000000102";
const TEXT: &str = "00000000-0000-4000-8000-000000000103";
const VOICE: &str = "00000000-0000-4000-8000-000000000104";
const LIMITED: &str = "00000000-0000-4000-8000-000000000105";
const ROLE: &str = "00000000-0000-4000-8000-000000000106";
const DM: &str = "00000000-0000-4000-8000-000000000107";
const REQUEST_DM: &str = "00000000-0000-4000-8000-000000000108";
const GREETING: &str = "00000000-0000-4000-8000-000000000201";
const PLAN: &str = "00000000-0000-4000-8000-000000000202";
const GIF: &str = "00000000-0000-4000-8000-000000000203";
const ORPHAN_REPLY: &str = "00000000-0000-4000-8000-000000000205";
const BOBS_OWN: &str = "00000000-0000-4000-8000-000000000206";
const FILE: &str = "00000000-0000-4000-8000-000000000301";
// The client's id for the send attempt that wrote Bob's plan.
const PLAN_NONCE: &str = "00000000-0000-4000-8000-000000000601";
const NOTICE: &str = "00000000-0000-4000-8000-000000000701";
const REPORT_NOTICE: &str = "00000000-0000-4000-8000-000000000702";
const FLAG: &str = "00000000-0000-4000-8000-000000000801";
const OPERATOR_MESSAGE: &str = "00000000-0000-4000-8000-000000000901";

/// The rows, in the previous release's schema. `{hash}` is the accounts'
/// password hash, `{session}` the hash of Ada's session token. Every table
/// of that schema gets a row (`every_table_of_the_previous_release_gets_a_row`).
///
/// The rows of these tables are only written, not read back: a migration
/// that cannot run on them fails the test (a `NOT NULL` column without a
/// default, say), one that rewrites them lossily does not. A sign-in through
/// `user_identities`, the operator's view of `reports`, `operator_audit`,
/// `operator_preferences` and `feedback`, joining a call under a moderator's
/// mute, and the workers behind the rest are more than this test runs.
/// They are listed in [`ONLY_WRITTEN`].
const ROWS: &str = r#"
INSERT INTO users (id, email, name, password_hash, email_verified_at, locale, bio, pronouns,
                   status_text, accent_color, banner_color, avatar_decoration, friend_code,
                   presence_mode, presence_mode_until, notifications_hide_content,
                   reaction_notices, live_notices)
VALUES ('00000000-0000-4000-8000-00000000000a', 'ada@example.test', 'Ada', '{hash}', now(), 'en',
        'Baut Möbel', 'sie/ihr', 'In der Werkstatt', '#336699', '#996633', 'ring', 'ABCD-EFGH',
        'dnd', now() + interval '1 hour', true, 'all', false);
INSERT INTO users (id, email, name, password_hash, email_verified_at, locale)
VALUES ('00000000-0000-4000-8000-00000000000b', 'bob@example.test', 'Bob', '{hash}', now(), 'de');
INSERT INTO users (id, email, name, email_verified_at, locale, last_seen_on, retention_delete_on,
                   retention_mails)
VALUES ('00000000-0000-4000-8000-00000000000c', 'cara@example.test', 'Cara', now(), 'de',
        current_date - 400, current_date + 30, 1);
INSERT INTO users (id, email, name, password_hash, disabled_at, disabled_reason, disabled_until)
VALUES ('00000000-0000-4000-8000-00000000000d', 'dora@example.test', 'Dora', '{hash}', now(), 'Spam',
        now() + interval '30 days');
INSERT INTO users (id, email, name, password_hash, deleted_at)
VALUES ('00000000-0000-4000-8000-00000000000f', 'finn@example.test', 'Finn', '{hash}', now());
INSERT INTO users (id, email, name, password_hash)
VALUES ('00000000-0000-4000-8000-00000000000e', 'eve@example.test', 'Eve', '{hash}');
INSERT INTO sessions (token_hash, user_id, expires_at, device_client, device_os)
VALUES ('\x{session}', '00000000-0000-4000-8000-00000000000a', now() + interval '1 hour', 'firefox', 'linux');
INSERT INTO account_tokens (token_hash, user_id, purpose, expires_at)
VALUES ('\x01', '00000000-0000-4000-8000-00000000000b', 'reset_password', now() + interval '1 hour');
INSERT INTO user_identities (provider, subject, user_id, email)
VALUES ('google', 'cara-sub', '00000000-0000-4000-8000-00000000000c', 'cara@example.test');
INSERT INTO account_themes (user_id, revision, document)
VALUES ('00000000-0000-4000-8000-00000000000a', 3,
        '{"version":1,"revision":3,"active":"light","customThemes":[]}');
INSERT INTO friendships (user_low, user_high)
VALUES ('00000000-0000-4000-8000-00000000000a', '00000000-0000-4000-8000-00000000000b');
INSERT INTO friend_requests (sender_id, recipient_id)
VALUES ('00000000-0000-4000-8000-00000000000c', '00000000-0000-4000-8000-00000000000a');
INSERT INTO user_blocks (blocker_id, blocked_id)
VALUES ('00000000-0000-4000-8000-00000000000a', '00000000-0000-4000-8000-00000000000e');

INSERT INTO servers (id, name, owner_id, member_permissions, created_at, delisted_at,
                     delisted_reason, delisted_until, default_notify_level)
VALUES ('00000000-0000-4000-8000-000000000101', 'Werkstatt', '00000000-0000-4000-8000-00000000000a', 261180,
        now() - interval '60 days', now(), 'Werbung', now() + interval '7 days',
        'mentions');
INSERT INTO server_members (server_id, user_id, joined_at, joined_via, invite_code, invited_by,
                            last_active_at) VALUES
  ('00000000-0000-4000-8000-000000000101', '00000000-0000-4000-8000-00000000000a',
   now() - interval '60 days', 'created', NULL, NULL, now()),
  ('00000000-0000-4000-8000-000000000101', '00000000-0000-4000-8000-00000000000b',
   now() - interval '50 days', 'invite', 'werkstatt', '00000000-0000-4000-8000-00000000000a',
   now() - interval '40 days'),
  ('00000000-0000-4000-8000-000000000101', '00000000-0000-4000-8000-00000000000c',
   now() - interval '1 hour', 'directory', NULL, NULL, now());
INSERT INTO server_safety (server_id, mention_limit, blocked_name_words, wait_minutes,
                           min_account_age_days, joins_paused_at, joins_paused_until, dms_paused)
VALUES ('00000000-0000-4000-8000-000000000101', 10, '{gratis}', 10, 1, now(),
        now() + interval '1 hour', true);
INSERT INTO server_timeouts (server_id, user_id, until)
VALUES ('00000000-0000-4000-8000-000000000101', '00000000-0000-4000-8000-00000000000c',
        now() + interval '1 hour');
INSERT INTO server_voice_mutes (server_id, user_id, muted, deafened, set_by)
VALUES ('00000000-0000-4000-8000-000000000101', '00000000-0000-4000-8000-00000000000c', true, false,
        '00000000-0000-4000-8000-00000000000a');
INSERT INTO server_audit (server_id, actor_id, action, target_user, target_id, target_name, changes,
                          reason, created_at) VALUES
  ('00000000-0000-4000-8000-000000000101', '00000000-0000-4000-8000-00000000000a', 'role.update',
   NULL, '00000000-0000-4000-8000-000000000106', 'Stammgäste',
   '{"color":{"old":"green","new":"teal"}}', NULL, now() - interval '2 hours'),
  ('00000000-0000-4000-8000-000000000101', '00000000-0000-4000-8000-00000000000a', 'member.ban',
   '00000000-0000-4000-8000-00000000000e', NULL, NULL, NULL, 'Werbung', now() - interval '1 hour');
INSERT INTO categories (id, server_id, name, limited, send_limited)
VALUES ('00000000-0000-4000-8000-000000000102', '00000000-0000-4000-8000-000000000101', 'Drinnen',
        true, true);
INSERT INTO channels (id, server_id, category_id, name, kind, limited) VALUES
  ('00000000-0000-4000-8000-000000000103', '00000000-0000-4000-8000-000000000101',
   '00000000-0000-4000-8000-000000000102', 'allgemein', 'text', false),
  ('00000000-0000-4000-8000-000000000104', '00000000-0000-4000-8000-000000000101',
   '00000000-0000-4000-8000-000000000102', 'Wohnzimmer', 'voice', false),
  ('00000000-0000-4000-8000-000000000105', '00000000-0000-4000-8000-000000000101',
   NULL, 'Stammtisch', 'text', true);
UPDATE channels SET send_limited = true WHERE id = '00000000-0000-4000-8000-000000000104';
INSERT INTO server_roles (id, server_id, name, color, permissions, position, hoist, mentionable)
VALUES ('00000000-0000-4000-8000-000000000106', '00000000-0000-4000-8000-000000000101',
        'Stammgäste', 'teal', 145413, 1, true, true);
INSERT INTO server_member_roles (server_id, user_id, role_id)
VALUES ('00000000-0000-4000-8000-000000000101', '00000000-0000-4000-8000-00000000000b',
        '00000000-0000-4000-8000-000000000106');
INSERT INTO channel_roles (server_id, channel_id, role_id)
VALUES ('00000000-0000-4000-8000-000000000101', '00000000-0000-4000-8000-000000000105',
        '00000000-0000-4000-8000-000000000106');
INSERT INTO channel_access_members (server_id, channel_id, user_id)
VALUES ('00000000-0000-4000-8000-000000000101', '00000000-0000-4000-8000-000000000105',
        '00000000-0000-4000-8000-00000000000b');
INSERT INTO channel_send_roles (server_id, channel_id, role_id)
VALUES ('00000000-0000-4000-8000-000000000101', '00000000-0000-4000-8000-000000000104',
        '00000000-0000-4000-8000-000000000106');
INSERT INTO category_roles (server_id, category_id, role_id)
VALUES ('00000000-0000-4000-8000-000000000101', '00000000-0000-4000-8000-000000000102',
        '00000000-0000-4000-8000-000000000106');
INSERT INTO category_send_roles (server_id, category_id, role_id)
VALUES ('00000000-0000-4000-8000-000000000101', '00000000-0000-4000-8000-000000000102',
        '00000000-0000-4000-8000-000000000106');
INSERT INTO invites (code, server_id, created_by, max_uses, uses)
VALUES ('werkstatt', '00000000-0000-4000-8000-000000000101', '00000000-0000-4000-8000-00000000000a', 5, 1);
INSERT INTO server_bans (server_id, user_id, banned_by, reason)
VALUES ('00000000-0000-4000-8000-000000000101', '00000000-0000-4000-8000-00000000000e',
        '00000000-0000-4000-8000-00000000000a', 'Werbung');
INSERT INTO server_listings (server_id, listed, description, language, join_mode)
VALUES ('00000000-0000-4000-8000-000000000101', true, 'Holz und Metall', 'de', 'request');
INSERT INTO server_join_requests (server_id, user_id, message)
VALUES ('00000000-0000-4000-8000-000000000101', '00000000-0000-4000-8000-00000000000d', 'Darf ich?');
INSERT INTO reports (target_kind, target_id, server_id, reporter_id, reason, details)
VALUES ('server', '00000000-0000-4000-8000-000000000101', '00000000-0000-4000-8000-000000000101',
        '00000000-0000-4000-8000-00000000000e', 'spam', 'Werbung');
INSERT INTO reports (target_kind, target_id, reporter_id, reason, snapshot, status, resolved_at)
VALUES ('account', '00000000-0000-4000-8000-00000000000e', '00000000-0000-4000-8000-00000000000a',
        'harassment', '{"id":"00000000-0000-4000-8000-00000000000e","name":"Eve","avatar_url":null,"bio":null,"pronouns":null,"status_text":null}',
        'actioned', now());
INSERT INTO report_notices (id, user_id, target_kind, target_name)
VALUES ('00000000-0000-4000-8000-000000000702', '00000000-0000-4000-8000-00000000000a', 'account', 'Eve');
INSERT INTO notification_settings (user_id, scope_kind, scope_id, level, live, suppress_everyone)
VALUES ('00000000-0000-4000-8000-00000000000a', 'server', '00000000-0000-4000-8000-000000000101',
        'mentions', true, true);

INSERT INTO messages (id, channel_id, author_id, content, created_at, edited_at, mentions,
                      mention_roles, announced_mentions)
VALUES ('00000000-0000-4000-8000-000000000201', '00000000-0000-4000-8000-000000000103',
        '00000000-0000-4000-8000-00000000000a',
        'Hallo <@00000000-0000-4000-8000-00000000000b> und <@&00000000-0000-4000-8000-000000000106>',
        now() - interval '5 minutes', now() - interval '4 minutes',
        '{00000000-0000-4000-8000-00000000000b}', '{00000000-0000-4000-8000-000000000106}',
        '{00000000-0000-4000-8000-00000000000b}');
INSERT INTO messages (id, channel_id, author_id, content, created_at, reply_to, client_nonce,
                      mentions, reply_mention)
VALUES ('00000000-0000-4000-8000-000000000202', '00000000-0000-4000-8000-000000000103',
        '00000000-0000-4000-8000-00000000000b', 'Der Plan', now() - interval '4 minutes',
        '00000000-0000-4000-8000-000000000201', '00000000-0000-4000-8000-000000000601',
        '{00000000-0000-4000-8000-00000000000a}', true);
INSERT INTO messages (id, channel_id, author_id, content, created_at, gif)
VALUES ('00000000-0000-4000-8000-000000000203', '00000000-0000-4000-8000-000000000103',
        '00000000-0000-4000-8000-00000000000a', '', now() - interval '3 minutes',
        '{"provider":"klipy","slug":"hammer","title":"Hammer","url":"https://static.klipy.com/hammer.webp","width":200,"height":150}');
INSERT INTO messages (id, channel_id, author_id, content, created_at, reply_to)
VALUES ('00000000-0000-4000-8000-000000000205', '00000000-0000-4000-8000-000000000103',
        '00000000-0000-4000-8000-00000000000b', 'Worauf?', now() - interval '1 minute',
        '00000000-0000-4000-8000-0000000002ff');
INSERT INTO messages (id, channel_id, author_id, content, created_at, sender_only)
VALUES ('00000000-0000-4000-8000-000000000206', '00000000-0000-4000-8000-000000000103',
        '00000000-0000-4000-8000-00000000000b', 'Nur für mich', now(), true);
INSERT INTO attachments (id, message_id, channel_id, uploader_id, object_key, filename,
                         content_type, size_bytes, quota_state, width, height, description)
VALUES ('00000000-0000-4000-8000-000000000301', '00000000-0000-4000-8000-000000000202',
        '00000000-0000-4000-8000-000000000103', '00000000-0000-4000-8000-00000000000b',
        'att/00000000-0000-4000-8000-000000000301', 'plan.png', 'image/png', 4096, 'consumed',
        640, 480, 'Der Grundriss');
INSERT INTO message_reactions (message_id, user_id, emoji) VALUES
  ('00000000-0000-4000-8000-000000000202', '00000000-0000-4000-8000-00000000000a', '👍'),
  ('00000000-0000-4000-8000-000000000202', '00000000-0000-4000-8000-00000000000b', '👍');
INSERT INTO message_flags (id, server_id, channel_id, message_id, reporter_id, reason, details, snapshot)
VALUES ('00000000-0000-4000-8000-000000000801', '00000000-0000-4000-8000-000000000101',
        '00000000-0000-4000-8000-000000000103', '00000000-0000-4000-8000-000000000202',
        '00000000-0000-4000-8000-00000000000c', 'spam', 'Schon wieder',
        jsonb_build_object(
          'message_id', '00000000-0000-4000-8000-000000000202',
          'author', jsonb_build_object('id', '00000000-0000-4000-8000-00000000000b', 'name', 'Bob',
                                       'avatar_url', NULL),
          'content', 'Der Plan', 'attachments', jsonb_build_array('plan.png'),
          'created_at', now() - interval '4 minutes', 'edited_at', NULL,
          'server', jsonb_build_object('id', '00000000-0000-4000-8000-000000000101', 'name', 'Werkstatt'),
          'channel', jsonb_build_object('id', '00000000-0000-4000-8000-000000000103', 'name', 'allgemein')));
INSERT INTO link_previews (id, url_hash, url, status, title)
VALUES ('00000000-0000-4000-8000-000000000401', sha256('https://example.org/'),
        'https://example.org/', 'ok', 'Beispiel');
INSERT INTO message_previews (message_id, preview_id, position)
VALUES ('00000000-0000-4000-8000-000000000202', '00000000-0000-4000-8000-000000000401', 0);
INSERT INTO channel_read_state (user_id, channel_id, membership_at, message_at, created_order, message_id)
SELECT '00000000-0000-4000-8000-00000000000a', channel_id, now() - interval '60 days', created_at,
       created_order, id
FROM messages WHERE id = '00000000-0000-4000-8000-000000000202';

INSERT INTO channels (id, name, kind, pair_key)
VALUES ('00000000-0000-4000-8000-000000000107', '', 'dm',
        '00000000-0000-4000-8000-00000000000a:00000000-0000-4000-8000-00000000000b');
INSERT INTO channels (id, name, kind, pair_key, dm_request_by, dm_request_sent)
VALUES ('00000000-0000-4000-8000-000000000108', '', 'dm',
        '00000000-0000-4000-8000-00000000000a:00000000-0000-4000-8000-00000000000c',
        '00000000-0000-4000-8000-00000000000c', 1);
INSERT INTO channel_members (channel_id, user_id) VALUES
  ('00000000-0000-4000-8000-000000000107', '00000000-0000-4000-8000-00000000000a'),
  ('00000000-0000-4000-8000-000000000107', '00000000-0000-4000-8000-00000000000b'),
  ('00000000-0000-4000-8000-000000000108', '00000000-0000-4000-8000-00000000000a'),
  ('00000000-0000-4000-8000-000000000108', '00000000-0000-4000-8000-00000000000c');
INSERT INTO messages (channel_id, author_id, content) VALUES
  ('00000000-0000-4000-8000-000000000107', '00000000-0000-4000-8000-00000000000b', 'Kommst du morgen?'),
  ('00000000-0000-4000-8000-000000000108', '00000000-0000-4000-8000-00000000000c', 'Hallo Ada');

INSERT INTO push_subscriptions (endpoint, user_id, session_hash, p256dh, auth, enabled, kinds)
VALUES ('https://push.example.test/ada', '00000000-0000-4000-8000-00000000000a', '\x{session}',
        'BNcRdreALRFXTkOOUHK1EtK2wtaz5Ry4YfYCA_0QTpQtUbVlUls0VJXg7A8u-Ts1XbjhazAkj7I99e8QcYP7DkM',
        'tBHItJI5svbpez7KI4CCXg', false, '{dm,voice}');
INSERT INTO push_receipts (message_id, endpoint, channel_id)
VALUES ('00000000-0000-4000-8000-000000000201', 'https://push.example.test/ada',
        '00000000-0000-4000-8000-000000000103');
INSERT INTO upload_daily_usage (uploader_id, day, reserved, consumed)
VALUES ('00000000-0000-4000-8000-00000000000e', CURRENT_DATE - 1, 0, 8192)
ON CONFLICT (uploader_id, day) DO NOTHING;
INSERT INTO storage_cleanup (object_key, retain_until)
VALUES ('att/left-over', now() + interval '1 day');
INSERT INTO account_exports (user_id, state)
VALUES ('00000000-0000-4000-8000-00000000000b', 'pending');
INSERT INTO gateway_outbox (id, channel_id, server_id, kind)
VALUES (1, '00000000-0000-4000-8000-000000000103', '00000000-0000-4000-8000-000000000101', 'c');
INSERT INTO oidc_flows (state_hash, provider, purpose, nonce, pkce_verifier, binding_hash, expires_at)
VALUES ('\x02', 'google', 'sign_in', 'nonce', 'verifier', '\x04', now() + interval '10 minutes');
INSERT INTO oidc_results (code_hash, provider, subject, email, email_verified, purpose, binding_hash,
                          expires_at)
VALUES ('\x03', 'google', 'cara-sub', 'cara@example.test', true, 'sign_in', '\x05',
        now() + interval '1 minute');
INSERT INTO operator_audit (operator_email, action, target_server, detail)
VALUES ('lena@example.test', 'servers.block', '00000000-0000-4000-8000-000000000101', '{"reason":"Test"}');
INSERT INTO feedback (id, kind, user_id, client, os, app_version, locale, page, body, status)
VALUES ('00000000-0000-4000-8000-000000000501', 'idea', '00000000-0000-4000-8000-00000000000a',
        'web', 'linux', '0.13.1', 'de', '/', 'Dunkler Modus für Holz', 'open');
INSERT INTO feedback_messages (feedback_id, author_kind, body, mail_state)
VALUES ('00000000-0000-4000-8000-000000000501', 'operator', 'Danke!', 'sent');
INSERT INTO beta_invitations (code, email)
VALUES ('BETA-0001', 'frank@example.test');
INSERT INTO operator_notices (id, kind, text_de, text_en, ends_at, created_by)
VALUES ('00000000-0000-4000-8000-000000000701', 'maintenance', 'Wartung heute Abend',
        'Maintenance tonight', now() + interval '1 day', '00000000-0000-4000-8000-00000000000a');
INSERT INTO operator_preferences (user_id, report_mail, report_mail_at)
VALUES ('00000000-0000-4000-8000-00000000000a', false, now() - interval '1 day');
INSERT INTO operator_messages (id, user_id, content, sent_by_email)
VALUES ('00000000-0000-4000-8000-000000000901', '00000000-0000-4000-8000-00000000000a',
        'Willkommen bei Gelabber', 'system');
"#;

/// Tables whose rows [`ROWS`] writes but the test does not read back.
const ONLY_WRITTEN: &[&str] = &[
    "account_exports",
    "account_tokens",
    "beta_invitations",
    "feedback",
    "feedback_messages",
    "gateway_outbox",
    "oidc_flows",
    "oidc_results",
    "operator_audit",
    "operator_preferences",
    "push_receipts",
    "push_subscriptions",
    "reports",
    "server_voice_mutes",
    "storage_cleanup",
    "upload_daily_usage",
    "user_identities",
];

/// Tables of the previous release that [`ROWS`] leaves empty, and why.
const NOT_COVERED: &[(&str, &str)] = &[];

/// The previous release's tag and highest migration.
fn boundary() -> (String, i64) {
    if let (Ok(tag), Ok(migration)) = (
        std::env::var("UPGRADE_FROM"),
        std::env::var("UPGRADE_FROM_MIGRATION"),
    ) {
        return (tag, migration.parse().expect("UPGRADE_FROM_MIGRATION"));
    }
    let script = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../.github/workflows/scripts/previous_release.sh");
    let out = Command::new("sh").arg(&script).output();
    let out = match out {
        Ok(out) if out.status.success() => out,
        other => panic!(
            "set UPGRADE_FROM and UPGRADE_FROM_MIGRATION (the tag and the highest migration of \
             the previous release; {} prints them where git and the tags are): {other:?}",
            script.display()
        ),
    };
    let line = String::from_utf8(out.stdout).unwrap();
    let (tag, migration) = line.trim().split_once(' ').expect("TAG NUMBER");
    (tag.to_owned(), migration.parse().expect("migration number"))
}

/// The migrations up to `last`, run as a server runs them.
fn up_to(last: i64) -> Migrator {
    let mut migrator = sqlx::migrate!("./migrations");
    migrator.migrations = Cow::Owned(
        migrator
            .migrations
            .iter()
            .filter(|migration| migration.version <= last)
            .cloned()
            .collect(),
    );
    migrator
}

/// The previous release's schema with [`ROWS`] in it: its tag, its highest
/// migration and Ada's session token.
async fn previous_release_with_rows(pool: &PgPool) -> (String, i64, String) {
    let (tag, last) = boundary();
    let shipped = up_to(last);
    assert!(
        !shipped.migrations.is_empty(),
        "{tag} shipped no migration of this tree"
    );
    shipped
        .run(pool)
        .await
        .unwrap_or_else(|err| panic!("{tag}'s migrations: {err}"));
    let hash = gelabber_api::password::hash(PASSWORD.to_owned())
        .await
        .unwrap();
    let token = gelabber_api::token::generate();
    let session: String = gelabber_api::token::hash(&token)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let rows = ROWS.replace("{hash}", &hash).replace("{session}", &session);
    sqlx::raw_sql(sqlx::AssertSqlSafe(rows))
        .execute(pool)
        .await
        .unwrap_or_else(|err| panic!("rows in {tag}'s schema: {err}"));
    (tag, last, token)
}

async fn get(client: &mut Client, path: &str) -> Value {
    let res = client.send(Method::GET, path, None).await;
    assert_eq!(res.status, StatusCode::OK, "{path}: {}", res.body);
    res.body
}

fn find<'a>(list: &'a Value, key: &str, value: &str) -> &'a Value {
    list.as_array()
        .unwrap_or_else(|| panic!("not a list: {list}"))
        .iter()
        .find(|item| item[key] == value)
        .unwrap_or_else(|| panic!("no {key} = {value} in {list}"))
}

#[sqlx::test(migrations = false)]
async fn a_server_upgrades_from_the_previous_release_with_its_rows(pool: PgPool) {
    let (tag, last, token) = previous_release_with_rows(&pool).await;

    // The rest as a server starts: the whole chain, the applied part checked.
    let after = sqlx::migrate!("./migrations")
        .iter()
        .filter(|migration| migration.version > last)
        .count();
    // CI says so in its summary when this is 0 (ci.yml).
    eprintln!("upgrade from {tag} (migration {last}): {after} migration(s) after it");
    common::state(pool.clone())
        .migrate()
        .await
        .unwrap_or_else(|err| panic!("upgrading {tag}'s rows: {err}"));

    // Ada's session from before the upgrade still holds.
    let mut with_directory = common::state(pool.clone());
    with_directory.directory = true;
    let mut ada = Client::from_state(with_directory);
    ada.jar.insert(SESSION.to_owned(), token);
    let me = get(&mut ada, "/api/me").await;
    assert_eq!(me["id"], ADA, "{me}");
    // Ada gets a username from her name and is asked for her own (GEL-269).
    assert_eq!(me["username"], "ada1", "{me}");
    assert_eq!(me["username_chosen"], false, "{me}");
    assert_eq!(me["locale"], "en", "{me}");
    assert_eq!(me["pronouns"], "sie/ihr", "{me}");
    assert_eq!(me["accent_color"], "#336699", "{me}");
    assert_eq!(me["bio"], "Baut Möbel", "{me}");
    assert_eq!(me["status_text"], "In der Werkstatt", "{me}");
    assert_eq!(me["banner_color"], "#996633", "{me}");
    assert_eq!(me["avatar_decoration"], "ring", "{me}");
    let presence = get(&mut ada, "/api/me/presence").await;
    assert_eq!(presence["mode"], "dnd", "{presence}");
    assert!(presence["until"].is_string(), "{presence}");
    let code = get(&mut ada, "/api/me/friend-code").await;
    assert_eq!(code["code"], "ABCD-EFGH", "{code}");
    let sessions = get(&mut ada, "/api/auth/sessions").await;
    assert_eq!(
        sessions["sessions"].as_array().map(Vec::len),
        Some(1),
        "{sessions}"
    );
    // Her device from before the upgrade is known.
    assert_eq!(sessions["sessions"][0]["new"], false, "{sessions}");

    // Bob signs in with his password.
    let mut bob = Client::new(pool.clone());
    bob.bootstrap().await;
    let res = bob.login("bob@example.test", PASSWORD).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    // He had signed in before, but no session says from where (GEL-254).
    let sessions = get(&mut bob, "/api/auth/sessions").await;
    assert_eq!(sessions["sessions"][0]["new"], true, "{sessions}");
    // Dora's account is disabled for a month, and she hears why.
    let mut dora = Client::new(pool.clone());
    dora.bootstrap().await;
    let res = dora.login("dora@example.test", PASSWORD).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    assert_eq!(res.body["error"], "account_disabled", "{}", res.body);
    assert_eq!(res.body["reason"], "Spam", "{}", res.body);
    assert!(res.body["until"].is_string(), "{}", res.body);

    let server = get(&mut ada, &format!("/api/servers/{SERVER}")).await;
    let channels = &server["channels"];
    for (id, name, kind, category) in [
        (TEXT, "allgemein", "text", Value::from(CATEGORY)),
        (VOICE, "Wohnzimmer", "voice", Value::from(CATEGORY)),
        (LIMITED, "Stammtisch", "text", Value::Null),
    ] {
        let channel = find(channels, "id", id);
        assert_eq!(channel["name"], name, "{channel}");
        assert_eq!(channel["kind"], kind, "{channel}");
        assert_eq!(channel["category_id"], category, "{channel}");
    }
    let role = find(&server["roles"], "id", ROLE);
    assert_eq!(role["name"], "Stammgäste", "{role}");
    assert_eq!(role["color"], "teal", "{role}");
    assert_eq!(role["hoist"], true, "{role}");
    assert_eq!(role["mentionable"], true, "{role}");
    assert_eq!(
        role["permissions"],
        json!([
            "view_channels",
            "manage_server",
            "send_messages",
            "add_reactions",
            "embed_links",
            "read_history"
        ]),
        "{role}"
    );
    assert_eq!(
        find(&server["members"], "user_id", BOB)["role_ids"],
        json!([ROLE]),
        "{server}"
    );
    let cara = find(&server["members"], "user_id", CARA);
    assert!(cara["timeout_until"].is_string(), "{cara}");
    assert_eq!(find(channels, "id", LIMITED)["role_ids"], json!([ROLE]));
    assert_eq!(find(channels, "id", LIMITED)["limited"], true);
    assert_eq!(find(channels, "id", LIMITED)["member_ids"], json!([BOB]));
    // Only the role speaks in the living room.
    let voice = find(channels, "id", VOICE);
    assert_eq!(voice["send_limited"], true, "{voice}");
    assert_eq!(voice["send_role_ids"], json!([ROLE]), "{voice}");
    // The category is the role's, and new channels in it take that over.
    let category = find(&server["categories"], "id", CATEGORY);
    assert_eq!(category["limited"], true, "{category}");
    assert_eq!(category["role_ids"], json!([ROLE]), "{category}");
    assert_eq!(category["send_limited"], true, "{category}");
    assert_eq!(category["send_role_ids"], json!([ROLE]), "{category}");
    assert_eq!(
        server["member_permissions"],
        json!([
            "view_channels",
            "create_invites",
            "send_messages",
            "send_files",
            "add_reactions",
            "embed_links",
            "read_history",
            "join_voice",
            "speak",
            "camera",
            "voice_activity",
            "go_live"
        ]),
        "{server}"
    );
    assert_eq!(server["default_notify_level"], "mentions", "{server}");
    let listing = get(&mut ada, &format!("/api/servers/{SERVER}/listing")).await;
    assert_eq!(listing["listed"], true, "{listing}");
    assert_eq!(listing["description"], "Holz und Metall", "{listing}");
    // The operator took it out of the directory for a week.
    assert_eq!(listing["delisted"], true, "{listing}");
    assert_eq!(listing["delisting"]["reason"], "Werbung", "{listing}");
    assert!(listing["delisting"]["until"].is_string(), "{listing}");
    let safety = get(&mut ada, &format!("/api/servers/{SERVER}/safety")).await;
    assert_eq!(safety["mention_limit"], 10, "{safety}");
    assert_eq!(safety["blocked_name_words"], json!(["gratis"]), "{safety}");
    assert_eq!(safety["wait_minutes"], 10, "{safety}");
    assert_eq!(safety["min_account_age_days"], 1, "{safety}");
    assert_eq!(safety["joins_pause"]["dms"], true, "{safety}");
    assert!(safety["joins_pause"]["until"].is_string(), "{safety}");
    // Bob was last active 40 days ago, Cara just now.
    let prunable = get(
        &mut ada,
        &format!("/api/servers/{SERVER}/prune?days=30&roles=true"),
    )
    .await;
    assert_eq!(prunable["count"], 1, "{prunable}");
    // The limited channel is the role's: Bob, holding it, sees it.
    let bobs_view = get(&mut bob, &format!("/api/servers/{SERVER}")).await;
    find(&bobs_view["channels"], "id", LIMITED);

    let page = get(&mut ada, &format!("/api/channels/{TEXT}/messages")).await;
    let ids: Vec<&str> = page["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_str().unwrap())
        .collect();
    // In order; Bob's message only for him stays his.
    assert_eq!(ids, [GREETING, PLAN, GIF, ORPHAN_REPLY], "{page}");
    let messages = &page["messages"];
    let greeting = find(messages, "id", GREETING);
    assert!(greeting["edited_at"].is_string(), "{greeting}");
    assert_eq!(greeting["mentions"], json!([BOB]), "{greeting}");
    assert_eq!(greeting["mention_roles"], json!([ROLE]), "{greeting}");
    let plan = find(messages, "id", PLAN);
    assert_eq!(plan["reply"]["id"], GREETING, "{plan}");
    assert_eq!(plan["mentions"], json!([ADA]), "{plan}");
    let file = &plan["attachments"][0];
    assert_eq!(file["id"], FILE, "{plan}");
    assert_eq!(file["filename"], "plan.png", "{file}");
    assert_eq!(file["content_type"], "image/png", "{file}");
    assert_eq!(file["size"], 4096, "{file}");
    assert_eq!(file["width"], 640, "{file}");
    assert_eq!(file["height"], 480, "{file}");
    assert_eq!(file["description"], "Der Grundriss", "{file}");
    let reaction = &plan["reactions"][0];
    assert_eq!(reaction["emoji"], "👍", "{plan}");
    assert_eq!(reaction["user_ids"], json!([ADA, BOB]), "{plan}");
    assert_eq!(plan["previews"][0]["title"], "Beispiel", "{plan}");
    assert_eq!(find(messages, "id", GIF)["gif"]["slug"], "hammer");
    let orphan = find(messages, "id", ORPHAN_REPLY);
    // Its original is gone, as migrations 0017 and 0049 left such replies.
    assert_eq!(orphan["reply"]["deleted"], true, "{orphan}");
    let bobs_page = get(&mut bob, &format!("/api/channels/{TEXT}/messages")).await;
    find(&bobs_page["messages"], "id", BOBS_OWN);
    // Bob's client sends the plan again, not knowing it arrived before the
    // upgrade: the answer is the plan, not a second message.
    let resent = bob
        .send(
            Method::POST,
            &format!("/api/channels/{TEXT}/messages"),
            Some(json!({ "content": "Der Plan", "nonce": PLAN_NONCE })),
        )
        .await;
    assert_eq!(resent.status, StatusCode::OK, "{}", resent.body);
    assert_eq!(resent.body["id"], PLAN, "{}", resent.body);

    // Ada read up to Bob's plan: of what came after, Bob's reply is unread
    // (her own GIF is not, his message only for him is not hers).
    let unread = get(&mut ada, "/api/messages/unread").await;
    let text = find(&unread, "channel_id", TEXT);
    assert_eq!(text["read_message_id"], PLAN, "{unread}");
    assert_eq!(text["unread_count"], 1, "{unread}");

    let dms = get(&mut ada, "/api/dms").await;
    find(&dms, "id", DM);
    let page = get(&mut ada, &format!("/api/channels/{DM}/messages")).await;
    assert_eq!(
        page["messages"][0]["content"], "Kommst du morgen?",
        "{page}"
    );
    let requests = get(&mut ada, "/api/dms/requests").await;
    let request = &find(&requests, "id", REQUEST_DM)["request"];
    assert_eq!(request["incoming"], true, "{requests}");
    let request = get(&mut ada, &format!("/api/channels/{REQUEST_DM}/messages")).await;
    assert_eq!(request["messages"][0]["content"], "Hallo Ada", "{request}");

    let friends = get(&mut ada, "/api/friends").await;
    assert_eq!(friends["friends"][0]["user"]["id"], BOB, "{friends}");
    assert_eq!(friends["incoming"][0]["user"]["id"], CARA, "{friends}");
    let blocks = get(&mut ada, "/api/users/me/blocks").await;
    assert!(blocks.to_string().contains(EVE), "{blocks}");
    let invites = get(&mut ada, &format!("/api/servers/{SERVER}/invites")).await;
    let invite = find(&invites, "code", "werkstatt");
    assert_eq!(
        (invite["uses"].clone(), invite["max_uses"].clone()),
        (json!(1), json!(5)),
        "{invite}"
    );
    let bans = get(&mut ada, &format!("/api/servers/{SERVER}/bans")).await;
    assert_eq!(find(&bans, "user_id", EVE)["reason"], "Werbung", "{bans}");
    let joining = get(&mut ada, &format!("/api/servers/{SERVER}/join-requests")).await;
    assert!(joining.to_string().contains("Darf ich?"), "{joining}");
    let joins = get(&mut ada, &format!("/api/servers/{SERVER}/members/joins")).await;
    assert_eq!(
        joins,
        json!([
            {"user_id": ADA, "via": "created", "invite_code": null, "invited_by": null},
            {"user_id": BOB, "via": "invite", "invite_code": "werkstatt",
             "invited_by": {"id": ADA, "name": "Ada"}},
            {"user_id": CARA, "via": "directory", "invite_code": null, "invited_by": null}
        ]),
        "{joins}"
    );
    let audit = get(&mut ada, &format!("/api/servers/{SERVER}/audit")).await;
    let entries = &audit["entries"];
    assert_eq!(entries.as_array().map(Vec::len), Some(2), "{audit}");
    assert_eq!(entries[0]["action"], "member.ban", "{audit}");
    assert_eq!(entries[0]["actor"]["id"], ADA, "{audit}");
    assert_eq!(entries[0]["user"]["id"], EVE, "{audit}");
    assert_eq!(entries[0]["reason"], "Werbung", "{audit}");
    assert_eq!(entries[1]["action"], "role.update", "{audit}");
    assert_eq!(
        entries[1]["target"],
        json!({"id": ROLE, "name": "Stammgäste"}),
        "{audit}"
    );
    assert_eq!(
        entries[1]["changes"],
        json!({"color": {"old": "green", "new": "teal"}}),
        "{audit}"
    );
    // Cara flagged Bob's plan for the moderators.
    let flags = get(&mut ada, &format!("/api/servers/{SERVER}/flags")).await;
    assert_eq!(flags["total"], 1, "{flags}");
    let flag = find(&flags["flags"], "id", FLAG);
    assert_eq!(flag["message_id"], PLAN, "{flag}");
    assert_eq!(flag["reporter"]["id"], CARA, "{flag}");
    assert_eq!(flag["reason"], "spam", "{flag}");
    assert_eq!(flag["details"], "Schon wieder", "{flag}");
    assert_eq!(flag["message_exists"], true, "{flag}");
    assert_eq!(flag["snapshot"]["author"]["name"], "Bob", "{flag}");

    let settings = get(&mut ada, "/api/notification-settings").await;
    let setting = find(&settings, "id", SERVER);
    assert_eq!(setting["level"], "mentions", "{settings}");
    assert_eq!(setting["live"], true, "{settings}");
    assert_eq!(setting["suppress_everyone"], true, "{settings}");
    let privacy = get(&mut ada, "/api/notification-privacy").await;
    assert_eq!(
        privacy,
        json!({"hide_content": true, "reactions": "all", "live_notices": false}),
        "{privacy}"
    );
    // Bob's plan answered Ada: the one message that mentions her.
    let mentions = get(&mut ada, "/api/me/mentions").await;
    let mentions = &mentions["mentions"];
    assert_eq!(mentions.as_array().map(Vec::len), Some(1), "{mentions}");
    assert_eq!(mentions[0]["message"]["id"], PLAN, "{mentions}");
    let notice = get(&mut ada, "/api/notice").await;
    assert_eq!(notice["notice"]["id"], NOTICE, "{notice}");
    assert_eq!(notice["notice"]["kind"], "maintenance", "{notice}");
    assert_eq!(
        notice["notice"]["text_en"], "Maintenance tonight",
        "{notice}"
    );
    // Ada's report about Eve was handled.
    let notices = get(&mut ada, "/api/report-notices").await;
    let handled = find(&notices, "id", REPORT_NOTICE);
    assert_eq!(handled["target_kind"], "account", "{handled}");
    assert_eq!(handled["target_name"], "Eve", "{handled}");
    let inbox = get(&mut ada, "/api/me/operator-messages").await;
    assert_eq!(inbox["unread"], 1, "{inbox}");
    let official = find(&inbox["messages"], "id", OPERATOR_MESSAGE);
    assert_eq!(official["content"], "Willkommen bei Gelabber", "{official}");
    assert_eq!(official["read"], false, "{official}");
    let theme = get(&mut ada, "/api/me/themes").await;
    assert_eq!(
        (theme["active"].clone(), theme["revision"].clone()),
        (json!("light"), json!(3)),
        "{theme}"
    );
}

/// Every table of the previous release's schema has a row of [`ROWS`], or
/// [`NOT_COVERED`] says why not: a new table cannot slip past the upgrade
/// test unnoticed.
#[sqlx::test(migrations = false)]
async fn every_table_of_the_previous_release_gets_a_row(pool: PgPool) {
    let (tag, _, _) = previous_release_with_rows(&pool).await;
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT tablename::text FROM pg_tables WHERE schemaname = 'public' \
         AND tablename <> '_sqlx_migrations' ORDER BY tablename",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let mut empty = Vec::new();
    for table in &tables {
        let has_rows: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT EXISTS (SELECT 1 FROM {table})"
        )))
        .fetch_one(&pool)
        .await
        .unwrap();
        let excused = NOT_COVERED.iter().any(|(name, _)| name == table);
        match (has_rows, excused) {
            (false, false) => empty.push(table.clone()),
            (true, true) => panic!("{table} has rows now; take it off NOT_COVERED"),
            _ => {}
        }
    }
    assert!(
        empty.is_empty(),
        "{tag}'s tables without a row in ROWS: {empty:?}; add one, or say in NOT_COVERED why not"
    );
    for table in ONLY_WRITTEN {
        assert!(
            tables.contains(&(*table).to_owned()),
            "ONLY_WRITTEN names {table}"
        );
    }
    eprintln!(
        "{} tables of {tag}, all with a row; {} of them only written, not read back",
        tables.len(),
        ONLY_WRITTEN.len()
    );
}

/// Two migrations with one number (two branches that each took the next
/// one) pass sqlx's checks, then fail at start: a fresh database meets a
/// duplicate key, a migrated one `VersionMismatch`. Rename the newer file.
#[test]
fn every_migration_has_its_own_number() {
    let migrator = sqlx::migrate!("./migrations");
    let mut seen = std::collections::BTreeMap::new();
    for migration in migrator.migrations.iter() {
        if let Some(other) = seen.insert(migration.version, &migration.description) {
            panic!(
                "migrations {other:?} and {:?} both have number {}; renumber the newer one",
                migration.description, migration.version
            );
        }
    }
}
