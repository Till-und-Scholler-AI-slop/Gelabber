-- GEL-90: polls. A poll is a message; its question is the message's
-- `content`, so search, excerpts and clients from before read it as text.
CREATE TABLE polls (
    message_id UUID        PRIMARY KEY REFERENCES messages (id) ON DELETE CASCADE,
    multiple   BOOLEAN     NOT NULL,
    ends_at    TIMESTAMPTZ NOT NULL,
    -- Set when it ended, by its time or early; NULL while it runs.
    ended_at   TIMESTAMPTZ
);

-- The worker looks for polls whose time is up (`messages::polls`).
CREATE INDEX polls_running ON polls (ends_at) WHERE ended_at IS NULL;

CREATE TABLE poll_answers (
    message_id UUID     NOT NULL REFERENCES polls (message_id) ON DELETE CASCADE,
    idx        SMALLINT NOT NULL CHECK (idx BETWEEN 0 AND 9),
    text       TEXT     NOT NULL CHECK (char_length(text) BETWEEN 1 AND 55),
    PRIMARY KEY (message_id, idx)
);

-- `sender_only`: cast in a DM by someone the other side blocks, and read by
-- the voter alone, like `message_reactions.sender_only` (#619).
CREATE TABLE poll_votes (
    message_id  UUID        NOT NULL,
    idx         SMALLINT    NOT NULL,
    user_id     UUID        NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    sender_only BOOLEAN     NOT NULL DEFAULT false,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (message_id, idx, user_id),
    FOREIGN KEY (message_id, idx) REFERENCES poll_answers (message_id, idx) ON DELETE CASCADE
);

-- The purge of an account and its export read a person's votes.
CREATE INDEX poll_votes_user ON poll_votes (user_id, message_id, idx);

-- A line the server wrote: `{"kind", "params"}` (`messages::system`), which
-- each client says in its reader's language. NULL for everything people write.
ALTER TABLE messages ADD COLUMN system JSONB
    CONSTRAINT messages_system_kind CHECK (system IS NULL OR system->>'kind' IN ('poll_ended'));
