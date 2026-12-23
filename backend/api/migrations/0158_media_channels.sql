-- GEL-276: media channels. A media channel is a forum (0149) that shows its
-- posts as a gallery: the first message of a post needs a file, and its title
-- may be empty (`channels.name = ''`). Posts, tags and follows are the
-- forums' tables; `forum_id` is the media channel there.
ALTER TABLE channels DROP CONSTRAINT channels_kind_check;
ALTER TABLE channels ADD CONSTRAINT channels_kind_check
    CHECK (kind IN ('text', 'voice', 'dm', 'group', 'forum', 'media', 'post'));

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
    OR (kind IN ('text', 'voice', 'forum', 'media')
        AND server_id IS NOT NULL
        AND pair_key IS NULL
        AND parent_id IS NULL)
    OR (kind = 'post'
        AND server_id IS NOT NULL
        AND category_id IS NULL
        AND pair_key IS NULL
        AND parent_id IS NOT NULL)
);

ALTER TABLE channels DROP CONSTRAINT channels_require_tag_kind_check;
ALTER TABLE channels ADD CONSTRAINT channels_require_tag_kind_check
    CHECK (NOT require_tag OR kind IN ('forum', 'media'));

ALTER TABLE channels DROP CONSTRAINT channels_topic_kind_check;
ALTER TABLE channels ADD CONSTRAINT channels_topic_kind_check
    CHECK (topic IS NULL OR kind IN ('text', 'voice', 'forum', 'media'));

ALTER TABLE channels DROP CONSTRAINT channels_content_warning_kind_check;
ALTER TABLE channels ADD CONSTRAINT channels_content_warning_kind_check
    CHECK (content_warning IS NULL OR kind IN ('text', 'voice', 'forum', 'media'));
