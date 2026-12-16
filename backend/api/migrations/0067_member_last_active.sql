-- GEL-126: when each member was last active in the server (message sent,
-- reaction given, voice joined), for pruning inactive members. Members from
-- before count as active now. Writes happen at most once an hour per member
-- (`membership::touch`).
ALTER TABLE server_members
    ADD COLUMN last_active_at TIMESTAMPTZ NOT NULL DEFAULT now();

CREATE INDEX server_members_last_active_idx ON server_members (server_id, last_active_at);
