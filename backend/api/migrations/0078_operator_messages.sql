-- GEL-191: official messages from the operators to one account. They live
-- in a table of their own, not in `messages`: no account can write a row,
-- so nothing else can look like one, and they stay out of search, DM
-- lists, message requests and blocks. `sent_by` is the operator (NULL once
-- that account is gone, or for the API itself), `sent_by_email` the
-- operator's address or 'system'; the recipient never sees either.

CREATE TABLE operator_messages (
    id            UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id       UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    content       TEXT NOT NULL CHECK (char_length(content) BETWEEN 1 AND 2000),
    sent_by       UUID REFERENCES users(id) ON DELETE SET NULL,
    sent_by_email TEXT NOT NULL,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    read_at       TIMESTAMPTZ
);

CREATE INDEX operator_messages_user ON operator_messages (user_id, created_at);
