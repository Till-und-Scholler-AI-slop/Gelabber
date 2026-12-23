-- GEL-288: what a server's owner sees of its weeks. Only counts are kept,
-- never who, except in `server_member_activity`. A week is named by its
-- Monday, in UTC.

-- Since when the server is counted: from this migration on, or from its
-- creation.
ALTER TABLE servers ADD COLUMN stats_since TIMESTAMPTZ NOT NULL DEFAULT now();

CREATE TABLE server_stats_weekly (
    server_id      UUID    NOT NULL REFERENCES servers (id) ON DELETE CASCADE,
    week           DATE    NOT NULL,
    joins          INTEGER NOT NULL DEFAULT 0,
    leaves         INTEGER NOT NULL DEFAULT 0,
    requests       INTEGER NOT NULL DEFAULT 0,
    active_members INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (server_id, week)
);
CREATE INDEX server_stats_weekly_week_idx ON server_stats_weekly (week);

-- Milliseconds, not minutes: a call after a lost connection comes in parts,
-- and rounding each would lose them.
CREATE TABLE channel_stats_weekly (
    channel_id UUID    NOT NULL REFERENCES channels (id) ON DELETE CASCADE,
    week       DATE    NOT NULL,
    messages   INTEGER NOT NULL DEFAULT 0,
    voice_ms   BIGINT  NOT NULL DEFAULT 0,
    PRIMARY KEY (channel_id, week)
);
CREATE INDEX channel_stats_weekly_week_idx ON channel_stats_weekly (week);

-- Who wrote or joined voice in a week, so that each member counts once in
-- `server_stats_weekly.active_members`. Personal data: gone after 13 weeks
-- (`servers::stats::ACTIVITY_WEEKS`) and with the account.
CREATE TABLE server_member_activity (
    server_id UUID NOT NULL REFERENCES servers (id) ON DELETE CASCADE,
    user_id   UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    week      DATE NOT NULL,
    PRIMARY KEY (server_id, user_id, week)
);
CREATE INDEX server_member_activity_user_idx ON server_member_activity (user_id);
CREATE INDEX server_member_activity_week_idx ON server_member_activity (week);
