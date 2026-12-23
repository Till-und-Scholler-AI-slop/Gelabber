-- GEL-322: calls in DMs and groups. A row is the call that runs in a
-- conversation; the line in the conversation replaces it when the call ends,
-- in one transaction. Who sits in the call is in Redis, as for every voice
-- channel.
CREATE TABLE conversation_calls (
    channel_id UUID PRIMARY KEY REFERENCES channels(id) ON DELETE CASCADE,
    -- Names the ring on every device (`push_receipts.message_id`).
    id UUID NOT NULL DEFAULT gen_random_uuid(),
    started_by UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    started_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- When someone was last seen in it: the end of a call whose last person
    -- lost the connection.
    seen_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX conversation_calls_started_by_idx ON conversation_calls (started_by);

CREATE TABLE conversation_call_people (
    channel_id UUID NOT NULL REFERENCES conversation_calls(channel_id) ON DELETE CASCADE,
    user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    -- limited: not rung, because the same caller rang them a moment ago.
    state TEXT NOT NULL
        CHECK (state IN ('ringing', 'limited', 'answered', 'declined', 'joined')),
    PRIMARY KEY (channel_id, user_id)
);
CREATE INDEX conversation_call_people_user_id_idx ON conversation_call_people (user_id);

-- The line a call leaves is a message of who started it. NOT VALID: the new
-- list only adds a kind, so the rows there need no check.
ALTER TABLE messages DROP CONSTRAINT messages_system_kind;
ALTER TABLE messages ADD CONSTRAINT messages_system_kind CHECK (
    system IS NULL
    OR system->>'kind' IN
        ('poll_ended', 'group_renamed', 'group_added', 'group_left', 'member_joined', 'call')
) NOT VALID;
