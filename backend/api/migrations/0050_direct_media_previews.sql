-- What a link answered with (GEL-159). 'page' is every row so far: an
-- HTML page's card. A link straight at a picture stores the picture as the
-- row's image ('image', with `image_animated` when it has more than one
-- frame); one straight at a video or audio file stores only its kind and
-- file name ('video', 'audio'), and the viewer's player loads it from its
-- host after a click.
ALTER TABLE link_previews
    ADD COLUMN kind TEXT NOT NULL DEFAULT 'page'
        CHECK (kind IN ('page', 'image', 'video', 'audio')),
    ADD COLUMN image_animated BOOLEAN NOT NULL DEFAULT false;
