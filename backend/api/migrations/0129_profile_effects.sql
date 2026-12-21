-- GEL-335: what a person draws on their profile card besides the avatar
-- decoration: an effect, a frame, and the card tinted in the accent colour.
-- The clients draw all of it, so nothing is stored but the choice. The API
-- validates (`auth::validate`); these checks only keep any other write path
-- inside the same lists.
ALTER TABLE users
    ADD COLUMN profile_effect TEXT,
    ADD COLUMN card_frame     TEXT,
    ADD COLUMN card_tinted    BOOLEAN NOT NULL DEFAULT false;

ALTER TABLE users
    ADD CONSTRAINT users_profile_effect_known
        CHECK (profile_effect IN ('shimmer', 'stars', 'confetti')),
    ADD CONSTRAINT users_card_frame_known
        CHECK (card_frame IN ('line', 'double', 'gradient'));
