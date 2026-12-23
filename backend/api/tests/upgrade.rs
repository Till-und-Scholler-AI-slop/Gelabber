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
use std::collections::HashSet;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use axum::http::header::AUTHORIZATION;
use axum::http::{Method, StatusCode};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};
use sqlx::PgPool;
use sqlx::migrate::Migrator;

use common::{Client, SESSION, authenticator};
use gelabber_api::attachments::cleanup;
use gelabber_api::auth::two_factor::{key::TotpKey, totp};
use gelabber_api::directory::{requests, tags};
use gelabber_api::dms::calls;
use gelabber_api::servers::events;
use gelabber_api::state::AppState;

const PASSWORD: &str = "correct horse";

// Ada owns the server, is an operator, signs in with an authenticator app or
// a passkey, is moving to another address, takes friend requests only from
// people she shares a server with, shows her card only to friends, wears
// the server's tag, keeps it in a folder with a second server of hers, which
// is marked 18+, reads a 12-hour clock and switched off GIFs that play, link
// previews and reactions; Bob is a member with a role and a nickname who still
// has to choose from the roles members pick themselves; Cara signed up through a
// provider, has no password, came in through the directory, picked such a
// role and is timed out; Dora asked to join through a link of Bob's that is
// gone, and is disabled; Eve was declined once, is banned and blocked; Finn's
// account is being deleted; Gus asked to delete his and has two weeks to
// change his mind.
//
// In the server's forum Bob asked a question, which Ada answered, pinned and
// closed; in its media channel she shows a stool. The Stammtisch was marked
// 18+ when Ada confirmed its notice and is a spoiler since; Bob confirmed
// neither. Two evenings are planned in the living room, and one of them has
// begun. Ada and Bob drew on the whiteboard. A bot of Ada's is a member, and
// a timber merchant posts through a webhook. Cara called the group: Ada is in
// the call, Bob did not answer.
const ADA: &str = "00000000-0000-4000-8000-00000000000a";
const BOB: &str = "00000000-0000-4000-8000-00000000000b";
const CARA: &str = "00000000-0000-4000-8000-00000000000c";
const DORA: &str = "00000000-0000-4000-8000-00000000000d";
const EVE: &str = "00000000-0000-4000-8000-00000000000e";
const GUS: &str = "00000000-0000-4000-8000-000000000010";
const BOT: &str = "00000000-0000-4000-8000-000000000011";
const WEBHOOK: &str = "00000000-0000-4000-8000-000000000012";
const SERVER: &str = "00000000-0000-4000-8000-000000000101";
const GARDEN: &str = "00000000-0000-4000-8000-00000000010d";
const RAIL_FOLDER: &str = "00000000-0000-4000-8000-00000000010e";
const CATEGORY: &str = "00000000-0000-4000-8000-000000000102";
const TEXT: &str = "00000000-0000-4000-8000-000000000103";
const VOICE: &str = "00000000-0000-4000-8000-000000000104";
const LIMITED: &str = "00000000-0000-4000-8000-000000000105";
const ROLE: &str = "00000000-0000-4000-8000-000000000106";
const PICKED_ROLE: &str = "00000000-0000-4000-8000-00000000010b";
const VOICE_CATEGORY: &str = "00000000-0000-4000-8000-00000000010c";
const DM: &str = "00000000-0000-4000-8000-000000000107";
const REQUEST_DM: &str = "00000000-0000-4000-8000-000000000108";
const AFK: &str = "00000000-0000-4000-8000-000000000109";
const GROUP: &str = "00000000-0000-4000-8000-00000000010a";
const FORUM: &str = "00000000-0000-4000-8000-00000000010f";
const GALLERY: &str = "00000000-0000-4000-8000-000000000110";
const QUESTION_POST: &str = "00000000-0000-4000-8000-000000000111";
const STOOL_POST: &str = "00000000-0000-4000-8000-000000000112";
const QUESTION_TAG: &str = "00000000-0000-4000-8000-000000000e01";
const TIP_TAG: &str = "00000000-0000-4000-8000-000000000e02";
const GREETING: &str = "00000000-0000-4000-8000-000000000201";
const PLAN: &str = "00000000-0000-4000-8000-000000000202";
const GIF: &str = "00000000-0000-4000-8000-000000000203";
const ORPHAN_REPLY: &str = "00000000-0000-4000-8000-000000000205";
const BOBS_OWN: &str = "00000000-0000-4000-8000-000000000206";
const ENDED_POLL: &str = "00000000-0000-4000-8000-000000000207";
const ENDED_POLL_LINE: &str = "00000000-0000-4000-8000-000000000208";
const VOICE_MESSAGE: &str = "00000000-0000-4000-8000-000000000209";
const GIF_WITH_TEXT: &str = "00000000-0000-4000-8000-00000000020a";
const RUNNING_POLL: &str = "00000000-0000-4000-8000-00000000020b";
const FORWARD: &str = "00000000-0000-4000-8000-00000000020c";
const LOST_FORWARD: &str = "00000000-0000-4000-8000-00000000020d";
const GROUP_RENAMED: &str = "00000000-0000-4000-8000-00000000020e";
const GROUP_QUESTION: &str = "00000000-0000-4000-8000-00000000020f";
const GROUP_ADDED: &str = "00000000-0000-4000-8000-000000000210";
const GROUP_LEFT: &str = "00000000-0000-4000-8000-000000000211";
const CARA_JOINED: &str = "00000000-0000-4000-8000-000000000212";
const QUESTION: &str = "00000000-0000-4000-8000-000000000213";
const ANSWER: &str = "00000000-0000-4000-8000-000000000214";
const DELIVERY: &str = "00000000-0000-4000-8000-000000000216";
const CALL_LINE: &str = "00000000-0000-4000-8000-000000000217";
// Deleted before the upgrade.
const GONE_MESSAGE: &str = "00000000-0000-4000-8000-0000000002ff";
const FILE: &str = "00000000-0000-4000-8000-000000000301";
const SCHEDULED_FILE: &str = "00000000-0000-4000-8000-000000000303";
const FORWARDED_FILE: &str = "00000000-0000-4000-8000-000000000304";
const STOOL_PICTURE: &str = "00000000-0000-4000-8000-000000000305";
// The client's id for the send attempt that wrote Bob's plan.
const PLAN_NONCE: &str = "00000000-0000-4000-8000-000000000601";
const IDEA: &str = "00000000-0000-4000-8000-000000000501";
const PROBLEM: &str = "00000000-0000-4000-8000-000000000502";
const NOTICE: &str = "00000000-0000-4000-8000-000000000701";
const REPORT_NOTICE: &str = "00000000-0000-4000-8000-000000000702";
const FLAG: &str = "00000000-0000-4000-8000-000000000801";
const OPERATOR_MESSAGE: &str = "00000000-0000-4000-8000-000000000901";
const LAST_AVATAR: &str = "00000000-0000-4000-8000-000000000d01";
const FIRST_AVATAR: &str = "00000000-0000-4000-8000-000000000d02";
const PASSKEY: &str = "00000000-0000-4000-8000-000000000a01";
const EMOJI: &str = "00000000-0000-4000-8000-000000000b01";
const SCHEDULED: &str = "00000000-0000-4000-8000-000000000c01";
const SCHEDULED_DM: &str = "00000000-0000-4000-8000-000000000c02";
const SCHEDULED_FAILED: &str = "00000000-0000-4000-8000-000000000c03";
const BEGUN_EVENT: &str = "00000000-0000-4000-8000-000000000f01";
const NEXT_EVENT: &str = "00000000-0000-4000-8000-000000000f02";
const STROKE: &str = "00000000-0000-4000-8000-000000000f11";
const NOTE: &str = "00000000-0000-4000-8000-000000000f12";
const ERASED: &str = "00000000-0000-4000-8000-000000000f13";
/// The link that moves Ada to her new address.
const EMAIL_TOKEN: &str = "e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1";
/// What the programme behind the bot signs in with.
const BOT_TOKEN: &str = "b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0";
/// The end of the webhook's address.
const WEBHOOK_TOKEN: &str = "c4c4c4c4c4c4c4c4c4c4c4c4c4c4c4c4c4c4c4c4c4c4c4c4c4c4c4c4c4c4c4c4";
/// What Ada's authenticator app holds.
const TOTP_SECRET: &[u8] = b"12345678901234567890";

/// The rows, in the previous release's schema. `{hash}` is the accounts'
/// password hash, `{session}` the hash of Ada's session token,
/// `{email_token}`, `{bot_token}` and `{webhook_token}` those of
/// [`EMAIL_TOKEN`], [`BOT_TOKEN`] and [`WEBHOOK_TOKEN`], and `{totp_secret}`
/// [`TOTP_SECRET`] sealed with the test key of `API_TOTP_KEY`. Every table
/// of that schema gets a row (`every_table_of_the_previous_release_gets_a_row`).
///
/// The rows of these tables are only written, not read back: a migration
/// that cannot run on them fails the test (a `NOT NULL` column without a
/// default, say), one that rewrites them lossily does not. A sign-in through
/// `user_identities`, the operator's view of `reports` and `operator_audit`,
/// joining a call under a moderator's mute, a passkey ceremony or device
/// sign-in in its few minutes, and the workers behind the rest are more than
/// this test runs.
/// They are listed in [`ONLY_WRITTEN`].
const ROWS: &str = r#"
INSERT INTO users (id, email, name, password_hash, email_verified_at, locale, bio, pronouns,
                   status_text, accent_color, banner_color, avatar_decoration, friend_code,
                   presence_mode, presence_mode_until, notifications_hide_content,
                   reaction_notices, live_notices, username, username_chosen,
                   username_changed_at, terms_accepted_at, age_confirmed_at, typing_style,
                   message_requests, friend_requests_from, card_friends_only, status_emoji,
                   status_until, name_font, name_color, profile_effect, card_frame,
                   card_tinted, time_format)
VALUES ('00000000-0000-4000-8000-00000000000a', 'ada@example.test', 'Ada', '{hash}', now(), 'en',
        'Baut Möbel', 'sie/ihr', 'In der Werkstatt', '#336699', '#996633', 'ring', 'ABCD-EFGH',
        'dnd', now() + interval '1 hour', true, 'all', false, 'ada', true,
        ARRAY[now() - interval '2 days'], now() - interval '90 days', now() - interval '90 days',
        'pulse', false, 'servers', true, '🔨', now() + interval '1 hour', 'italic', 'violet',
        'stars', 'double', true, 'h12');
INSERT INTO users (id, email, name, password_hash, email_verified_at, locale, username, bio)
VALUES ('00000000-0000-4000-8000-00000000000b', 'bob@example.test', 'Bob', '{hash}', now(), 'de',
        'bob1', repeat('Hobel', 60));
INSERT INTO users (id, email, name, email_verified_at, locale, last_seen_on, retention_delete_on,
                   retention_mails, username)
VALUES ('00000000-0000-4000-8000-00000000000c', 'cara@example.test', 'Cara', now(), 'de',
        current_date - 400, current_date + 30, 1, 'cara1');
INSERT INTO users (id, email, name, password_hash, disabled_at, disabled_reason, disabled_until,
                   username)
VALUES ('00000000-0000-4000-8000-00000000000d', 'dora@example.test', 'Dora', '{hash}', now(), 'Spam',
        now() + interval '30 days', 'dora1');
INSERT INTO users (id, email, name, password_hash, deleted_at, username)
VALUES ('00000000-0000-4000-8000-00000000000f', 'finn@example.test', 'Finn', '{hash}', now(),
        'finn1');
INSERT INTO users (id, email, name, password_hash, username)
VALUES ('00000000-0000-4000-8000-00000000000e', 'eve@example.test', 'Eve', '{hash}', 'eve1');
INSERT INTO users (id, email, name, password_hash, email_verified_at, username, deactivated_at,
                   deletion_due_at, deletion_keep_messages)
VALUES ('00000000-0000-4000-8000-000000000010', 'gus@example.test', 'Gus', '{hash}', now(), 'gus1',
        now() - interval '1 day', now() + interval '13 days', true);
INSERT INTO user_avatar_history (user_id, file, replaced_at) VALUES
  ('00000000-0000-4000-8000-00000000000a', '00000000-0000-4000-8000-000000000d02',
   now() - interval '9 days'),
  ('00000000-0000-4000-8000-00000000000a', '00000000-0000-4000-8000-000000000d01',
   now() - interval '2 days');
INSERT INTO released_usernames (username, user_id, released_at)
VALUES ('ada.werkstatt', '00000000-0000-4000-8000-00000000000a', now() - interval '2 days');
INSERT INTO sessions (token_hash, user_id, expires_at, device_client, device_os, device_version)
VALUES ('\x{session}', '00000000-0000-4000-8000-00000000000a', now() + interval '1 hour', 'firefox',
        'linux', '133');
INSERT INTO account_devices_seen (user_id, client, os, last_seen_at, new_at) VALUES
  ('00000000-0000-4000-8000-00000000000a', 'firefox', 'linux', now(), NULL),
  ('00000000-0000-4000-8000-00000000000b', 'safari', 'macos', now() - interval '20 days',
   now() - interval '30 days');
