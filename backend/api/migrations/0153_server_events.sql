-- GEL-280: events a server plans in one of its voice channels. A cancelled
-- event is deleted, and deleting its channel deletes it too; one that ended
-- goes 30 days later (`servers::events`). `created_by` is NULL once that
-- account is deleted. `notified_at`: the start was announced to those going.
CREATE TABLE server_events (
    id          UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    server_id   UUID        NOT NULL,
    channel_id  UUID        NOT NULL,
    title       TEXT        NOT NULL CHECK (char_length(title) BETWEEN 1 AND 100),
    description TEXT        NOT NULL CHECK (char_length(description) <= 1000),
    starts_at   TIMESTAMPTZ NOT NULL,
    ends_at     TIMESTAMPTZ CHECK (ends_at > starts_at),
    created_by  UUID        REFERENCES users (id) ON DELETE SET NULL,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    notified_at TIMESTAMPTZ,
    UNIQUE (id, server_id),
    FOREIGN KEY (channel_id, server_id) REFERENCES channels (id, server_id) ON DELETE CASCADE
);
CREATE INDEX server_events_server ON server_events (server_id, starts_at);
CREATE INDEX server_events_channel ON server_events (channel_id);
CREATE INDEX server_events_created_by ON server_events (created_by);
CREATE INDEX server_events_starts_at ON server_events (starts_at);
CREATE INDEX server_events_due ON server_events (starts_at) WHERE notified_at IS NULL;

-- Who is going. Leaving the server, a kick, a ban and a deleted account
-- drop the mark with the membership.
CREATE TABLE server_event_going (
    event_id   UUID        NOT NULL,
    server_id  UUID        NOT NULL,
    user_id    UUID        NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (event_id, user_id),
    FOREIGN KEY (event_id, server_id) REFERENCES server_events (id, server_id) ON DELETE CASCADE,
    FOREIGN KEY (server_id, user_id) REFERENCES server_members (server_id, user_id) ON DELETE CASCADE
);
CREATE INDEX server_event_going_member ON server_event_going (server_id, user_id);
