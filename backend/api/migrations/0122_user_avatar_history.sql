-- GEL-332: the uploaded avatars a person replaced, newest `replaced_at`
-- first, at most 6 (`crate::avatars::recent`). The object of a row is
-- `avatars/{user_id}/{file}`; only its owner may load it while it is not the
-- current avatar. The current avatar is never in here. A row goes when its
-- picture becomes current again, is removed, is pushed out by newer ones or
-- the account is deleted (the purge deletes what `ON DELETE CASCADE` names,
-- after queueing the objects).
CREATE TABLE user_avatar_history (
    user_id     UUID        NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    file        UUID        NOT NULL,
    replaced_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, file)
);