INSERT INTO account_tokens (token_hash, user_id, purpose, expires_at, new_email) VALUES
  ('\x01', '00000000-0000-4000-8000-00000000000b', 'reset_password', now() + interval '1 hour', NULL),
  ('\x{email_token}', '00000000-0000-4000-8000-00000000000a', 'change_email',
   now() + interval '1 hour', 'ada@werkstatt.test');
INSERT INTO user_totp (user_id, secret_enc, created_at, confirmed_at, last_step)
VALUES ('00000000-0000-4000-8000-00000000000a', '\x{totp_secret}', now() - interval '10 days',
        now() - interval '10 days', NULL);
INSERT INTO user_recovery_codes (user_id, code_hash, used_at) VALUES
  ('00000000-0000-4000-8000-00000000000a', '\x06', NULL),
  ('00000000-0000-4000-8000-00000000000a', '\x0a', now() - interval '3 days');
INSERT INTO user_passkeys (id, user_id, credential_id, name, credential, created_at, last_used_at)
VALUES ('00000000-0000-4000-8000-000000000a01', '00000000-0000-4000-8000-00000000000a',
        '\xd705fbde912d432e465cb564f651ce54', 'YubiKey',
        '{"cred": {"cred": {"key": {"EC_EC2": {"x": "84C4OJKUhEelbLL_Vt6QR_e26yL9udqJBO_CVmNhpPM", "y": "_qQFea54hhCXBjgRYMsBe760yqcEDcX7YsCLbasB7LQ", "curve": "SECP256R1"}}, "type_": "ES256"}, "counter": 4, "cred_id": "1wX73pEtQy5GXLVk9lHOVA", "extensions": {"appid": "NotRequested", "cred_props": "Ignored", "cred_protect": "Ignored", "hmac_create_secret": "NotRequested"}, "transports": null, "attestation": {"data": "None", "metadata": "None"}, "backup_state": false, "user_verified": true, "backup_eligible": false, "attestation_format": "none", "registration_policy": "required"}}',
        now() - interval '5 days', now() - interval '1 day');
INSERT INTO passkey_ceremonies (token_hash, kind, user_id, state, desktop_challenge, expires_at)
VALUES ('\x07', 'desktop', '00000000-0000-4000-8000-00000000000a', NULL, 'challenge',
        now() + interval '5 minutes');
INSERT INTO device_sign_ins (id, code_hash, poll_hash, device_client, device_os, device_version,
                             expires_at, approved_by, approved_at)
VALUES ('00000000-0000-4000-8000-000000000a02', '\x08', '\x09', 'chrome', 'windows', '133',
        now() + interval '1 minute', '00000000-0000-4000-8000-00000000000a', now());
INSERT INTO user_identities (provider, subject, user_id, email)
VALUES ('google', 'cara-sub', '00000000-0000-4000-8000-00000000000c', 'cara@example.test');
INSERT INTO account_themes (user_id, revision, document)
VALUES ('00000000-0000-4000-8000-00000000000a', 3,
        '{"version":1,"revision":3,"active":"light","customThemes":[]}');
INSERT INTO user_display_settings (user_id, autoplay_gifs, link_previews, reactions)
VALUES ('00000000-0000-4000-8000-00000000000a', false, false, false);
INSERT INTO gif_favourites (user_id, slug, gif)
VALUES ('00000000-0000-4000-8000-00000000000a', 'saw',
        '{"provider":"klipy","slug":"saw","title":"Säge","url":"https://static.klipy.com/saw.webp","still":"https://static.klipy.com/saw.jpg","width":220,"height":124}');
INSERT INTO friendships (user_low, user_high)
VALUES ('00000000-0000-4000-8000-00000000000a', '00000000-0000-4000-8000-00000000000b');
INSERT INTO user_nicknames (owner_id, target_id, nickname, updated_at)
VALUES ('00000000-0000-4000-8000-00000000000a', '00000000-0000-4000-8000-00000000000b', 'Bobbi',
        now() - interval '1 day');
INSERT INTO friend_requests (sender_id, recipient_id)
VALUES ('00000000-0000-4000-8000-00000000000c', '00000000-0000-4000-8000-00000000000a');
INSERT INTO user_blocks (blocker_id, blocked_id)
VALUES ('00000000-0000-4000-8000-00000000000a', '00000000-0000-4000-8000-00000000000e');

INSERT INTO servers (id, name, owner_id, member_permissions, created_at, delisted_at,
                     delisted_reason, delisted_until, default_notify_level, banner_url,
                     description, join_approval, join_request_prompt, join_message_required,
                     welcome_text, welcome_updated_at, rules_text, rules_required, rules_version,
                     accent, stats_since)
VALUES ('00000000-0000-4000-8000-000000000101', 'Werkstatt', '00000000-0000-4000-8000-00000000000a', 261180,
        now() - interval '60 days', now(), 'Werbung', now() + interval '7 days',
        'mentions',
        '/api/server-banners/00000000-0000-4000-8000-000000000101/00000000-0000-4000-8000-000000000d05',
        'Holz und Metall', true, 'Was baust du?', true, E'**Willkommen!**\nBitte aufräumen.',
        '2026-12-20T08:00:00Z', 'Seid **nett**.', true, 2, '#8a5a2b',
        -- A Tuesday: this week is the third one counted.
        date_trunc('week', now() AT TIME ZONE 'UTC') AT TIME ZONE 'UTC' - interval '13 days');
INSERT INTO server_members (server_id, user_id, joined_at, joined_via, invite_code, invited_by,
                            last_active_at, nickname, rules_accepted_version,
                            rules_accepted_at) VALUES
  ('00000000-0000-4000-8000-000000000101', '00000000-0000-4000-8000-00000000000a',
   now() - interval '60 days', 'created', NULL, NULL, now(), NULL, 0, NULL),
  ('00000000-0000-4000-8000-000000000101', '00000000-0000-4000-8000-00000000000b',
   now() - interval '50 days', 'invite', 'werkstatt', '00000000-0000-4000-8000-00000000000a',
   now() - interval '40 days', 'Hobelbob', 2, '2026-12-21T08:00:00Z'),
  ('00000000-0000-4000-8000-000000000101', '00000000-0000-4000-8000-00000000000c',
   now() - interval '1 hour', 'directory', NULL, NULL, now(), NULL, NULL, NULL);
UPDATE server_members
SET avatar_url = '/api/server-avatars/00000000-0000-4000-8000-000000000101/00000000-0000-4000-8000-00000000000b/00000000-0000-4000-8000-000000000d03',
    banner_url = '/api/server-banners/00000000-0000-4000-8000-000000000101/00000000-0000-4000-8000-00000000000b/00000000-0000-4000-8000-000000000d04',
    bio = 'Hobelt hier', pronouns = 'er/ihm', role_choice = true
WHERE user_id = '00000000-0000-4000-8000-00000000000b';
-- Ada put the server she joined last first.
INSERT INTO servers (id, name, owner_id, member_permissions, adult)
VALUES ('00000000-0000-4000-8000-00000000010d', 'Garten', '00000000-0000-4000-8000-00000000000a',
        261180, true);
INSERT INTO rail_folders (user_id, id, name, color)
VALUES ('00000000-0000-4000-8000-00000000000a', '00000000-0000-4000-8000-00000000010e', 'Zuhause',
        'lime');
INSERT INTO server_members (server_id, user_id, joined_at, joined_via, rail_position,
                            rail_folder_id)
VALUES ('00000000-0000-4000-8000-00000000010d', '00000000-0000-4000-8000-00000000000a',
        now() - interval '10 days', 'created', 0, '00000000-0000-4000-8000-00000000010e');
UPDATE server_members
SET rail_position = 1, rail_folder_id = '00000000-0000-4000-8000-00000000010e'
WHERE server_id = '00000000-0000-4000-8000-000000000101'
  AND user_id = '00000000-0000-4000-8000-00000000000a';
INSERT INTO server_emoji (id, server_id, name, uploader_id)
VALUES ('00000000-0000-4000-8000-000000000b01', '00000000-0000-4000-8000-000000000101', 'Hobel',
        '00000000-0000-4000-8000-00000000000b');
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
-- The positions are not the order of the ids, which breaks ties.
INSERT INTO categories (id, server_id, name, limited, send_limited, starter_key, position) VALUES
  ('00000000-0000-4000-8000-000000000102', '00000000-0000-4000-8000-000000000101', 'Drinnen',
   true, true, NULL, 1),
  ('00000000-0000-4000-8000-00000000010c', '00000000-0000-4000-8000-000000000101', 'Sprachkanäle',
   false, false, 'voice_channels', 0);
INSERT INTO channels (id, server_id, category_id, name, kind, limited, position) VALUES
  ('00000000-0000-4000-8000-000000000103', '00000000-0000-4000-8000-000000000101',
   '00000000-0000-4000-8000-000000000102', 'allgemein', 'text', false, 2),
  ('00000000-0000-4000-8000-000000000104', '00000000-0000-4000-8000-000000000101',
   '00000000-0000-4000-8000-000000000102', 'Wohnzimmer', 'voice', false, 1),
  ('00000000-0000-4000-8000-000000000105', '00000000-0000-4000-8000-000000000101',
   NULL, 'Stammtisch', 'text', true, 0),
  ('00000000-0000-4000-8000-000000000109', '00000000-0000-4000-8000-000000000101',
   NULL, 'Pause', 'voice', false, 3),
  ('00000000-0000-4000-8000-00000000010f', '00000000-0000-4000-8000-000000000101',
   NULL, 'fragen', 'forum', false, 4),
  ('00000000-0000-4000-8000-000000000110', '00000000-0000-4000-8000-000000000101',
   NULL, 'galerie', 'media', false, 5);
UPDATE channels SET send_limited = true, user_limit = 8, audio_quality = 'music',
                    starter_key = 'living_room'
WHERE id = '00000000-0000-4000-8000-000000000104';
UPDATE channels SET topic = 'Was gerade auf der **Werkbank** liegt'
WHERE id = '00000000-0000-4000-8000-000000000103';
UPDATE channels SET topic = 'Erst suchen, dann **fragen**', require_tag = true
WHERE id = '00000000-0000-4000-8000-00000000010f';
INSERT INTO forum_tags (id, forum_id, name, emoji, position) VALUES
  ('00000000-0000-4000-8000-000000000e01', '00000000-0000-4000-8000-00000000010f', 'Frage', '❓', 1),
  ('00000000-0000-4000-8000-000000000e02', '00000000-0000-4000-8000-00000000010f', 'Tipp', NULL, 0);
UPDATE channels SET content_warning = 'spoiler'
WHERE id = '00000000-0000-4000-8000-000000000105';
INSERT INTO content_acknowledgements (user_id, channel_id, server_id, content_warning) VALUES
  ('00000000-0000-4000-8000-00000000000a', '00000000-0000-4000-8000-000000000105', NULL,
   'adult'),
  ('00000000-0000-4000-8000-00000000000a', NULL, '00000000-0000-4000-8000-00000000010d',
   NULL);
UPDATE servers SET afk_channel_id = '00000000-0000-4000-8000-000000000109', afk_timeout_s = 1800,
                   system_channel_id = '00000000-0000-4000-8000-000000000103'
WHERE id = '00000000-0000-4000-8000-000000000101';
INSERT INTO server_roles (id, server_id, name, color, permissions, position, hoist, mentionable,
                          color2, icon)
VALUES ('00000000-0000-4000-8000-000000000106', '00000000-0000-4000-8000-000000000101',
        'Stammgäste', 'teal', 145413, 1, true, true, 'indigo', '🪚');
INSERT INTO server_roles (id, server_id, name, color, permissions, position, self_assignable,
                          description)
VALUES ('00000000-0000-4000-8000-00000000010b', '00000000-0000-4000-8000-000000000101',
        'Drechsler', 'green', 0, 2, true, 'Hört von neuen Drechselkursen');
INSERT INTO server_member_roles (server_id, user_id, role_id) VALUES
  ('00000000-0000-4000-8000-000000000101', '00000000-0000-4000-8000-00000000000b',
   '00000000-0000-4000-8000-000000000106'),
  ('00000000-0000-4000-8000-000000000101', '00000000-0000-4000-8000-00000000000c',
   '00000000-0000-4000-8000-00000000010b');
INSERT INTO users (id, kind, bot_server_id, email, name, username, webhook) VALUES
  ('00000000-0000-4000-8000-000000000011', 'bot', '00000000-0000-4000-8000-000000000101',
   'bot-00000000-0000-4000-8000-000000000011@bot.invalid', 'Leimuhr', 'leimuhr4711', false),
  ('00000000-0000-4000-8000-000000000012', 'bot', '00000000-0000-4000-8000-000000000101',
   'bot-00000000-0000-4000-8000-000000000012@bot.invalid', 'Holzhandel', 'holzhandel4712',
   true);
INSERT INTO server_members (server_id, user_id, joined_at)
VALUES ('00000000-0000-4000-8000-000000000101', '00000000-0000-4000-8000-000000000011',
        now() - interval '5 days');
INSERT INTO server_member_roles (server_id, user_id, role_id)
VALUES ('00000000-0000-4000-8000-000000000101', '00000000-0000-4000-8000-000000000011',
        '00000000-0000-4000-8000-00000000010b');
