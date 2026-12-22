-- GEL-186: what a server's channel is for, in message formatting. NULL: no
-- topic. Conversations outside a server have none.
ALTER TABLE channels
    ADD COLUMN topic TEXT
        CONSTRAINT channels_topic_check
        CHECK (char_length(topic) BETWEEN 1 AND 1024),
    ADD CONSTRAINT channels_topic_kind_check
        CHECK (topic IS NULL OR kind IN ('text', 'voice'));
