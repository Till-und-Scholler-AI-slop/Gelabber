-- GEL-337: incoming webhooks, addresses other services post messages to.
--
-- A webhook writes as an account of its own, a bot (0150) that is marked
-- here and is no member of its server. The account keeps the webhook's name
-- and picture and outlives it, so that its messages stay under its name.
ALTER TABLE users
    ADD COLUMN webhook BOOLEAN NOT NULL DEFAULT false,
    ADD CONSTRAINT users_webhook_check CHECK (NOT webhook OR kind = 'bot');

-- A webhook in use, under the id of its account; deleting it deletes the
-- row. Only the SHA-256 of its address's token is here, and the token's
-- last characters to tell addresses apart.
CREATE TABLE webhooks (
    id             UUID        PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    channel_id     UUID        NOT NULL REFERENCES channels (id) ON DELETE CASCADE,
    token_hash     BYTEA       NOT NULL,
    token_end      TEXT        NOT NULL,
    allow_mentions BOOLEAN     NOT NULL DEFAULT false,
    created_by     UUID        REFERENCES users (id) ON DELETE SET NULL,
    created_at     TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX webhooks_channel_idx ON webhooks (channel_id);
CREATE INDEX webhooks_created_by_idx ON webhooks (created_by);

-- The name one message of a webhook was sent under, when it named one.
ALTER TABLE messages ADD COLUMN webhook_name TEXT;
