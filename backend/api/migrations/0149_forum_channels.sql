-- GEL-272: forum channels. A forum is a channel that holds no messages of
-- its own but posts. A post is a channel too, of kind 'post' under its forum
-- (`parent_id`), so its messages, files, reactions, pins, read positions and
-- gateway topic are those of any channel. Its title is `channels.name`.
--
-- `parent_id` says nothing about the kind of the parent: threads in a text
-- channel would be children of it in the same way.
ALTER TABLE channels
    ADD COLUMN parent_id UUID,
    -- A forum whose new posts need at least one of its tags.
    ADD COLUMN require_tag BOOLEAN NOT NULL DEFAULT false,
    ADD CONSTRAINT channels_parent_fk FOREIGN KEY (parent_id, server_id)
        REFERENCES channels (id, server_id) ON DELETE CASCADE;
CREATE INDEX channels_parent_idx ON channels (parent_id) WHERE parent_id IS NOT NULL;

ALTER TABLE channels DROP CONSTRAINT channels_kind_check;
ALTER TABLE channels ADD CONSTRAINT channels_kind_check
    CHECK (kind IN ('text', 'voice', 'dm', 'group', 'forum', 'post'));

ALTER TABLE channels DROP CONSTRAINT channels_dm_shape;
ALTER TABLE channels ADD CONSTRAINT channels_dm_shape CHECK (
    (kind = 'dm'
        AND server_id IS NULL
        AND category_id IS NULL
        AND pair_key IS NOT NULL
        AND parent_id IS NULL)
    OR (kind = 'group'
        AND server_id IS NULL
        AND category_id IS NULL
        AND pair_key IS NULL
        AND parent_id IS NULL)
    OR (kind IN ('text', 'voice', 'forum')
        AND server_id IS NOT NULL
        AND pair_key IS NULL
        AND parent_id IS NULL)
    OR (kind = 'post'
        AND server_id IS NOT NULL
        AND category_id IS NULL
        AND pair_key IS NULL
        AND parent_id IS NOT NULL)
);
ALTER TABLE channels ADD CONSTRAINT channels_require_tag_kind_check
    CHECK (NOT require_tag OR kind = 'forum');

-- A forum's topic is the guideline its members read before they post.
ALTER TABLE channels DROP CONSTRAINT channels_topic_kind_check;
ALTER TABLE channels ADD CONSTRAINT channels_topic_kind_check
    CHECK (topic IS NULL OR kind IN ('text', 'voice', 'forum'));

-- What only a post has. `forum_id` is the channel's `parent_id`, here so
-- that one index lists a forum in each of its orders.
CREATE TABLE posts (
    channel_id       UUID        PRIMARY KEY REFERENCES channels (id) ON DELETE CASCADE,
    forum_id         UUID        NOT NULL REFERENCES channels (id) ON DELETE CASCADE,
    author_id        UUID        NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    -- NULL once its author or a moderator deleted it: the replies stay.
    first_message_id UUID        REFERENCES messages (id) ON DELETE SET NULL,
    created_at       TIMESTAMPTZ NOT NULL,
    -- When the newest message was sent, the first one included.
    last_activity_at TIMESTAMPTZ NOT NULL,
    pinned_at        TIMESTAMPTZ,
    closed_at        TIMESTAMPTZ
);
CREATE INDEX posts_by_activity_idx ON posts (forum_id, last_activity_at DESC, channel_id DESC);
CREATE INDEX posts_by_age_idx ON posts (forum_id, created_at DESC, channel_id DESC);
CREATE INDEX posts_pinned_idx ON posts (forum_id, pinned_at) WHERE pinned_at IS NOT NULL;
CREATE INDEX posts_author_idx ON posts (author_id);
CREATE UNIQUE INDEX posts_first_message_idx ON posts (first_message_id);

CREATE TABLE forum_tags (
    id         UUID    PRIMARY KEY DEFAULT gen_random_uuid(),
    forum_id   UUID    NOT NULL REFERENCES channels (id) ON DELETE CASCADE,
    name       TEXT    NOT NULL CHECK (char_length(name) BETWEEN 1 AND 32),
    -- One standard emoji, or none.
    emoji      TEXT,
    position   INTEGER NOT NULL
);
CREATE UNIQUE INDEX forum_tags_name_idx ON forum_tags (forum_id, lower(name));

CREATE TABLE post_tags (
    post_id UUID NOT NULL REFERENCES posts (channel_id) ON DELETE CASCADE,
    tag_id  UUID NOT NULL REFERENCES forum_tags (id) ON DELETE CASCADE,
    PRIMARY KEY (post_id, tag_id)
);
CREATE INDEX post_tags_tag_idx ON post_tags (tag_id);