INSERT INTO bot_tokens (bot_id, token_hash, created_by, created_at, last_used_at)
VALUES ('00000000-0000-4000-8000-000000000011', '\x{bot_token}',
        '00000000-0000-4000-8000-00000000000a', now() - interval '5 days', now() - interval '1 hour');
INSERT INTO webhooks (id, channel_id, token_hash, token_end, allow_mentions, created_by, created_at)
VALUES ('00000000-0000-4000-8000-000000000012', '00000000-0000-4000-8000-000000000103',
        '\x{webhook_token}', 'c4c4', true, '00000000-0000-4000-8000-00000000000a',
        now() - interval '4 days');
INSERT INTO server_events (id, server_id, channel_id, title, description, starts_at, ends_at,
                           created_by, created_at, notified_at) VALUES
  ('00000000-0000-4000-8000-000000000f01', '00000000-0000-4000-8000-000000000101',
   '00000000-0000-4000-8000-000000000104', 'Werkzeug schärfen', '', now() - interval '30 minutes',
   NULL, '00000000-0000-4000-8000-00000000000a', now() - interval '3 days',
   now() - interval '30 minutes'),
  ('00000000-0000-4000-8000-000000000f02', '00000000-0000-4000-8000-000000000101',
   '00000000-0000-4000-8000-000000000104', 'Drechselabend', 'Bringt **Holz** mit',
   now() + interval '2 days', now() + interval '51 hours',
   '00000000-0000-4000-8000-00000000000a', now() - interval '3 days', NULL);
INSERT INTO server_event_going (event_id, server_id, user_id, created_at) VALUES
  ('00000000-0000-4000-8000-000000000f02', '00000000-0000-4000-8000-000000000101',
   '00000000-0000-4000-8000-00000000000a', now() - interval '1 day'),
  ('00000000-0000-4000-8000-000000000f02', '00000000-0000-4000-8000-000000000101',
   '00000000-0000-4000-8000-00000000000b', now() - interval '2 days');
-- The first element (revision 1) was erased (2) and is forgotten. Ada drew a
-- stroke (3), Bob wrote a note (4) and changed it (5), Ada drew an arrow (6)
-- and erased it (7).
INSERT INTO server_whiteboards (server_id, revision, floor)
VALUES ('00000000-0000-4000-8000-000000000101', 7, 2);
INSERT INTO whiteboard_elements (server_id, id, author_id, kind, data, z, revision, created_at,
                                 deleted_at) VALUES
  ('00000000-0000-4000-8000-000000000101', '00000000-0000-4000-8000-000000000f11',
   '00000000-0000-4000-8000-00000000000a', 'pen',
   '{"color":"accent","size":"m","points":[0,0,40,30]}', 3, 3, now() - interval '3 hours', NULL),
  ('00000000-0000-4000-8000-000000000101', '00000000-0000-4000-8000-000000000f12',
   '00000000-0000-4000-8000-00000000000b', 'note',
   '{"color":"amber","x":120,"y":-40,"text":"Leim kaufen"}', 4, 5, now() - interval '2 hours',
   NULL),
  ('00000000-0000-4000-8000-000000000101', '00000000-0000-4000-8000-000000000f13',
   '00000000-0000-4000-8000-00000000000a', 'arrow', NULL, 6, 7, now() - interval '20 minutes',
   now() - interval '10 minutes');
-- Last week and this one. One of the three who were active last week deleted
-- the account since; Eve was active until she was banned.
INSERT INTO server_stats_weekly (server_id, week, joins, leaves, requests, active_members)
SELECT '00000000-0000-4000-8000-000000000101',
       date_trunc('week', now() AT TIME ZONE 'UTC')::date - ago, joins, leaves, requests, active
FROM (VALUES (7, 4, 2, 5, 3), (0, 1, 1, 1, 3)) AS w (ago, joins, leaves, requests, active);
INSERT INTO server_member_activity (server_id, user_id, week)
SELECT '00000000-0000-4000-8000-000000000101', member::uuid,
       date_trunc('week', now() AT TIME ZONE 'UTC')::date - ago
FROM (VALUES ('00000000-0000-4000-8000-00000000000a', 7),
             ('00000000-0000-4000-8000-00000000000e', 7),
             ('00000000-0000-4000-8000-00000000000a', 0),
             ('00000000-0000-4000-8000-00000000000b', 0),
             ('00000000-0000-4000-8000-00000000000e', 0)) AS w (member, ago);
INSERT INTO channel_stats_weekly (channel_id, week, messages, voice_ms)
SELECT channel::uuid, date_trunc('week', now() AT TIME ZONE 'UTC')::date - ago, messages, voice_ms
FROM (VALUES ('00000000-0000-4000-8000-000000000103', 7, 12, 0),
             ('00000000-0000-4000-8000-000000000103', 0, 5, 0),
             ('00000000-0000-4000-8000-00000000010f', 0, 3, 0),
             ('00000000-0000-4000-8000-000000000110', 0, 1, 0),
             ('00000000-0000-4000-8000-000000000104', 7, 0, 5430500))
     AS w (channel, ago, messages, voice_ms);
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
INSERT INTO invite_roles (invite_code, role_id) VALUES
  ('werkstatt', '00000000-0000-4000-8000-000000000106'),
  ('werkstatt', '00000000-0000-4000-8000-00000000010b');
INSERT INTO server_templates (code, server_id, snapshot, created_at, updated_at)
VALUES ('werkbankwerk', '00000000-0000-4000-8000-000000000101',
        '{"version":1,"member_permissions":["view_channels","send_messages"],"roles":[{"name":"Drechsler","color":"green","color2":null,"icon":null,"description":"Hört von neuen Drechselkursen","permissions":[],"hoist":false,"mentionable":false,"self_assignable":true}],"categories":[{"name":"Sprachkanäle","starter_key":"voice_channels","seen_by":null,"talk_by":null}],"channels":[{"name":"Wohnzimmer","starter_key":"living_room","kind":"voice","category":0,"user_limit":8,"audio_quality":"music","topic":"Freitags ab acht","seen_by":null,"talk_by":[0]},{"name":"fragen","kind":"forum","category":null,"user_limit":null,"audio_quality":"standard","content_warning":"spoiler","require_tag":true,"tags":[{"name":"Frage","emoji":"❓"}],"seen_by":null,"talk_by":null}]}',
        '2026-12-18T08:00:00Z', '2026-12-19T08:00:00Z');
INSERT INTO server_bans (server_id, user_id, banned_by, reason)
VALUES ('00000000-0000-4000-8000-000000000101', '00000000-0000-4000-8000-00000000000e',
        '00000000-0000-4000-8000-00000000000a', 'Werbung');
INSERT INTO server_listings (server_id, listed, language, join_mode, tag, tag_emoji, topic)
VALUES ('00000000-0000-4000-8000-000000000101', true, 'de', 'request', 'Holz', '🪵', 'art');
-- Its trigger queues Ada in server_tag_changes.
UPDATE users SET shown_tag_server_id = '00000000-0000-4000-8000-000000000101'
WHERE id = '00000000-0000-4000-8000-00000000000a';
INSERT INTO server_join_requests (server_id, user_id, message, announced, invite_code, invited_by)
VALUES ('00000000-0000-4000-8000-000000000101', '00000000-0000-4000-8000-00000000000d', 'Darf ich?',
        true, 'spanhandwerk', '00000000-0000-4000-8000-00000000000b');
INSERT INTO server_join_notices (server_id, sent_at)
VALUES ('00000000-0000-4000-8000-000000000101', '2026-12-20T08:00:00Z');
INSERT INTO server_join_decisions (server_id, user_id, decision, decided_by, decided_at) VALUES
  ('00000000-0000-4000-8000-000000000101', '00000000-0000-4000-8000-00000000000e', 'declined',
   '00000000-0000-4000-8000-00000000000a', now() - interval '20 days'),
  ('00000000-0000-4000-8000-000000000101', '00000000-0000-4000-8000-000000000010', 'accepted',
   NULL, now() - interval '3 days');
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
INSERT INTO notification_settings (user_id, scope_kind, scope_id, level, muted, muted_until)
VALUES ('00000000-0000-4000-8000-00000000000a', 'category', '00000000-0000-4000-8000-00000000010c',
        'none', true, now() + interval '7 days');

INSERT INTO messages (id, channel_id, author_id, content, created_at, system)
VALUES ('00000000-0000-4000-8000-000000000212', '00000000-0000-4000-8000-000000000103',
        '00000000-0000-4000-8000-00000000000c', 'Cara', now() - interval '1 hour',
        '{"kind":"member_joined","params":{}}');
INSERT INTO messages (id, channel_id, author_id, content, created_at, webhook_name)
VALUES ('00000000-0000-4000-8000-000000000216', '00000000-0000-4000-8000-000000000103',
        '00000000-0000-4000-8000-000000000012', 'Die Eiche ist da.', now() - interval '20 minutes',
        'Holzlieferung');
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
                         content_type, size_bytes, quota_state, width, height, description,
                         spoiler, shared)
VALUES ('00000000-0000-4000-8000-000000000301', '00000000-0000-4000-8000-000000000202',
        '00000000-0000-4000-8000-000000000103', '00000000-0000-4000-8000-00000000000b',
        'att/00000000-0000-4000-8000-000000000301', 'plan.png', 'image/png', 4096, 'consumed',
        640, 480, 'Der Grundriss', true, true);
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
INSERT INTO link_previews (id, url_hash, url, status, title, image_key, image_width, image_height,
                           author, published_on, theme_color)
VALUES ('00000000-0000-4000-8000-000000000401', sha256('https://example.org/'),
        'https://example.org/', 'ok', 'Beispiel',
        'previews/00000000-0000-4000-8000-000000000401/00000000-0000-4000-8000-000000000402',
        1200, 630, 'Erika Beispiel', '2026-11-30', '#336699');
INSERT INTO link_preview_images (preview_id, position, image_key, width, height) VALUES
  ('00000000-0000-4000-8000-000000000401', 1,
   'previews/00000000-0000-4000-8000-000000000401/00000000-0000-4000-8000-000000000403', 800, 600),
  ('00000000-0000-4000-8000-000000000401', 2,
   'previews/00000000-0000-4000-8000-000000000401/00000000-0000-4000-8000-000000000404', 400, 300);
INSERT INTO message_previews (message_id, preview_id, position)
VALUES ('00000000-0000-4000-8000-000000000202', '00000000-0000-4000-8000-000000000401', 0);
INSERT INTO channel_read_state (user_id, channel_id, membership_at, message_at, created_order, message_id)
SELECT '00000000-0000-4000-8000-00000000000a', channel_id, now() - interval '60 days', created_at,
       created_order, id
FROM messages WHERE id = '00000000-0000-4000-8000-000000000202';

INSERT INTO channels (id, server_id, parent_id, name, kind) VALUES
  ('00000000-0000-4000-8000-000000000111', '00000000-0000-4000-8000-000000000101',
   '00000000-0000-4000-8000-00000000010f', 'Welcher Leim für Eiche?', 'post'),
  ('00000000-0000-4000-8000-000000000112', '00000000-0000-4000-8000-000000000101',
   '00000000-0000-4000-8000-000000000110', '', 'post');
INSERT INTO messages (id, channel_id, author_id, content, created_at) VALUES
  ('00000000-0000-4000-8000-000000000213', '00000000-0000-4000-8000-000000000111',
   '00000000-0000-4000-8000-00000000000b', 'Er soll draußen halten.', now() - interval '2 days'),
  ('00000000-0000-4000-8000-000000000214', '00000000-0000-4000-8000-000000000111',
   '00000000-0000-4000-8000-00000000000a', 'Nimm D4.', now() - interval '1 day'),
  ('00000000-0000-4000-8000-000000000215', '00000000-0000-4000-8000-000000000112',
   '00000000-0000-4000-8000-00000000000a', '', now() - interval '5 hours');
INSERT INTO attachments (id, message_id, channel_id, uploader_id, object_key, filename,
                         content_type, size_bytes, quota_state, width, height)
VALUES ('00000000-0000-4000-8000-000000000305', '00000000-0000-4000-8000-000000000215',
        '00000000-0000-4000-8000-000000000112', '00000000-0000-4000-8000-00000000000a',
        'att/00000000-0000-4000-8000-000000000305', 'hocker.jpg', 'image/jpeg', 8192, 'consumed',
        800, 600);
INSERT INTO posts (channel_id, forum_id, author_id, first_message_id, created_at, last_activity_at,
                   pinned_at, closed_at) VALUES
  ('00000000-0000-4000-8000-000000000111', '00000000-0000-4000-8000-00000000010f',
   '00000000-0000-4000-8000-00000000000b', '00000000-0000-4000-8000-000000000213',
   now() - interval '2 days', now() - interval '1 day', now() - interval '20 hours',
   now() - interval '19 hours'),
  ('00000000-0000-4000-8000-000000000112', '00000000-0000-4000-8000-000000000110',
   '00000000-0000-4000-8000-00000000000a', '00000000-0000-4000-8000-000000000215',
   now() - interval '5 hours', now() - interval '5 hours', NULL, NULL);
