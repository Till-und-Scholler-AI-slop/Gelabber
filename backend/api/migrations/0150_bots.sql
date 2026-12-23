-- GEL-292: bot accounts.
--
-- A bot is an account of one server that a programme uses with a token. It
-- has no password, so nothing signs it in, and its server takes it along when
-- it is deleted. A bot that was deleted alone keeps its row: its messages
-- stay under its last name.
ALTER TABLE users
    ADD COLUMN kind TEXT NOT NULL DEFAULT 'person'
        CONSTRAINT users_kind_check CHECK (kind IN ('person', 'bot')),
    ADD COLUMN bot_server_id UUID REFERENCES servers (id) ON DELETE CASCADE,
    ADD CONSTRAINT users_bot_server_check
        CHECK ((kind = 'bot') = (bot_server_id IS NOT NULL)),
    ADD CONSTRAINT users_bot_password_check
        CHECK (kind = 'person' OR password_hash IS NULL);

CREATE INDEX users_bot_server_idx ON users (bot_server_id)
    WHERE bot_server_id IS NOT NULL;

-- The token of a bot that is in use; deleting the bot deletes the row. Only
-- the SHA-256 of the token is here. Whoever changes a row holds the server's
-- row exclusively, so a check that holds it shared reads a token that stays
-- valid until the check is done (`bots::lock_row`).
CREATE TABLE bot_tokens (
    bot_id       UUID        PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    token_hash   BYTEA       NOT NULL UNIQUE,
    created_by   UUID        REFERENCES users (id) ON DELETE SET NULL,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_used_at TIMESTAMPTZ
);

CREATE INDEX bot_tokens_created_by_idx ON bot_tokens (created_by);

-- As in 0134, but a bot does not wait: whoever manages the server added it.
CREATE OR REPLACE FUNCTION server_member_waiting_until(p_server UUID, p_user UUID) RETURNS TIMESTAMPTZ
LANGUAGE sql STABLE AS $$
  SELECT w.until FROM (
    SELECT GREATEST(m.joined_at + make_interval(mins => sf.wait_minutes),
                    u.created_at + make_interval(days => sf.min_account_age_days)) AS until
      FROM server_members m
      JOIN servers s ON s.id = m.server_id
      JOIN users u ON u.id = m.user_id
      JOIN server_safety sf ON sf.server_id = m.server_id
     WHERE m.server_id = p_server AND m.user_id = p_user
       AND m.user_id <> s.owner_id
       AND u.kind = 'person'
       AND server_member_top_position(p_server, p_user) IS NULL
  ) w
  WHERE w.until > now()
$$;

-- As in 0142, but a bot accepts no rules.
CREATE OR REPLACE FUNCTION server_member_needs_rules(p_server UUID, p_user UUID) RETURNS BOOLEAN
LANGUAGE sql STABLE AS $$
  SELECT EXISTS (
    SELECT 1 FROM servers s
      JOIN server_members m ON m.server_id = s.id AND m.user_id = p_user
      JOIN users u ON u.id = m.user_id
     WHERE s.id = p_server AND s.rules_required AND s.owner_id <> p_user
       AND u.kind = 'person'
       AND m.rules_accepted_version IS DISTINCT FROM s.rules_version)
$$;
