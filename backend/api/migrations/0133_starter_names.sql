-- GEL-115: which of a new server's first channels and categories this is,
-- until someone renames it: each reader then sees its name in their own
-- language (`i18n::Starter`). `name` keeps the one in the creator's
-- language. NULL for everything else and for every row from before, since
-- nobody can tell whether its name was chosen.
ALTER TABLE categories
    ADD COLUMN starter_key TEXT
        CONSTRAINT categories_starter_key_check
        CHECK (starter_key IN ('text_channels', 'voice_channels'));
ALTER TABLE channels
    ADD COLUMN starter_key TEXT
        CONSTRAINT channels_starter_key_check
        CHECK (starter_key IN ('general', 'living_room'));