INSERT INTO post_tags (post_id, tag_id)
VALUES ('00000000-0000-4000-8000-000000000111', '00000000-0000-4000-8000-000000000e01');
-- Whoever writes in a post follows it and has read it up to there. Ada
-- stopped following the question.
INSERT INTO post_follows (post_id, user_id, server_id, following) VALUES
  ('00000000-0000-4000-8000-000000000111', '00000000-0000-4000-8000-00000000000b',
   '00000000-0000-4000-8000-000000000101', true),
  ('00000000-0000-4000-8000-000000000111', '00000000-0000-4000-8000-00000000000a',
   '00000000-0000-4000-8000-000000000101', false),
  ('00000000-0000-4000-8000-000000000112', '00000000-0000-4000-8000-00000000000a',
   '00000000-0000-4000-8000-000000000101', true);
INSERT INTO channel_read_state (user_id, channel_id, membership_at, message_at, created_order, message_id)
SELECT m.author_id, m.channel_id, sm.joined_at, m.created_at, m.created_order, m.id
FROM messages m JOIN posts p ON p.channel_id = m.channel_id
JOIN server_members sm ON sm.server_id = '00000000-0000-4000-8000-000000000101'
  AND sm.user_id = m.author_id;

INSERT INTO channels (id, name, kind, pair_key)
VALUES ('00000000-0000-4000-8000-000000000107', '', 'dm',
        '00000000-0000-4000-8000-00000000000a:00000000-0000-4000-8000-00000000000b');
INSERT INTO channels (id, name, kind, pair_key, dm_request_by, dm_request_sent)
VALUES ('00000000-0000-4000-8000-000000000108', '', 'dm',
        '00000000-0000-4000-8000-00000000000a:00000000-0000-4000-8000-00000000000c',
        '00000000-0000-4000-8000-00000000000c', 1);
INSERT INTO channel_members (channel_id, user_id, pinned_at, closed_at) VALUES
  ('00000000-0000-4000-8000-000000000107', '00000000-0000-4000-8000-00000000000a',
   now() - interval '1 day', NULL),
  ('00000000-0000-4000-8000-000000000107', '00000000-0000-4000-8000-00000000000b',
   NULL, now() - interval '10 seconds'),
  ('00000000-0000-4000-8000-000000000108', '00000000-0000-4000-8000-00000000000a', NULL, NULL),
  ('00000000-0000-4000-8000-000000000108', '00000000-0000-4000-8000-00000000000c', NULL, NULL);
INSERT INTO messages (channel_id, author_id, content) VALUES
  ('00000000-0000-4000-8000-000000000107', '00000000-0000-4000-8000-00000000000b', 'Kommst du morgen?'),
  ('00000000-0000-4000-8000-000000000108', '00000000-0000-4000-8000-00000000000c', 'Hallo Ada');

INSERT INTO channels (id, name, kind, created_at)
VALUES ('00000000-0000-4000-8000-00000000010a', 'Werkstattrunde', 'group', now() - interval '3 hours');
INSERT INTO channel_members (channel_id, user_id, joined_at, pinned_at) VALUES
  ('00000000-0000-4000-8000-00000000010a', '00000000-0000-4000-8000-00000000000a',
   now() - interval '3 hours', now() - interval '2 hours'),
  ('00000000-0000-4000-8000-00000000010a', '00000000-0000-4000-8000-00000000000c',
   now() - interval '3 hours', NULL),
  ('00000000-0000-4000-8000-00000000010a', '00000000-0000-4000-8000-00000000000b',
   now() - interval '1 hour', NULL);
INSERT INTO messages (id, channel_id, author_id, content, created_at, system) VALUES
  ('00000000-0000-4000-8000-00000000020e', '00000000-0000-4000-8000-00000000010a',
   '00000000-0000-4000-8000-00000000000a', E'Ada\nWerkstattrunde', now() - interval '170 minutes',
   '{"kind":"group_renamed","params":{"by":{"id":"00000000-0000-4000-8000-00000000000a","name":"Ada"},"name":"Werkstattrunde"}}'),
  ('00000000-0000-4000-8000-00000000020f', '00000000-0000-4000-8000-00000000010a',
   '00000000-0000-4000-8000-00000000000c', 'Wer kommt am Samstag?', now() - interval '2 hours', NULL),
  ('00000000-0000-4000-8000-000000000210', '00000000-0000-4000-8000-00000000010a',
   '00000000-0000-4000-8000-00000000000a', E'Ada\nBob', now() - interval '59 minutes',
   '{"kind":"group_added","params":{"by":{"id":"00000000-0000-4000-8000-00000000000a","name":"Ada"},"users":[{"id":"00000000-0000-4000-8000-00000000000b","name":"Bob"}]}}'),
  ('00000000-0000-4000-8000-000000000211', '00000000-0000-4000-8000-00000000010a',
   '00000000-0000-4000-8000-000000000010', 'Gus', now() - interval '30 minutes',
   '{"kind":"group_left","params":{"user":{"id":"00000000-0000-4000-8000-000000000010","name":"Gus"}}}');
-- The server stopped for the upgrade with Cara and Ada in the call.
INSERT INTO conversation_calls (channel_id, started_by, started_at, seen_at)
VALUES ('00000000-0000-4000-8000-00000000010a', '00000000-0000-4000-8000-00000000000c',
        now() - interval '11 minutes', now() - interval '1 minute');
INSERT INTO conversation_call_people (channel_id, user_id, state) VALUES
  ('00000000-0000-4000-8000-00000000010a', '00000000-0000-4000-8000-00000000000c', 'joined'),
  ('00000000-0000-4000-8000-00000000010a', '00000000-0000-4000-8000-00000000000a', 'joined'),
  ('00000000-0000-4000-8000-00000000010a', '00000000-0000-4000-8000-00000000000b', 'ringing');

INSERT INTO messages (id, channel_id, author_id, content, created_at, reply_to, system) VALUES
  ('00000000-0000-4000-8000-000000000207', '00000000-0000-4000-8000-000000000105',
   '00000000-0000-4000-8000-00000000000b', 'Wann räumen wir auf?', now() - interval '2 days', NULL, NULL),
  ('00000000-0000-4000-8000-000000000208', '00000000-0000-4000-8000-000000000105',
   '00000000-0000-4000-8000-00000000000b', E'Wann räumen wir auf?\nSamstag', now() - interval '1 day',
   '00000000-0000-4000-8000-000000000207',
   '{"kind":"poll_ended","params":{"question":"Wann räumen wir auf?","winners":["Samstag"]}}'),
  ('00000000-0000-4000-8000-000000000209', '00000000-0000-4000-8000-000000000105',
   '00000000-0000-4000-8000-00000000000a', '', now() - interval '2 hours', NULL, NULL),
  ('00000000-0000-4000-8000-00000000020b', '00000000-0000-4000-8000-000000000107',
   '00000000-0000-4000-8000-00000000000a', 'Was bringst du mit?', now() - interval '1 hour', NULL, NULL),
  ('00000000-0000-4000-8000-000000000217', '00000000-0000-4000-8000-000000000107',
   '00000000-0000-4000-8000-00000000000a', 'Call from Ada, 12 min', now() - interval '50 minutes', NULL,
   '{"kind":"call","params":{"by":{"id":"00000000-0000-4000-8000-00000000000a","name":"Ada"},"seconds":754,"missed":[]}}');
INSERT INTO messages (id, channel_id, author_id, content, created_at, gif)
VALUES ('00000000-0000-4000-8000-00000000020a', '00000000-0000-4000-8000-000000000105',
        '00000000-0000-4000-8000-00000000000a',
        'Fertig <:Hobel:00000000-0000-4000-8000-000000000b01>', now() - interval '1 hour',
        '{"provider":"klipy","slug":"done","title":"Fertig","url":"https://static.klipy.com/done.webp","width":200,"height":150}');
INSERT INTO message_reactions (message_id, user_id, emoji)
VALUES ('00000000-0000-4000-8000-00000000020a', '00000000-0000-4000-8000-00000000000b',
        '<:Hobel:00000000-0000-4000-8000-000000000b01>');
INSERT INTO polls (message_id, multiple, ends_at, ended_at) VALUES
  ('00000000-0000-4000-8000-000000000207', false, now() - interval '1 day', now() - interval '1 day'),
  ('00000000-0000-4000-8000-00000000020b', true, now() + interval '23 hours', NULL);
INSERT INTO poll_answers (message_id, idx, text) VALUES
  ('00000000-0000-4000-8000-000000000207', 0, 'Freitag'),
  ('00000000-0000-4000-8000-000000000207', 1, 'Samstag'),
  ('00000000-0000-4000-8000-00000000020b', 0, 'Kuchen'),
  ('00000000-0000-4000-8000-00000000020b', 1, 'Kaffee');
INSERT INTO poll_votes (message_id, idx, user_id, sender_only, created_at) VALUES
  ('00000000-0000-4000-8000-000000000207', 1, '00000000-0000-4000-8000-00000000000b', false,
   now() - interval '40 hours'),
  ('00000000-0000-4000-8000-000000000207', 1, '00000000-0000-4000-8000-00000000000a', false,
   now() - interval '30 hours'),
  ('00000000-0000-4000-8000-00000000020b', 0, '00000000-0000-4000-8000-00000000000a', false, now()),
  ('00000000-0000-4000-8000-00000000020b', 1, '00000000-0000-4000-8000-00000000000a', false, now()),
  ('00000000-0000-4000-8000-00000000020b', 1, '00000000-0000-4000-8000-00000000000b', true, now());
INSERT INTO scheduled_messages (id, author_id, channel_id, server_name, channel_name, content,
                                reply_to, reply_mention, send_at, next_attempt, state, failure,
                                failed_at) VALUES
  ('00000000-0000-4000-8000-000000000c01', '00000000-0000-4000-8000-00000000000a',
   '00000000-0000-4000-8000-000000000103', 'Werkstatt', 'allgemein', 'Die Einkaufsliste',
   '00000000-0000-4000-8000-000000000202', false, now() + interval '1 day', now() + interval '1 day',
   'scheduled', NULL, NULL),
  ('00000000-0000-4000-8000-000000000c02', '00000000-0000-4000-8000-00000000000a',
   '00000000-0000-4000-8000-000000000107', NULL, NULL, 'Alles Gute!', NULL, true,
   now() + interval '2 days', now() + interval '2 days', 'scheduled', NULL, NULL),
  ('00000000-0000-4000-8000-000000000c03', '00000000-0000-4000-8000-00000000000a',
   NULL, 'Werkstatt', 'Lager', 'Das Lager ist leer', NULL, true,
   now() - interval '1 day', now() - interval '1 day', 'failed', 'no_access', now() - interval '1 day');
INSERT INTO attachments (id, message_id, channel_id, uploader_id, object_key, filename,
                         content_type, size_bytes, quota_state, voice, duration_ms, waveform,
                         scheduled_id) VALUES
  ('00000000-0000-4000-8000-000000000302', '00000000-0000-4000-8000-000000000209',
   '00000000-0000-4000-8000-000000000105', '00000000-0000-4000-8000-00000000000a',
   'att/00000000-0000-4000-8000-000000000302', 'voice.ogg', 'audio/ogg', 2048, 'consumed',
   true, 4200, decode(repeat('40ff', 32), 'hex'), NULL),
  ('00000000-0000-4000-8000-000000000303', NULL,
   '00000000-0000-4000-8000-000000000103', '00000000-0000-4000-8000-00000000000a',
   'att/00000000-0000-4000-8000-000000000303', 'liste.pdf', 'application/pdf', 1024, 'consumed',
   false, NULL, NULL, '00000000-0000-4000-8000-000000000c01');

INSERT INTO messages (id, channel_id, author_id, content, created_at, forward_channel_id,
                      forward_message_id, forward_created_at)
SELECT '00000000-0000-4000-8000-00000000020c', '00000000-0000-4000-8000-000000000107',
       '00000000-0000-4000-8000-00000000000a', content, now() - interval '2 minutes', channel_id, id,
       created_at
FROM messages WHERE id = '00000000-0000-4000-8000-000000000202';
INSERT INTO messages (id, channel_id, author_id, content, created_at, forward_channel_id,
                      forward_message_id, forward_created_at)
VALUES ('00000000-0000-4000-8000-00000000020d', '00000000-0000-4000-8000-000000000107',
        '00000000-0000-4000-8000-00000000000b', 'Das Lager zieht um', now() - interval '1 minute',
        '00000000-0000-4000-8000-0000000001ff', '00000000-0000-4000-8000-0000000002fe',
        '2026-12-01T08:00:00Z');
INSERT INTO attachments (id, message_id, channel_id, uploader_id, object_key, filename,
                         content_type, size_bytes, quota_state, width, height, description,
                         spoiler, shared)
VALUES ('00000000-0000-4000-8000-000000000304', '00000000-0000-4000-8000-00000000020c',
        '00000000-0000-4000-8000-000000000107', '00000000-0000-4000-8000-00000000000a',
        'att/00000000-0000-4000-8000-000000000301', 'plan.png', 'image/png', 4096, 'unused',
        640, 480, 'Der Grundriss', true, true);
INSERT INTO attachment_releases (object_key, retain_until, picture) VALUES
  ('att/00000000-0000-4000-8000-000000000301', now() + interval '1 day', true),
  ('att/00000000-0000-4000-8000-0000000003ff', now() + interval '1 day', true);
