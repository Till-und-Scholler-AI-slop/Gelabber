-- The old "X is live in Y" notices go, and with them the system messages
-- (GEL-418).
--
-- From v0.8.0 to v0.8.6 going live wrote a chat message with
-- `system_kind = 'live_started'` (0026); v0.8.7 stopped. These rows are
-- deleted, as if someone had deleted them:
-- - attachments, reactions and link previews go with them (ON DELETE
--   CASCADE; a notice has none of them anyway);
-- - a reply that quotes one shows its original as deleted: `reply_to` is
--   no key and stays, and the quote no longer finds the row
--   (`messages/replies.rs`);
-- - a read position on one keeps its place (`channel_read_state` keeps
--   `created_order`, 0010), and push receipts age out on their own (0025).
-- No kind is left, so the columns and their checks go too. Notices from
-- before v0.8.0 were plain text and are ordinary messages; they stay.
DELETE FROM messages WHERE system_kind IS NOT NULL;

ALTER TABLE messages
    DROP CONSTRAINT messages_system_check,
    DROP COLUMN system_kind,
    DROP COLUMN system_params;
