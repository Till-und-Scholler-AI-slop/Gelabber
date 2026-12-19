-- What a page says about itself beyond its text (GEL-124): its author, the
-- day it was published as the page writes it (no time zone can move it),
-- and its theme colour as `#rrggbb`. Rows from before keep them empty.
ALTER TABLE link_previews
    ADD COLUMN author       TEXT,
    ADD COLUMN published_on DATE,
    ADD COLUMN theme_color  TEXT;

-- The images after the first, which stays in `link_previews`. Stored and
-- served like it.
CREATE TABLE link_preview_images (
    preview_id  UUID     NOT NULL REFERENCES link_previews (id) ON DELETE CASCADE,
    position    SMALLINT NOT NULL CHECK (position BETWEEN 1 AND 3),
    image_key   TEXT     NOT NULL,
    width       INTEGER  NOT NULL CHECK (width > 0),
    height      INTEGER  NOT NULL CHECK (height > 0),
    PRIMARY KEY (preview_id, position)
);
