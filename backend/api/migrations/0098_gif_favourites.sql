-- GEL-351: a GIF goes out together with the text around it, and people keep
-- the GIFs they like.

-- Only the shape of `gif` is left to check. NOT VALID: the dropped constraint
-- held it for every row there is, so the table need not be read again.
ALTER TABLE messages DROP CONSTRAINT messages_gif_alone;
ALTER TABLE messages ADD CONSTRAINT messages_gif_object
    CHECK (gif IS NULL OR jsonb_typeof(gif) = 'object') NOT VALID;

-- `gif` is what a message stores, in the picker's rendition: the provider's
-- slug, title, size and media addresses, never the picture. At most 100 per
-- account (`gifs::favourites::MAX`).
CREATE TABLE gif_favourites (
    user_id    UUID        NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    slug       TEXT        NOT NULL,
    gif        JSONB       NOT NULL CHECK (jsonb_typeof(gif) = 'object'),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, slug)
);