INSERT INTO message_pins (message_id, channel_id, pinned_by, pinned_at) VALUES
  ('00000000-0000-4000-8000-000000000201', '00000000-0000-4000-8000-000000000103',
   '00000000-0000-4000-8000-00000000000a', now() - interval '4 minutes'),
  ('00000000-0000-4000-8000-000000000202', '00000000-0000-4000-8000-000000000103',
   '00000000-0000-4000-8000-00000000000b', now() - interval '3 minutes'),
  ('00000000-0000-4000-8000-000000000203', '00000000-0000-4000-8000-000000000103',
   NULL, now() - interval '2 minutes'),
  ('00000000-0000-4000-8000-00000000020b', '00000000-0000-4000-8000-000000000107',
   '00000000-0000-4000-8000-00000000000a', now() - interval '1 minute');
INSERT INTO pin_views (user_id, channel_id, seen_at)
VALUES ('00000000-0000-4000-8000-00000000000a', '00000000-0000-4000-8000-000000000103',
        now() - interval '1 minute');
INSERT INTO bookmarks (user_id, message_id, remind_at, reminded_at, created_at) VALUES
  ('00000000-0000-4000-8000-00000000000a', '00000000-0000-4000-8000-000000000202',
   now() + interval '1 day', NULL, now() - interval '3 minutes'),
  ('00000000-0000-4000-8000-00000000000a', '00000000-0000-4000-8000-00000000020d',
   now() - interval '30 seconds', now() - interval '29 seconds', now() - interval '1 minute'),
  ('00000000-0000-4000-8000-00000000000a', '00000000-0000-4000-8000-0000000002ff',
   NULL, NULL, now() - interval '2 hours');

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
INSERT INTO account_exports (user_id, state, finished_at, options, failure)
VALUES ('00000000-0000-4000-8000-00000000000b', 'failed', now(), '{"files": false}', 'too_large');
INSERT INTO gateway_outbox (id, channel_id, server_id, target_user, kind) VALUES
  (1, '00000000-0000-4000-8000-000000000103', '00000000-0000-4000-8000-000000000101', NULL, 'c'),
  (2, '00000000-0000-4000-8000-00000000010a', '00000000-0000-4000-8000-00000000010a',
   '00000000-0000-4000-8000-00000000000b', 'group');
INSERT INTO oidc_flows (state_hash, provider, purpose, nonce, pkce_verifier, binding_hash, expires_at,
                        restore)
VALUES ('\x02', 'google', 'sign_in', 'nonce', 'verifier', '\x04', now() + interval '10 minutes',
        true);
INSERT INTO oidc_results (code_hash, provider, subject, email, email_verified, purpose, binding_hash,
                          expires_at, restore)
VALUES ('\x03', 'google', 'cara-sub', 'cara@example.test', true, 'sign_in', '\x05',
        now() + interval '1 minute', true);
INSERT INTO operator_audit (operator_email, action, target_server, detail)
VALUES ('lena@example.test', 'servers.block', '00000000-0000-4000-8000-000000000101', '{"reason":"Test"}');
INSERT INTO feedback (id, kind, user_id, client, os, app_version, locale, page, body, status)
VALUES ('00000000-0000-4000-8000-000000000501', 'idea', '00000000-0000-4000-8000-00000000000a',
        'web', 'linux', '0.13.1', 'de', '/', 'Dunkler Modus für Holz', 'open');
INSERT INTO feedback (id, kind, user_id, client, os, app_version, locale, page, body, diagnostics)
VALUES ('00000000-0000-4000-8000-000000000502', 'problem', '00000000-0000-4000-8000-00000000000b',
        'desktop', 'macos', '0.25.0', 'de', '/', 'Der Ton bricht ab',
        '{"note":"a\u0000b","samples":[{"rttMs":1e300}]}');
INSERT INTO feedback_messages (feedback_id, author_kind, body, mail_state)
VALUES ('00000000-0000-4000-8000-000000000501', 'operator', 'Danke!', 'sent');
INSERT INTO beta_invitations (code, email)
VALUES ('BETA-0001', 'frank@example.test');
INSERT INTO operator_notices (id, kind, text_de, text_en, ends_at, created_by)
VALUES ('00000000-0000-4000-8000-000000000701', 'maintenance', 'Wartung heute Abend',
        'Maintenance tonight', now() + interval '1 day', '00000000-0000-4000-8000-00000000000a');
INSERT INTO operator_preferences (user_id, report_mail, report_mail_at, profile_badge)
VALUES ('00000000-0000-4000-8000-00000000000a', false, now() - interval '1 day', true);
INSERT INTO operator_messages (id, user_id, content, sent_by_email)
VALUES ('00000000-0000-4000-8000-000000000901', '00000000-0000-4000-8000-00000000000a',
        'Willkommen bei Gelabber', 'system');
"#;

/// Tables whose rows [`ROWS`] writes but the test does not read back.
const ONLY_WRITTEN: &[&str] = &[
    "account_exports",
    "beta_invitations",
    "device_sign_ins",
    "gateway_outbox",
    "oidc_flows",
    "oidc_results",
    "operator_audit",
    "passkey_ceremonies",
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
pub(crate) fn up_to(last: i64) -> Migrator {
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
    let session = hex(&gelabber_api::token::hash(&token));
    let ada = ADA.parse().unwrap();
    let totp_secret = TotpKey::parse(authenticator::KEY)
        .unwrap()
        .seal(ada, TOTP_SECRET);
    let rows = ROWS
        .replace("{hash}", &hash)
        .replace("{session}", &session)
        .replace(
            "{email_token}",
            &hex(&gelabber_api::token::hash(EMAIL_TOKEN)),
        )
        .replace("{bot_token}", &hex(&gelabber_api::token::hash(BOT_TOKEN)))
        .replace(
            "{webhook_token}",
            &hex(&gelabber_api::token::hash(WEBHOOK_TOKEN)),
        )
        .replace("{totp_secret}", &hex(&totp_secret));
    sqlx::raw_sql(sqlx::AssertSqlSafe(rows))
        .execute(pool)
        .await
        .unwrap_or_else(|err| panic!("rows in {tag}'s schema: {err}"));
    (tag, last, token)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// As a client of the previous release asks: it knows forums.
async fn get(client: &mut Client, path: &str) -> Value {
    let res = client
        .send_with(Method::GET, path, None, |request| {
            let known = std::mem::take(request);
            *request = known.header("x-gelabber-knows", "forums");
        })
        .await;
    assert_eq!(res.status, StatusCode::OK, "{path}: {}", res.body);
    res.body
}

fn ids_of(list: &Value) -> Vec<&Value> {
    list.as_array()
        .unwrap_or_else(|| panic!("not a list: {list}"))
        .iter()
        .map(|item| &item["id"])
        .collect()
}

fn find<'a>(list: &'a Value, key: &str, value: &str) -> &'a Value {
    list.as_array()
        .unwrap_or_else(|| panic!("not a list: {list}"))
        .iter()
        .find(|item| item[key] == value)
        .unwrap_or_else(|| panic!("no {key} = {value} in {list}"))
}

