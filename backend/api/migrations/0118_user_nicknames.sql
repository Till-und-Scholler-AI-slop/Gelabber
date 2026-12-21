-- GEL-313: a private name one account gives a friend (`nicknames`), which
-- only that account reads.
--
-- A row is set only while the two are friends, and stays when the
-- friendship ends until its owner removes it. It goes with either account
-- (the purge deletes what `ON DELETE CASCADE` names). Nothing but the
-- owner's own clients ever reads `nickname`.
CREATE TABLE user_nicknames (
    owner_id   UUID        NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    target_id  UUID        NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    nickname   TEXT        NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL,
    PRIMARY KEY (owner_id, target_id),
    CONSTRAINT user_nicknames_not_self CHECK (owner_id <> target_id),
    CONSTRAINT user_nicknames_length CHECK (char_length(nickname) BETWEEN 1 AND 32)
);
-- For the purge of the account a nickname names.
CREATE INDEX user_nicknames_target_idx ON user_nicknames (target_id);
