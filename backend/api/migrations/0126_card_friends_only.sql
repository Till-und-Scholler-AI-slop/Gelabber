-- GEL-102: with `card_friends_only` on, only friends read the account's full
-- profile card; anyone else who may see it reads the reduced one, as someone
-- the account blocks does. Off is the rule from before, so no card changes.
ALTER TABLE users
    ADD COLUMN card_friends_only BOOLEAN NOT NULL DEFAULT false;
