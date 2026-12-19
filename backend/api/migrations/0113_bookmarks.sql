-- GEL-120: messages people saved for themselves (`messages::bookmarks`), at
-- most 500 per account, with an optional reminder.
--
-- `message_id` has no foreign key: a bookmark outlives its message and then
-- reads "no longer available" until its owner removes it. `remind_at` is
-- cleared once the reminder is done; `reminded_at` is when it went out.
CREATE TABLE bookmarks (
    user_id     UUID        NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    message_id  UUID        NOT NULL,
    remind_at   TIMESTAMPTZ,
    reminded_at TIMESTAMPTZ,
    created_at  TIMESTAMPTZ NOT NULL,
    PRIMARY KEY (user_id, message_id),
    CONSTRAINT bookmarks_reminded_shape CHECK (reminded_at IS NULL OR remind_at IS NOT NULL)
);
CREATE INDEX bookmarks_due_idx ON bookmarks (remind_at)
    WHERE remind_at IS NOT NULL AND reminded_at IS NULL;
