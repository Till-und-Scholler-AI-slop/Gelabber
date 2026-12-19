-- GEL-96: messages written now and sent by the server at a chosen time
-- (`messages::scheduled`).
--
-- `channel_id` turns NULL when the conversation is deleted: the row then
-- fails with its reason instead of vanishing. `server_name` and
-- `channel_name` are kept for the list of an author who no longer sees the
-- channel; both are NULL for a direct message, whose person is always read
-- live. `next_attempt` is `send_at`, or later after an attempt that is
-- worth repeating.
CREATE TABLE scheduled_messages (
    id            UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    author_id     UUID        NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    channel_id    UUID        REFERENCES channels (id) ON DELETE SET NULL,
    server_name   TEXT,
    channel_name  TEXT,
    content       TEXT        NOT NULL,
    reply_to      UUID,
    reply_mention BOOLEAN     NOT NULL,
    send_at       TIMESTAMPTZ NOT NULL,
    next_attempt  TIMESTAMPTZ NOT NULL,
    state         TEXT        NOT NULL DEFAULT 'scheduled' CHECK (state IN ('scheduled', 'failed')),
    failure       TEXT,
    failed_at     TIMESTAMPTZ,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT scheduled_messages_failed_shape CHECK (
        (state = 'failed') = (failure IS NOT NULL AND failed_at IS NOT NULL))
);
CREATE INDEX scheduled_messages_author_idx ON scheduled_messages (author_id);
CREATE INDEX scheduled_messages_channel_idx ON scheduled_messages (channel_id);
CREATE INDEX scheduled_messages_due_idx ON scheduled_messages (next_attempt)
    WHERE state = 'scheduled';
CREATE INDEX scheduled_messages_failed_idx ON scheduled_messages (failed_at)
    WHERE state = 'failed';

-- An upload a scheduled message holds does not expire. It goes with the row
-- (the `attachment_cleanup` trigger queues the object) unless the message
-- was sent: binding it clears `scheduled_id`.
ALTER TABLE attachments
    ADD COLUMN scheduled_id UUID REFERENCES scheduled_messages (id) ON DELETE CASCADE;
ALTER TABLE attachments ADD CONSTRAINT attachments_sent_or_scheduled
    CHECK (message_id IS NULL OR scheduled_id IS NULL) NOT VALID;
CREATE INDEX attachments_scheduled_id_idx ON attachments (scheduled_id)
    WHERE scheduled_id IS NOT NULL;