-- A forum may carry a content warning (GEL-264), and it stands for its posts.
ALTER TABLE channels DROP CONSTRAINT channels_content_warning_kind_check;
ALTER TABLE channels ADD CONSTRAINT channels_content_warning_kind_check
    CHECK (content_warning IS NULL OR kind IN ('text', 'voice', 'forum'));

-- As in 0148, and a post is confirmed with its forum.
CREATE OR REPLACE FUNCTION channel_acknowledged_by(p_channel UUID, p_user UUID) RETURNS BOOLEAN
LANGUAGE sql STABLE AS $$
    SELECT c.content_warning IS NULL
        OR EXISTS (SELECT 1 FROM content_acknowledgements a
                   WHERE a.channel_id = c.id AND a.user_id = p_user
                     AND a.content_warning IN ('adult', c.content_warning))
    FROM channels asked JOIN channels c ON c.id = COALESCE(asked.parent_id, asked.id)
    WHERE asked.id = p_channel
$$;

-- Who hears of a post's replies. A row with `following` false is someone who
-- stopped: their next reply does not make them follow again. Leaving the
-- server drops the row, as it does the read position.
CREATE TABLE post_follows (
    post_id   UUID    NOT NULL REFERENCES posts (channel_id) ON DELETE CASCADE,
    user_id   UUID    NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    server_id UUID    NOT NULL,
    following BOOLEAN NOT NULL,
    PRIMARY KEY (post_id, user_id),
    FOREIGN KEY (server_id, user_id)
        REFERENCES server_members (server_id, user_id) ON DELETE CASCADE
);
CREATE INDEX post_follows_user_idx ON post_follows (user_id) WHERE following;
CREATE INDEX post_follows_member_idx ON post_follows (server_id, user_id);

-- As in 0120, and a channel under another one is seen by whoever sees that
-- one: its own lists stay empty.
CREATE OR REPLACE FUNCTION channel_visible_to(p_channel UUID, p_user UUID) RETURNS BOOLEAN
LANGUAGE sql STABLE AS $$
  SELECT CASE WHEN c.server_id IS NULL
    THEN EXISTS (SELECT 1 FROM channel_members cm
                  WHERE cm.channel_id = c.id AND cm.user_id = p_user)
    ELSE s.owner_id = p_user
      OR ((s.member_permissions & 131072 <> 0
           OR EXISTS (SELECT 1 FROM server_member_roles mr
                        JOIN server_roles r ON r.id = mr.role_id
                       WHERE mr.server_id = c.server_id AND mr.user_id = p_user
                         AND r.permissions & 131072 <> 0))
          AND (NOT c.limited
               OR EXISTS (SELECT 1 FROM channel_roles cr
                            JOIN server_member_roles mr
                              ON mr.role_id = cr.role_id AND mr.server_id = cr.server_id
                             AND mr.user_id = p_user
                           WHERE cr.channel_id = c.id)
               OR EXISTS (SELECT 1 FROM channel_access_members am
                           WHERE am.channel_id = c.id AND am.user_id = p_user)))
      OR EXISTS (SELECT 1 FROM server_member_roles mr
                   JOIN server_roles r ON r.id = mr.role_id
                  WHERE mr.server_id = c.server_id AND mr.user_id = p_user
                    AND r.permissions & 512 <> 0)
    END
  FROM channels asked
  JOIN channels c ON c.id = COALESCE(asked.parent_id, asked.id)
  LEFT JOIN servers s ON s.id = c.server_id
  WHERE asked.id = p_channel
$$;

-- As in 0115, likewise.
CREATE OR REPLACE FUNCTION channel_talks_to(p_channel UUID, p_user UUID) RETURNS BOOLEAN
LANGUAGE sql STABLE AS $$
  SELECT s.afk_channel_id IS DISTINCT FROM c.id AND (
         c.server_id IS NULL OR NOT c.send_limited OR s.owner_id = p_user
      OR EXISTS (SELECT 1 FROM channel_send_roles cr
                   JOIN server_member_roles mr
                     ON mr.role_id = cr.role_id AND mr.server_id = cr.server_id
                    AND mr.user_id = p_user
                  WHERE cr.channel_id = c.id)
      OR EXISTS (SELECT 1 FROM server_member_roles mr
                   JOIN server_roles r ON r.id = mr.role_id
                  WHERE mr.server_id = c.server_id AND mr.user_id = p_user
                    AND r.permissions & 512 <> 0))
  FROM channels asked
  JOIN channels c ON c.id = COALESCE(asked.parent_id, asked.id)
  LEFT JOIN servers s ON s.id = c.server_id
  WHERE asked.id = p_channel
$$;

-- A server's own channels without the posts under them: what every list of
-- its channels reads, however many posts it has.
CREATE INDEX channels_listed_idx ON channels (server_id) WHERE parent_id IS NULL;

-- The search finds a post by its title as it finds a message by its text
-- (0105, 0106).
CREATE INDEX channels_post_title_idx ON channels USING gin (message_words(name))
    WHERE kind = 'post';
