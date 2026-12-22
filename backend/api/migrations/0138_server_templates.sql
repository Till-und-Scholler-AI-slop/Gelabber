-- GEL-142: the link under which a server's owner shares its structure. One
-- per server; it goes with the server. `snapshot` is a
-- `servers::layout::Layout` as the owner last synced it, checked again each
-- time someone opens or uses the link.
CREATE TABLE server_templates (
    code       TEXT        PRIMARY KEY,
    server_id  UUID        NOT NULL UNIQUE REFERENCES servers (id) ON DELETE CASCADE,
    snapshot   JSONB       NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