/// The test announces the queued tag and ends the call itself: no app's
/// worker may do it first.
fn state(pool: &PgPool) -> AppState {
    let mut state = common::state(pool.clone());
    state.workers.server_tags = None;
    state.workers.calls = None;
    state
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

    // Ada's session from before the upgrade still holds. GIFs are on only
    // with a key; listing the favourites asks Klipy nothing.
    let mut adas_server = common::state_with(pool.clone(), &[("KLIPY_API_KEY", "unused")]);
    adas_server.workers.server_tags = None;
    adas_server.workers.calls = None;
    adas_server.directory = true;
    adas_server.operators = Arc::new(HashSet::from(["ada@example.test".to_owned()]));
    let mut ada = Client::from_state(adas_server);
    ada.jar.insert(SESSION.to_owned(), token);
    let me = get(&mut ada, "/api/me").await;
    assert_eq!(me["id"], ADA, "{me}");
    assert_eq!(me["username"], "ada", "{me}");
    assert_eq!(me["username_chosen"], true, "{me}");
    assert_eq!(me["locale"], "en", "{me}");
    assert_eq!(me["time_format"], "h12", "{me}");
    assert_eq!(me["pronouns"], "sie/ihr", "{me}");
    assert_eq!(me["accent_color"], "#336699", "{me}");
    assert_eq!(me["bio"], "Baut Möbel", "{me}");
    assert_eq!(me["status_text"], "In der Werkstatt", "{me}");
    assert_eq!(me["banner_color"], "#996633", "{me}");
    assert_eq!(me["avatar_decoration"], "ring", "{me}");
    assert_eq!(me["status_emoji"], "🔨", "{me}");
    assert!(me["status_until"].is_string(), "{me}");
    assert_eq!(me["name_font"], "italic", "{me}");
    assert_eq!(me["name_color"], "violet", "{me}");
    assert_eq!(me["profile_effect"], "stars", "{me}");
    assert_eq!(me["card_frame"], "double", "{me}");
    assert_eq!(me["card_tinted"], true, "{me}");
    // The pictures she replaced, the last one first.
    let avatars = get(&mut ada, "/api/me/avatars").await;
    assert_eq!(avatars.as_array().map(Vec::len), Some(2), "{avatars}");
    for (avatar, file) in [(&avatars[0], LAST_AVATAR), (&avatars[1], FIRST_AVATAR)] {
        assert_eq!(avatar["file"], file, "{avatars}");
        assert_eq!(
            avatar["url"],
            format!("/api/avatars/{ADA}/{file}"),
            "{avatars}"
        );
        assert!(avatar["replaced_at"].is_string(), "{avatars}");
    }
    let presence = get(&mut ada, "/api/me/presence").await;
    assert_eq!(presence["mode"], "dnd", "{presence}");
    assert!(presence["until"].is_string(), "{presence}");
    let typing = get(&mut ada, "/api/me/typing-style").await;
    assert_eq!(typing["style"], "pulse", "{typing}");
    let display = get(&mut ada, "/api/me/display-settings").await;
    assert_eq!(
        display,
        json!({"autoplay_gifs": false, "link_previews": false, "reactions": false}),
        "{display}"
    );
    let favourites = get(&mut ada, "/api/gifs/favourites").await;
    assert_eq!(
        favourites["gifs"],
        json!([{"provider": "klipy", "slug": "saw", "title": "Säge", "width": 220, "height": 124,
                "url": "https://static.klipy.com/saw.webp",
                "still": "https://static.klipy.com/saw.jpg"}]),
        "{favourites}"
    );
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
    assert_eq!(sessions["sessions"][0]["version"], "133", "{sessions}");
    // She signs in with an authenticator app, or with her security key.
    let methods = get(&mut ada, "/api/auth/methods").await;
    let two_factor = &methods["two_factor"];
    assert!(two_factor["since"].is_string(), "{methods}");
    assert_eq!(two_factor["recovery_codes_left"], 1, "{methods}");
    let passkey = find(&methods["passkeys"]["registered"], "id", PASSKEY);
    assert_eq!(passkey["name"], "YubiKey", "{passkey}");
    assert!(passkey["last_used_at"].is_string(), "{passkey}");
    // The secret opens with the key it was sealed with: her app's code
    // signs her in on another device.
    let mut with_key = state(&pool);
    authenticator::available(&mut with_key);
    let mut laptop = Client::from_state(with_key);
    laptop.bootstrap().await;
    let body = json!({ "email": "ada@example.test", "password": PASSWORD, "mfa": true });
    let res = laptop
        .send(Method::POST, "/api/auth/login", Some(body))
        .await;
    assert_eq!(res.body["mfa_required"], true, "{}", res.body);
    let code = totp::code_at(TOTP_SECRET, totp::step_at(chrono::Utc::now().timestamp()));
    let body = json!({ "ticket": res.body["ticket"], "code": code });
    let res = laptop
        .send(Method::POST, "/api/auth/login/mfa", Some(body))
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["user"]["id"], ADA, "{}", res.body);

    // Bob signs in with his password.
    let mut bob = Client::from_state(state(&pool));
    bob.bootstrap().await;
    let res = bob.login("bob@example.test", PASSWORD).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    // He had signed in from his Mac before; this device is new to him.
    let sessions = get(&mut bob, "/api/auth/sessions").await;
    assert_eq!(sessions["sessions"][0]["new"], true, "{sessions}");
    // His export without the files was too large.
    let export = get(&mut bob, "/api/me/export").await;
    let export = &export["export"];
    assert_eq!(export["state"], "failed", "{export}");
    assert_eq!(export["failure"], "too_large", "{export}");
    assert_eq!(
        export["options"],
        json!({"account": true, "messages": true, "files": false, "servers": true}),
        "{export}"
    );
    // Others see Ada under the username she chose; the one she gave up
    // is still hers for a month.
    let profile = get(&mut bob, &format!("/api/users/{ADA}")).await;
    assert_eq!(profile["username"], "ada", "{profile}");
    // As her friend he reads the whole card.
    assert_eq!(profile["bio"], "Baut Möbel", "{profile}");
    assert_eq!(profile["status_emoji"], "🔨", "{profile}");
    // His own about text is as long as one may be.
    let profile = get(&mut ada, &format!("/api/users/{BOB}")).await;
    assert_eq!(profile["bio"], "Hobel".repeat(60), "{profile}");
    let res = bob
        .send(
            Method::PATCH,
            "/api/me",
            Some(json!({ "username": "ada.werkstatt" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(
        res.body["fields"],
        json!({"username": "taken"}),
        "{}",
        res.body
    );
    // Dora's account is disabled for a month, and she hears why.
    let mut dora = Client::from_state(state(&pool));
    dora.bootstrap().await;
    let res = dora.login("dora@example.test", PASSWORD).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    assert_eq!(res.body["error"], "account_disabled", "{}", res.body);
    assert_eq!(res.body["reason"], "Spam", "{}", res.body);
    assert!(res.body["until"].is_string(), "{}", res.body);
    // Gus's account waits for its deletion; signing in restores it.
    let mut gus = Client::from_state(state(&pool));
    gus.bootstrap().await;
    let res = gus.login("gus@example.test", PASSWORD).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    assert_eq!(res.body["error"], "account_deactivated", "{}", res.body);
    assert_eq!(
        res.body["message"], "This account is scheduled for deletion.",
        "{}",
        res.body
    );
    assert!(res.body["until"].is_string(), "{}", res.body);
    let body = json!({ "email": "gus@example.test", "password": PASSWORD, "restore": true });
    let res = gus.send(Method::POST, "/api/auth/login", Some(body)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    // Her servers in the order she gave them, both in her folder.
    let servers = get(&mut ada, "/api/servers").await;
    assert_eq!(ids_of(&servers), [GARDEN, SERVER], "{servers}");
    for server in servers.as_array().unwrap() {
        assert_eq!(
            server["rail_folder"],
            json!({"id": RAIL_FOLDER, "name": "Zuhause", "color": "lime"}),
            "{server}"
        );
    }
    // The garden is marked 18+, which she confirmed.
    assert_eq!(servers[0]["adult"], true, "{servers}");
    assert_eq!(servers[0]["adult_notice"], false, "{servers}");

    let server = get(&mut ada, &format!("/api/servers/{SERVER}")).await;
    let channels = &server["channels"];
    // In the order the managers gave them.
    assert_eq!(
        ids_of(channels),
        [LIMITED, VOICE, TEXT, AFK, FORUM, GALLERY],
        "{channels}"
    );
    assert_eq!(
        ids_of(&server["categories"]),
        [VOICE_CATEGORY, CATEGORY],
        "{server}"
    );
    for (id, name, kind, category) in [
        (TEXT, "allgemein", "text", Value::from(CATEGORY)),
        (VOICE, "Wohnzimmer", "voice", Value::from(CATEGORY)),
        (LIMITED, "Stammtisch", "text", Value::Null),
        (AFK, "Pause", "voice", Value::Null),
        (FORUM, "fragen", "forum", Value::Null),
        (GALLERY, "galerie", "media", Value::Null),
    ] {
        let channel = find(channels, "id", id);
        assert_eq!(channel["name"], name, "{channel}");
        assert_eq!(channel["kind"], kind, "{channel}");
        assert_eq!(channel["category_id"], category, "{channel}");
    }
    let role = find(&server["roles"], "id", ROLE);
    assert_eq!(role["name"], "Stammgäste", "{role}");
    assert_eq!(role["color"], "teal", "{role}");
    assert_eq!(role["color2"], "indigo", "{role}");
    assert_eq!(role["icon"], "🪚", "{role}");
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
    let picked = find(&server["roles"], "id", PICKED_ROLE);
    assert_eq!(picked["self_assignable"], true, "{picked}");
    assert_eq!(
        picked["description"], "Hört von neuen Drechselkursen",
        "{picked}"
    );
    assert_eq!(role["self_assignable"], false, "{role}");
    let member = find(&server["members"], "user_id", BOB);
    assert_eq!(member["role_ids"], json!([ROLE]), "{member}");
    assert_eq!(member["name"], "Bob", "{member}");
    assert_eq!(member["nickname"], "Hobelbob", "{member}");
    // What he shows in this server in place of his account's values.
    let avatar = format!("/api/server-avatars/{SERVER}/{BOB}/00000000-0000-4000-8000-000000000d03");
    assert_eq!(member["server_avatar_url"], avatar, "{member}");
    let card = get(&mut ada, &format!("/api/users/{BOB}?server={SERVER}")).await;
    assert_eq!(
        card["server_profile"],
        json!({
            "nickname": "Hobelbob",
            "avatar_url": avatar,
            "banner_url": format!(
                "/api/server-banners/{SERVER}/{BOB}/00000000-0000-4000-8000-000000000d04"
            ),
            "bio": "Hobelt hier",
            "pronouns": "er/ihm"
        }),
        "{card}"
    );
    let cara = find(&server["members"], "user_id", CARA);
    assert!(cara["nickname"].is_null(), "{cara}");
    assert_eq!(cara["role_ids"], json!([PICKED_ROLE]), "{cara}");
    assert!(cara["timeout_until"].is_string(), "{cara}");
    assert_eq!(find(channels, "id", LIMITED)["role_ids"], json!([ROLE]));
    assert_eq!(find(channels, "id", LIMITED)["limited"], true);
    assert_eq!(find(channels, "id", LIMITED)["member_ids"], json!([BOB]));
    // Only the role speaks in the living room.
    let voice = find(channels, "id", VOICE);
    assert_eq!(voice["send_limited"], true, "{voice}");
    assert_eq!(voice["send_role_ids"], json!([ROLE]), "{voice}");
    // It takes eight people and sends music; the channel for idle members
    // has what a voice channel starts with.
    assert_eq!(voice["user_limit"], 8, "{voice}");
    assert_eq!(voice["audio_quality"], "music", "{voice}");
    assert!(voice["topic"].is_null(), "{voice}");
    assert!(voice["content_warning"].is_null(), "{voice}");
    let text = find(channels, "id", TEXT);
    assert_eq!(
        text["topic"], "Was gerade auf der **Werkbank** liegt",
        "{text}"
    );
    let forum = find(channels, "id", FORUM);
    assert_eq!(forum["topic"], "Erst suchen, dann **fragen**", "{forum}");
    assert_eq!(forum["require_tag"], true, "{forum}");
    assert_eq!(
        forum["tags"],
        json!([{"id": TIP_TAG, "name": "Tipp", "emoji": null},
               {"id": QUESTION_TAG, "name": "Frage", "emoji": "❓"}]),
        "{forum}"
    );
    // Nobody renamed it: each reader sees its name in their own language.
    assert_eq!(voice["starter_key"], "living_room", "{voice}");
    let afk = find(channels, "id", AFK);
    assert!(afk["user_limit"].is_null(), "{afk}");
    assert_eq!(afk["audio_quality"], "standard", "{afk}");
    assert_eq!(server["afk_channel_id"], AFK, "{server}");
    assert_eq!(server["afk_timeout_s"], 1800, "{server}");
    assert_eq!(server["system_channel_id"], TEXT, "{server}");
    assert_eq!(
        server["banner_url"],
        format!("/api/server-banners/{SERVER}/00000000-0000-4000-8000-000000000d05"),
        "{server}"
    );
    assert_eq!(server["description"], "Holz und Metall", "{server}");
    assert_eq!(server["join_approval"], true, "{server}");
    assert_eq!(
        server["welcome"],
        json!({"text": "**Willkommen!**\nBitte aufräumen.",
               "updated_at": "2026-12-20T08:00:00Z"}),
        "{server}"
    );
    assert_eq!(
        server["rules"],
        json!({"text": "Seid **nett**.", "required": true, "version": 2}),
        "{server}"
    );
    assert_eq!(server["needs_rules"], false, "{server}");
    // Ada confirmed the Stammtisch when it was 18+: she is not asked again
    // now that it is a spoiler.
    let warning = &find(channels, "id", LIMITED)["content_warning"];
    assert_eq!(warning, "spoiler", "{channels}");
    assert_eq!(server["channel_notices"], json!([]), "{server}");
    assert_eq!(server["adult"], false, "{server}");
    assert_eq!(server["accent"], "#8a5a2b", "{server}");
    let starter = find(&server["categories"], "id", VOICE_CATEGORY);
    assert_eq!(starter["name"], "Sprachkanäle", "{starter}");
    assert_eq!(starter["starter_key"], "voice_channels", "{starter}");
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
    let emoji = find(&server["emoji"], "id", EMOJI);
    assert_eq!(emoji["name"], "Hobel", "{emoji}");
    assert_eq!(emoji["uploader_id"], BOB, "{emoji}");
    let listing = get(&mut ada, &format!("/api/servers/{SERVER}/listing")).await;
    assert_eq!(listing["listed"], true, "{listing}");
    assert_eq!(listing["description"], "Holz und Metall", "{listing}");
    assert_eq!(listing["topic"], "art", "{listing}");
    assert_eq!(listing["request_prompt"], "Was baust du?", "{listing}");
    assert_eq!(listing["message_required"], true, "{listing}");
    assert_eq!(listing["tag"], "Holz", "{listing}");
    assert_eq!(listing["tag_emoji"], "🪵", "{listing}");
    // The operator took it out of the directory for a week.
    assert_eq!(listing["delisted"], true, "{listing}");
    assert_eq!(listing["delisting"]["reason"], "Werbung", "{listing}");
    assert!(listing["delisting"]["until"].is_string(), "{listing}");
    // Ada's choice of its tag stands, though nobody sees the tag meanwhile.
    let worn = get(&mut ada, "/api/me/server-tag").await;
    assert_eq!(worn, json!({"server_id": SERVER, "tags": []}), "{worn}");
    // The worker still has to announce that she put it on.
    let announced = tags::announce(&common::state(pool.clone())).await.unwrap();
    assert_eq!(announced, 1);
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
    // Its notice still waits for him.
    assert_eq!(
        bobs_view["channel_notices"],
        json!([LIMITED]),
        "{bobs_view}"
    );
    // He has not closed the step that offers him roles.
    assert_eq!(bobs_view["role_choice"], true, "{bobs_view}");
    // He accepted the rules; Cara has not yet, and the bot need not.
    assert_eq!(bobs_view["needs_rules"], false, "{bobs_view}");
    let waiting: Vec<bool> = sqlx::query_scalar(
        "SELECT server_member_needs_rules(server_id, user_id) FROM server_members \
         WHERE server_id = $1::uuid ORDER BY user_id",
    )
    .bind(SERVER)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(waiting, [false, false, true, false]);
    let member = find(&server["members"], "user_id", BOT);
    assert_eq!(member["bot"], true, "{member}");
    let bots = get(&mut ada, &format!("/api/servers/{SERVER}/bots")).await;
    let bot = find(&bots, "user_id", BOT);
    assert_eq!(bot["name"], "Leimuhr", "{bot}");
    assert_eq!(bot["role_ids"], json!([PICKED_ROLE]), "{bot}");
    assert_eq!(
        bot["created_by"],
        json!({"id": ADA, "name": "Ada"}),
        "{bot}"
    );
    assert!(bot["last_used_at"].is_string(), "{bot}");
    // Its programme still signs in with the token.
    let mut programme = Client::from_state(state(&pool));
    let res = programme
        .send_with(Method::GET, "/api/servers", None, |request| {
            let named = std::mem::take(request);
            *request = named.header(AUTHORIZATION, format!("Bot {BOT_TOKEN}"));
        })
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(ids_of(&res.body), [SERVER], "{}", res.body);
    let webhooks = get(&mut ada, &format!("/api/servers/{SERVER}/webhooks")).await;
    let webhook = find(&webhooks, "id", WEBHOOK);
    assert_eq!(webhook["channel_id"], TEXT, "{webhook}");
    assert_eq!(webhook["name"], "Holzhandel", "{webhook}");
    assert_eq!(webhook["allow_mentions"], true, "{webhook}");
    assert_eq!(webhook["token_end"], "c4c4", "{webhook}");
    assert_eq!(webhook["created_by"]["id"], ADA, "{webhook}");
    // One evening has begun and has no end, for the next one two are going,
    // Bob first.
    let planned = get(&mut ada, &format!("/api/servers/{SERVER}/events")).await;
    let planned = &planned["events"];
    assert_eq!(ids_of(planned), [BEGUN_EVENT, NEXT_EVENT], "{planned}");
    assert!(planned[0]["ends_at"].is_null(), "{planned}");
    assert_eq!(planned[0]["going_count"], 0, "{planned}");
    let next = &planned[1];
    assert_eq!(next["title"], "Drechselabend", "{next}");
    assert_eq!(next["description"], "Bringt **Holz** mit", "{next}");
    assert_eq!(next["channel_id"], VOICE, "{next}");
    assert!(next["ends_at"].is_string(), "{next}");
    assert_eq!(next["creator"]["id"], ADA, "{next}");
    assert_eq!(next["going"], true, "{next}");
    assert_eq!(ids_of(&next["people"]), [BOB, ADA], "{next}");
    // The start was announced before the upgrade, and is not again.
    events::start_due(&common::state(pool.clone()))
        .await
        .unwrap();
    let again: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM server_events \
                        WHERE notified_at > now() - interval '20 minutes')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(!again);
    let board = get(&mut ada, &format!("/api/servers/{SERVER}/whiteboard")).await;
    assert_eq!(board["revision"], 7, "{board}");
    assert_eq!(board["floor"], 2, "{board}");
    assert_eq!(
        board["elements"],
        json!([
            {"id": STROKE, "author_id": ADA, "z": 3, "revision": 3, "kind": "pen",
             "data": {"color": "accent", "size": "m", "points": [0, 0, 40, 30]}},
            {"id": NOTE, "author_id": BOB, "z": 4, "revision": 5, "kind": "note",
             "data": {"color": "amber", "x": 120, "y": -40, "text": "Leim kaufen"}}
        ]),
        "{board}"
    );
    assert_eq!(
        board["removed"],
        json!([{"id": ERASED, "revision": 7}]),
        "{board}"
    );
    // The link that shares the server's structure still shows it.
    let own = get(&mut ada, &format!("/api/servers/{SERVER}/template")).await;
    assert_eq!(
        own["template"],
        json!({"code": "werkbankwerk", "created_at": "2026-12-18T08:00:00Z",
               "updated_at": "2026-12-19T08:00:00Z"}),
        "{own}"
    );
    let shared = get(&mut bob, "/api/templates/werkbankwerk").await;
    assert_eq!(
        shared["layout"],
        json!({
            "version": 1,
            "member_permissions": ["view_channels", "send_messages"],
            "roles": [{"name": "Drechsler", "color": "green", "color2": null, "icon": null,
                       "description": "Hört von neuen Drechselkursen", "permissions": [],
                       "hoist": false, "mentionable": false, "self_assignable": true}],
            "categories": [{"name": "Sprachkanäle", "starter_key": "voice_channels",
                            "seen_by": null, "talk_by": null}],
            "channels": [{"name": "Wohnzimmer", "starter_key": "living_room", "kind": "voice",
                          "category": 0, "user_limit": 8, "audio_quality": "music",
                          "topic": "Freitags ab acht", "seen_by": null, "talk_by": [0]},
                         {"name": "fragen", "kind": "forum", "category": null, "user_limit": null,
                          "audio_quality": "standard", "content_warning": "spoiler",
                          "require_tag": true, "tags": [{"name": "Frage", "emoji": "❓"}],
                          "seen_by": null, "talk_by": null}]
        }),
        "{shared}"
    );

    let page = get(&mut ada, &format!("/api/channels/{TEXT}/messages")).await;
    let ids: Vec<&str> = page["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_str().unwrap())
        .collect();
    // In order; Bob's message only for him stays his.
    assert_eq!(
        ids,
        [CARA_JOINED, DELIVERY, GREETING, PLAN, GIF, ORPHAN_REPLY],
        "{page}"
    );
    let messages = &page["messages"];
    let line = find(messages, "id", CARA_JOINED);
    assert_eq!(
        line["system"],
        json!({"kind": "member_joined", "params": {}}),
        "{line}"
    );
    assert_eq!(line["author"]["id"], CARA, "{line}");
    // The webhook's message, under the name it was sent with.
    let delivery = find(messages, "id", DELIVERY);
    assert_eq!(delivery["content"], "Die Eiche ist da.", "{delivery}");
    assert_eq!(
        delivery["author"],
        json!({"id": WEBHOOK, "name": "Holzlieferung", "avatar_url": null, "bot": true,
               "webhook": true}),
        "{delivery}"
    );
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
    assert_eq!(file["spoiler"], true, "{file}");
    let reaction = &plan["reactions"][0];
    assert_eq!(reaction["emoji"], "👍", "{plan}");
    assert_eq!(reaction["user_ids"], json!([ADA, BOB]), "{plan}");
    let card = &plan["previews"][0];
    assert_eq!(card["title"], "Beispiel", "{card}");
    assert_eq!(card["author"], "Erika Beispiel", "{card}");
    assert_eq!(card["published_on"], "2026-11-30", "{card}");
    assert_eq!(card["theme_color"], "#336699", "{card}");
    let images = "/api/previews/00000000-0000-4000-8000-000000000401";
    assert_eq!(
        card["more_images"],
        json!([
            {"url": format!("{images}/00000000-0000-4000-8000-000000000403"),
             "width": 800, "height": 600},
            {"url": format!("{images}/00000000-0000-4000-8000-000000000404"),
             "width": 400, "height": 300}
        ]),
        "{card}"
    );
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

    // Bob's question in the forum, pinned and closed. He follows it and has
    // Ada's answer to read; she stopped following it.
    for (reader, following, unread) in [(&mut ada, false, 0), (&mut bob, true, 1)] {
        let page = get(reader, &format!("/api/channels/{FORUM}/posts")).await;
        assert_eq!(ids_of(&page["pinned"]), [QUESTION_POST], "{page}");
        assert_eq!(page["posts"], json!([]), "{page}");
        let post = &page["pinned"][0];
        assert_eq!(post["title"], "Welcher Leim für Eiche?", "{post}");
        assert_eq!(post["author"]["id"], BOB, "{post}");
        assert_eq!(post["excerpt"], "Er soll draußen halten.", "{post}");
        assert_eq!(post["tag_ids"], json!([QUESTION_TAG]), "{post}");
        assert_eq!(post["reply_count"], 1, "{post}");
        assert_eq!(post["closed"], true, "{post}");
        assert_eq!(post["following"], following, "{post}");
        assert_eq!(post["unread_count"], unread, "{post}");
    }
    let page = get(&mut ada, &format!("/api/channels/{QUESTION_POST}/messages")).await;
    assert_eq!(ids_of(&page["messages"]), [QUESTION, ANSWER], "{page}");
    // Her stool in the media channel, without a title.
    let page = get(&mut ada, &format!("/api/channels/{GALLERY}/posts")).await;
    assert_eq!(ids_of(&page["posts"]), [STOOL_POST], "{page}");
    let post = &page["posts"][0];
    assert_eq!(post["title"], "", "{post}");
    assert_eq!(ids_of(&post["media"]), [STOOL_PICTURE], "{post}");
    assert_eq!(post["following"], true, "{post}");

    // In the Stammtisch: Bob's poll, which ended, the line that says so,
    // Ada's voice message, and her GIF with a text.
    let page = get(&mut ada, &format!("/api/channels/{LIMITED}/messages")).await;
    let messages = &page["messages"];
    assert_eq!(messages.as_array().map(Vec::len), Some(4), "{page}");
    let ended = find(messages, "id", ENDED_POLL);
    assert_eq!(ended["content"], "Wann räumen wir auf?", "{ended}");
    let poll = &ended["poll"];
    assert_eq!(poll["multiple"], false, "{poll}");
    assert!(poll["ended_at"].is_string(), "{poll}");
    assert_eq!(
        poll["answers"],
        json!([{"text": "Freitag", "votes": 0}, {"text": "Samstag", "votes": 2}]),
        "{poll}"
    );
    assert_eq!(poll["voters"], 2, "{poll}");
    assert_eq!(poll["mine"], json!([1]), "{poll}");
    // First vote first.
    let voters = get(
        &mut ada,
        &format!("/api/messages/{ENDED_POLL}/poll/votes/1"),
    )
    .await;
    assert_eq!(voters["voters"][0]["id"], BOB, "{voters}");
    assert_eq!(voters["voters"][1]["id"], ADA, "{voters}");
    let line = find(messages, "id", ENDED_POLL_LINE);
    assert_eq!(
        line["system"],
        json!({"kind": "poll_ended",
               "params": {"question": "Wann räumen wir auf?", "winners": ["Samstag"]}}),
        "{line}"
    );
    assert_eq!(line["reply"]["id"], ENDED_POLL, "{line}");
    let file = &find(messages, "id", VOICE_MESSAGE)["attachments"][0];
    assert_eq!(file["content_type"], "audio/ogg", "{file}");
    assert_eq!(
        file["voice"],
        json!({"duration_ms": 4200, "waveform": STANDARD.encode([0x40, 0xff].repeat(32))}),
        "{file}"
    );
    let done = find(messages, "id", GIF_WITH_TEXT);
    let token = format!("<:Hobel:{EMOJI}>");
    assert_eq!(done["content"], format!("Fertig {token}"), "{done}");
    assert_eq!(done["gif"]["slug"], "done", "{done}");
    assert_eq!(
        done["reactions"],
        json!([{"emoji": token, "user_ids": [BOB]}]),
        "{done}"
    );

    // Ada read up to Bob's plan: of what came after, Bob's reply is unread
    // (her own GIF is not, his message only for him is not hers).
    let unread = get(&mut ada, "/api/messages/unread").await;
    let text = find(&unread, "channel_id", TEXT);
    assert_eq!(text["read_message_id"], PLAN, "{unread}");
    assert_eq!(text["unread_count"], 1, "{unread}");

    let dms = get(&mut ada, "/api/dms").await;
    find(&dms, "id", DM);
    // Ada pinned her DM with Bob, and later the group she began with Cara
    // and added Bob to: both lead her list, the group first. The group's
    // newest line is that Gus left it.
    let dms = get(&mut ada, "/api/dms").await;
    assert_eq!(ids_of(&dms)[..2], [GROUP, DM], "{dms}");
    assert!(dms[0]["pinned_at"].is_string(), "{dms}");
    assert!(dms[1]["pinned_at"].is_string(), "{dms}");
    let group = &dms[0];
    assert_eq!(group["kind"], "group", "{group}");
    assert_eq!(group["name"], "Werkstattrunde", "{group}");
    assert_eq!(ids_of(&group["members"]), [ADA, CARA, BOB], "{group}");
    assert_eq!(group["last_message"]["id"], GROUP_LEFT, "{group}");
    // Bob closed the DM: his list leaves it out, read by id it says so.
    let bobs_list = get(&mut bob, "/api/dms").await;
    assert!(
        !ids_of(&bobs_list).iter().any(|id| *id == DM),
        "{bobs_list}"
    );
    assert!(
        find(&bobs_list, "id", GROUP).get("pinned_at").is_none(),
        "{bobs_list}"
    );
    let closed = get(&mut bob, &format!("/api/dms/{DM}")).await;
    assert!(closed["closed_at"].is_string(), "{closed}");
    // Ada reads the group from its start, Bob from when she added him.
    let page = get(&mut ada, &format!("/api/channels/{GROUP}/messages")).await;
    let lines = &page["messages"];
    assert_eq!(
        ids_of(lines),
        [GROUP_RENAMED, GROUP_QUESTION, GROUP_ADDED, GROUP_LEFT],
        "{page}"
    );
    assert_eq!(
        find(lines, "id", GROUP_RENAMED)["system"],
        json!({"kind": "group_renamed",
               "params": {"by": {"id": ADA, "name": "Ada"}, "name": "Werkstattrunde"}}),
        "{page}"
    );
    let question = find(lines, "id", GROUP_QUESTION);
    assert_eq!(question["content"], "Wer kommt am Samstag?", "{question}");
    assert_eq!(question["author"]["id"], CARA, "{question}");
    assert_eq!(
        find(lines, "id", GROUP_ADDED)["system"],
        json!({"kind": "group_added",
               "params": {"by": {"id": ADA, "name": "Ada"},
                          "users": [{"id": BOB, "name": "Bob"}]}}),
        "{page}"
    );
    assert_eq!(
        find(lines, "id", GROUP_LEFT)["system"],
        json!({"kind": "group_left", "params": {"user": {"id": GUS, "name": "Gus"}}}),
        "{page}"
    );
    let bobs_page = get(&mut bob, &format!("/api/channels/{GROUP}/messages")).await;
    assert_eq!(
        ids_of(&bobs_page["messages"]),
        [GROUP_ADDED, GROUP_LEFT],
        "{bobs_page}"
    );
    // Nobody came back into Cara's call after the upgrade: it ends when they
    // were last seen in it, and Bob missed it.
    calls::sweep(&state(&pool), &mut calls::Watch::default(), Duration::ZERO)
        .await
        .unwrap();
    let page = get(&mut ada, &format!("/api/channels/{GROUP}/messages")).await;
    assert_eq!(
        page["messages"][4]["system"],
        json!({"kind": "call", "params": {"by": {"id": CARA, "name": "Cara"}, "seconds": 600,
                                          "missed": [BOB]}}),
        "{page}"
    );
    let page = get(&mut ada, &format!("/api/channels/{DM}/messages")).await;
    find(&page["messages"], "content", "Kommst du morgen?");
    let line = find(&page["messages"], "id", CALL_LINE);
    assert_eq!(
        line["system"],
        json!({"kind": "call", "params": {"by": {"id": ADA, "name": "Ada"}, "seconds": 754,
                                          "missed": []}}),
        "{line}"
    );
    // Ada's poll still runs. Bob voted while she had him blocked: only he
    // reads that vote.
    let poll = &find(&page["messages"], "id", RUNNING_POLL)["poll"];
    assert_eq!(poll["multiple"], true, "{poll}");
    assert!(poll["ends_at"].is_string(), "{poll}");
    assert!(poll["ended_at"].is_null(), "{poll}");
    assert_eq!(
        poll["answers"],
        json!([{"text": "Kuchen", "votes": 1}, {"text": "Kaffee", "votes": 1}]),
        "{poll}"
    );
    assert_eq!(poll["mine"], json!([0, 1]), "{poll}");
    let bobs_page = get(&mut bob, &format!("/api/channels/{DM}/messages")).await;
    let poll = &find(&bobs_page["messages"], "id", RUNNING_POLL)["poll"];
    assert_eq!(poll["answers"][1]["votes"], 2, "{poll}");
    assert_eq!(poll["mine"], json!([1]), "{poll}");
    // Ada forwarded Bob's plan to him, with its file.
    let forward = find(&page["messages"], "id", FORWARD);
    assert_eq!(forward["content"], "Der Plan", "{forward}");
    assert_eq!(
        forward["forward"],
        json!({"created_at": plan["created_at"],
               "origin": {"server_id": SERVER, "channel_id": TEXT, "channel_name": "allgemein",
                          "message_id": PLAN}}),
        "{forward}"
    );
    let file = &forward["attachments"][0];
    assert_eq!(file["id"], FORWARDED_FILE, "{forward}");
    assert_eq!(file["filename"], "plan.png", "{forward}");
    assert_eq!(file["spoiler"], true, "{forward}");
    // Bob's forward outlived its original and the channel that was in.
    let lost = find(&page["messages"], "id", LOST_FORWARD);
    assert_eq!(lost["content"], "Das Lager zieht um", "{lost}");
    assert_eq!(
        lost["forward"],
        json!({"created_at": "2026-12-01T08:00:00Z"}),
        "{lost}"
    );
    // Two forwards were deleted: the plan's file is still named by others,
    // the other file by nobody, so only that one goes. It stays queued until
    // nothing can be uploaded to it any more.
    cleanup::delete_pending(&common::state(pool.clone()), 32)
        .await
        .unwrap();
    let queued: Vec<String> =
        sqlx::query_scalar("SELECT object_key FROM storage_cleanup WHERE object_key LIKE 'att/0%'")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(queued, ["att/00000000-0000-4000-8000-0000000003ff"]);

    // Pinned in the channel, newest first: the GIF by an account that is
    // gone, the plan by Bob, the greeting by Ada, who has seen them all.
    let path = format!("/api/channels/{TEXT}/pins");
    let pins = get(&mut ada, &path).await;
    let pinned: Vec<&Value> = pins["pins"]
        .as_array()
        .unwrap()
        .iter()
        .map(|pin| &pin["message"]["id"])
        .collect();
    assert_eq!(pinned, [GIF, PLAN, GREETING], "{pins}");
    assert_eq!(pins["unseen"], false, "{pins}");
    // Bob never opened the list.
    let pins = get(&mut bob, &path).await;
    assert_eq!(pins["unseen"], true, "{pins}");
    // In the DM Ada pinned her poll: new to Bob, not to her.
    let path = format!("/api/channels/{DM}/pins");
    let pins = get(&mut ada, &path).await;
    assert_eq!(pins["pins"][0]["message"]["id"], RUNNING_POLL, "{pins}");
    assert_eq!(pins["unseen"], false, "{pins}");
    let pins = get(&mut bob, &path).await;
    assert_eq!(pins["unseen"], true, "{pins}");

    // What Ada saved, newest first: Bob's forward, whose reminder is due,
    // his plan with a reminder for tomorrow, and a message that is gone.
    let bookmarks = get(&mut ada, "/api/me/bookmarks").await;
    let bookmarks = &bookmarks["bookmarks"];
    let saved: Vec<&Value> = bookmarks
        .as_array()
        .unwrap()
        .iter()
        .map(|bookmark| &bookmark["message_id"])
        .collect();
    assert_eq!(saved, [LOST_FORWARD, PLAN, GONE_MESSAGE], "{bookmarks}");
    let due = &bookmarks[0];
    assert_eq!(due["due"], true, "{due}");
    assert!(due["remind_at"].is_string(), "{due}");
    assert_eq!(due["saved"]["peer"]["id"], BOB, "{due}");
    let tomorrow = &bookmarks[1];
    assert_eq!(tomorrow["due"], false, "{tomorrow}");
    assert!(tomorrow["remind_at"].is_string(), "{tomorrow}");
    assert_eq!(tomorrow["saved"]["message"]["id"], PLAN, "{tomorrow}");
    assert_eq!(tomorrow["saved"]["channel_name"], "allgemein", "{tomorrow}");
    let gone = &bookmarks[2];
    assert!(gone["remind_at"].is_null(), "{gone}");
    assert!(gone["saved"].is_null(), "{gone}");

    // What Ada scheduled: two wait for their time, one could not be sent.
    let scheduled = get(&mut ada, "/api/me/scheduled").await;
    let scheduled = &scheduled["messages"];
    assert_eq!(scheduled.as_array().map(Vec::len), Some(3), "{scheduled}");
    let waiting = find(scheduled, "id", SCHEDULED);
    assert_eq!(waiting["channel_id"], TEXT, "{waiting}");
    assert_eq!(
        waiting["target"],
        json!({"kind": "channel", "server_id": SERVER, "server_name": "Werkstatt",
               "channel_name": "allgemein"}),
        "{waiting}"
    );
    assert_eq!(waiting["content"], "Die Einkaufsliste", "{waiting}");
    assert_eq!(waiting["reply_to"], PLAN, "{waiting}");
    assert!(waiting["send_at"].is_string(), "{waiting}");
    assert!(waiting["failure"].is_null(), "{waiting}");
    let file = &waiting["attachments"][0];
    assert_eq!(file["id"], SCHEDULED_FILE, "{waiting}");
    assert_eq!(file["filename"], "liste.pdf", "{waiting}");
    let to_bob = find(scheduled, "id", SCHEDULED_DM);
    assert_eq!(to_bob["target"]["kind"], "dm", "{to_bob}");
    assert_eq!(to_bob["target"]["peer"]["id"], BOB, "{to_bob}");
    let failed = find(scheduled, "id", SCHEDULED_FAILED);
    assert_eq!(failed["failure"], "no_access", "{failed}");
    assert_eq!(failed["target"]["channel_name"], "Lager", "{failed}");
    let requests = get(&mut ada, "/api/dms/requests").await;
    let request = &find(&requests, "id", REQUEST_DM)["request"];
    assert_eq!(request["incoming"], true, "{requests}");
    let request = get(&mut ada, &format!("/api/channels/{REQUEST_DM}/messages")).await;
    assert_eq!(request["messages"][0]["content"], "Hallo Ada", "{request}");

    let friends = get(&mut ada, "/api/friends").await;
    assert_eq!(friends["friends"][0]["user"]["id"], BOB, "{friends}");
    assert_eq!(friends["incoming"][0]["user"]["id"], CARA, "{friends}");
    // What Ada calls Bob, and whom she takes requests from.
    let nicknames = get(&mut ada, "/api/me/nicknames").await;
    assert_eq!(
        nicknames,
        json!([{"user_id": BOB, "nickname": "Bobbi"}]),
        "{nicknames}"
    );
    let privacy = get(&mut ada, "/api/privacy").await;
    assert_eq!(
        privacy,
        json!({
            "message_requests": false,
            "friend_requests": "servers",
            "card_friends_only": true
        }),
        "{privacy}"
    );
    let blocks = get(&mut ada, "/api/users/me/blocks").await;
    assert!(blocks.to_string().contains(EVE), "{blocks}");
    let invites = get(&mut ada, &format!("/api/servers/{SERVER}/invites")).await;
    let invite = find(&invites, "code", "werkstatt");
    assert_eq!(
        (invite["uses"].clone(), invite["max_uses"].clone()),
        (json!(1), json!(5)),
        "{invite}"
    );
    // Whoever joins through it gets these.
    assert_eq!(invite["role_ids"], json!([ROLE, PICKED_ROLE]), "{invite}");
    let bans = get(&mut ada, &format!("/api/servers/{SERVER}/bans")).await;
    assert_eq!(find(&bans, "user_id", EVE)["reason"], "Werbung", "{bans}");
    let joining = get(&mut ada, &format!("/api/servers/{SERVER}/join-requests")).await;
    let request = find(&joining, "user_id", DORA);
    assert_eq!(request["message"], "Darf ich?", "{request}");
    assert_eq!(
        request["invite"],
        json!({"code": "spanhandwerk", "by": {"id": BOB, "name": "Bob"}}),
        "{request}"
    );
    // The moderators heard of Dora's request before the upgrade: the worker
    // sends no second notice and keeps what was decided this month.
    requests::sweep(&common::state(pool.clone())).await.unwrap();
    let told: Option<String> = sqlx::query_scalar(
        "SELECT to_char(sent_at AT TIME ZONE 'UTC', 'YYYY-MM-DD') FROM server_join_notices \
         WHERE server_id = $1::uuid",
    )
    .bind(SERVER)
    .fetch_optional(&pool)
    .await
    .unwrap();
    assert_eq!(told.as_deref(), Some("2026-12-20"));
    // Newest first; the account that accepted Gus is gone.
    let decided = get(
        &mut ada,
        &format!("/api/servers/{SERVER}/join-requests/history"),
    )
    .await;
    let entries = &decided["entries"];
    assert_eq!(entries.as_array().map(Vec::len), Some(2), "{decided}");
    assert_eq!(entries[0]["user"]["id"], GUS, "{decided}");
    assert_eq!(entries[0]["decision"], "accepted", "{decided}");
    assert!(entries[0]["by"].is_null(), "{decided}");
    assert_eq!(entries[1]["user"]["id"], EVE, "{decided}");
    assert_eq!(entries[1]["decision"], "declined", "{decided}");
    assert_eq!(entries[1]["by"]["id"], ADA, "{decided}");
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
    // The category she muted for a week, on a route of its own.
    let settings = get(&mut ada, "/api/category-notification-settings").await;
    let setting = find(&settings, "id", VOICE_CATEGORY);
    assert_eq!(setting["scope"], "category", "{settings}");
    assert_eq!(setting["level"], "none", "{settings}");
    assert_eq!(setting["muted"], true, "{settings}");
    assert!(setting["muted_until"].is_string(), "{settings}");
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
    // As an operator she gets no mail for reports and shows her badge.
    let operator = get(&mut ada, "/api/operator").await;
    assert_eq!(operator["report_mail"], false, "{operator}");
    assert_eq!(operator["profile_badge"], true, "{operator}");
    // She reads her own idea with the answer to it, and Bob's problem with
    // the diagnostics of his call, as his client sent them.
    let feedback = get(&mut ada, "/api/operator/feedback").await;
    let idea = find(&feedback["entries"], "id", IDEA);
    assert_eq!(idea["text"], "Dunkler Modus für Holz", "{idea}");
    assert_eq!(idea["messages"][0]["text"], "Danke!", "{idea}");
    assert!(idea["diagnostics"].is_null(), "{idea}");
    let problem = find(&feedback["entries"], "id", PROBLEM);
    assert_eq!(problem["sender"]["id"], BOB, "{problem}");
    let path = problem["diagnostics"]["url"].as_str().unwrap();
    let (status, _, sent) = ada.send_raw(Method::GET, path, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        String::from_utf8_lossy(&sent),
        r#"{"note":"a\u0000b","samples":[{"rttMs":1e300}]}"#
    );
    let theme = get(&mut ada, "/api/me/themes").await;
    assert_eq!(
        (theme["active"].clone(), theme["revision"].clone()),
        (json!("light"), json!(3)),
        "{theme}"
    );

    // The address of the webhook still takes messages.
    let res = programme
        .send(
            Method::POST,
            &format!("/api/webhooks/{WEBHOOK}/{WEBHOOK_TOKEN}"),
            Some(json!({ "content": "Die Buche auch." })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    // Counting goes on: Bob's message is one more this week, and he was
    // active in it before. The webhook is nobody.
    let res = bob
        .send(
            Method::POST,
            &format!("/api/channels/{TEXT}/messages"),
            Some(json!({ "content": "Ich hole sie ab" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let stats = get(&mut ada, &format!("/api/servers/{SERVER}/stats")).await;
    let weeks: Vec<Value> = stats["weeks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|week| {
            json!([
                week["joins"],
                week["leaves"],
                week["requests"],
                week["active_members"]
            ])
        })
        .collect();
    // One and two are told as null.
    assert_eq!(
        weeks,
        [
            json!([0, 0, 0, 0]),
            json!([4, null, 5, 3]),
            json!([null, null, null, 3])
        ],
        "{stats}"
    );
    assert_eq!(
        stats["text_channels"],
        json!([{"channel_id": TEXT, "count": 18}, {"channel_id": FORUM, "count": 3},
               {"channel_id": GALLERY, "count": null}]),
        "{stats}"
    );
    // In minutes, a begun one counted.
    assert_eq!(
        stats["voice_channels"],
        json!([{"channel_id": VOICE, "count": 91}]),
        "{stats}"
    );

    // The link to her new address, opened in her mail, still moves her there.
    let mut mail = Client::from_state(state(&pool));
    mail.bootstrap().await;
    let body = json!({ "token": EMAIL_TOKEN });
    let res = mail
        .send(Method::POST, "/api/auth/email/confirm", Some(body))
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let me = get(&mut ada, "/api/me").await;
    assert_eq!(me["email"], "ada@werkstatt.test", "{me}");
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
