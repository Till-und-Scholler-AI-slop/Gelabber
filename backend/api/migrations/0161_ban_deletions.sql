-- GEL-879: the messages a ban deletes. A row is written with the ban and
-- removed once the last of its messages is gone, so the deletion outlives
-- the moderator's request and a restart (`servers::ban_deletion`).
CREATE TABLE ban_deletions (
    id           UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    server_id    UUID        NOT NULL REFERENCES servers (id) ON DELETE CASCADE,
    user_id      UUID        NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    written_from TIMESTAMPTZ NOT NULL,
    -- When they were banned: what they write after an unban stays.
    written_to   TIMESTAMPTZ NOT NULL
);
