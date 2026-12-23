-- GEL-264: a channel marked "Spoiler" or "18+" and a server marked "18+"
-- show a notice until a person confirms it. NULL: no warning.
ALTER TABLE channels
    ADD COLUMN content_warning TEXT
        CONSTRAINT channels_content_warning_check
        CHECK (content_warning IN ('spoiler', 'adult')),
    ADD CONSTRAINT channels_content_warning_kind_check
        CHECK (content_warning IS NULL OR kind IN ('text', 'voice'));

ALTER TABLE servers ADD COLUMN adult BOOLEAN NOT NULL DEFAULT false;

-- Who confirmed which notice: one row per person and channel, with the
-- warning they confirmed, or per person and server. Goes with any of them.
CREATE TABLE content_acknowledgements (
    user_id         UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    channel_id      UUID REFERENCES channels (id) ON DELETE CASCADE,
    server_id       UUID REFERENCES servers (id) ON DELETE CASCADE,
    content_warning TEXT CHECK (content_warning IN ('spoiler', 'adult')),
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT content_acknowledgements_scope_check
        CHECK (num_nonnulls(channel_id, server_id) = 1
               AND (channel_id IS NULL) = (content_warning IS NULL)),
    UNIQUE (channel_id, user_id),
    UNIQUE (server_id, user_id)
);

CREATE INDEX content_acknowledgements_user_idx ON content_acknowledgements (user_id);

-- Whether p_user confirmed the channel's warning as it stands; true without
-- one. Who confirmed "18+" is not asked again for "Spoiler".
CREATE FUNCTION channel_acknowledged_by(p_channel UUID, p_user UUID) RETURNS BOOLEAN
LANGUAGE sql STABLE AS $$
    SELECT c.content_warning IS NULL
        OR EXISTS (SELECT 1 FROM content_acknowledgements a
                   WHERE a.channel_id = c.id AND a.user_id = p_user
                     AND a.content_warning IN ('adult', c.content_warning))
    FROM channels c WHERE c.id = p_channel
$$;

-- Whether previews leave out what is written in p_channel for p_user: its
-- notice, or its server's, is not confirmed yet. False for a DM or a group.
CREATE FUNCTION content_hidden_from(p_channel UUID, p_user UUID) RETURNS BOOLEAN
LANGUAGE sql STABLE AS $$
    SELECT NOT channel_acknowledged_by(c.id, p_user)
        OR (COALESCE(s.adult, false)
            AND NOT EXISTS (SELECT 1 FROM content_acknowledgements a
                            WHERE a.server_id = s.id AND a.user_id = p_user))
    FROM channels c LEFT JOIN servers s ON s.id = c.server_id
    WHERE c.id = p_channel
$$;
