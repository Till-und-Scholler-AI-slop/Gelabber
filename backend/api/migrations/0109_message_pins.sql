-- GEL-116: messages pinned in their channel or DM, at most 50 each
-- (`messages::pins::MAX`), newest pin first.
CREATE TABLE message_pins (
    message_id UUID        PRIMARY KEY REFERENCES messages (id) ON DELETE CASCADE,
    channel_id UUID        NOT NULL REFERENCES channels (id) ON DELETE CASCADE,
    pinned_by  UUID        REFERENCES users (id) ON DELETE SET NULL,
    pinned_at  TIMESTAMPTZ NOT NULL
);
CREATE INDEX message_pins_channel ON message_pins (channel_id, pinned_at DESC);
CREATE INDEX message_pins_pinned_by ON message_pins (pinned_by);

-- When someone last opened the pin list of a channel: what was pinned after
-- that puts a dot on its icon.
CREATE TABLE pin_views (
    user_id    UUID        NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    channel_id UUID        NOT NULL REFERENCES channels (id) ON DELETE CASCADE,
    seen_at    TIMESTAMPTZ NOT NULL,
    PRIMARY KEY (user_id, channel_id)
);
CREATE INDEX pin_views_channel ON pin_views (channel_id);
