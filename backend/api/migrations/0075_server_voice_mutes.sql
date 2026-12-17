-- GEL-145: a moderator's mute and deafen for everyone, per member and
-- server. A row exists only while one flag is on; lifting both deletes it.
-- It outlives leaving the call and the server, so neither lifts it.
CREATE TABLE server_voice_mutes (
    server_id UUID        NOT NULL REFERENCES servers (id) ON DELETE CASCADE,
    user_id   UUID        NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    muted     BOOLEAN     NOT NULL,
    deafened  BOOLEAN     NOT NULL,
    set_by    UUID        REFERENCES users (id) ON DELETE SET NULL,
    set_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (server_id, user_id),
    CHECK (muted OR deafened)
);

-- The account purge's cascade and SET NULL.
CREATE INDEX server_voice_mutes_user ON server_voice_mutes (user_id);
CREATE INDEX server_voice_mutes_set_by ON server_voice_mutes (set_by);
