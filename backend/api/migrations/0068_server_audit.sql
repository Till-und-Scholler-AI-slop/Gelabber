-- GEL-140: the server audit log. Every management action of a server writes
-- one row in the same transaction as the change, so the log never names
-- something that rolled back. Accounts are referenced with ON DELETE SET
-- NULL: an entry outlives the people in it and then shows "Deleted
-- account". Channels, categories, roles and invites are not referenced:
-- their name is copied into `target_name`, so an entry outlives them too.
-- The audit worker deletes rows older than 90 days.
CREATE TABLE server_audit (
    id          BIGINT      GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    server_id   UUID        NOT NULL REFERENCES servers (id) ON DELETE CASCADE,
    actor_id    UUID        REFERENCES users (id) ON DELETE SET NULL,
    action      TEXT        NOT NULL,
    target_user UUID        REFERENCES users (id) ON DELETE SET NULL,
    target_id   UUID,
    target_name TEXT,
    -- Only the fields that changed: {"<field>": {"old": …, "new": …}}.
    changes     JSONB,
    reason      TEXT        CHECK (char_length(reason) <= 500),
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- Newest first, keyset paging on `id`.
CREATE INDEX server_audit_server ON server_audit (server_id, id DESC);
-- The person filter, and the SET NULL of an account purge.
CREATE INDEX server_audit_actor ON server_audit (actor_id, server_id, id DESC);
CREATE INDEX server_audit_target_user ON server_audit (target_user);
-- The 90-day sweep.
CREATE INDEX server_audit_created ON server_audit (created_at);
