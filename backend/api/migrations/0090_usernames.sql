-- Usernames (GEL-269): the name an account is found under, next to the
-- display name, which any number of accounts may share.
--
-- 2 to 32 of a-z, 0-9, `_` and `.`, no two dots in a row. Only lower case is
-- stored, so the unique index is case-insensitive.

-- What a generated username starts with: the display name in those
-- characters (`Lena Müller` → `lena.mueller`), at most 24 of them, never
-- ending in a digit or a dot; `user` when nothing of it is left. With
-- a number after it, `base || number` names one base and one number only.
CREATE FUNCTION username_base(name TEXT) RETURNS TEXT LANGUAGE sql IMMUTABLE AS $$
    SELECT COALESCE(NULLIF(regexp_replace(left(btrim(
        regexp_replace(regexp_replace(regexp_replace(regexp_replace(
            replace(lower(normalize(name, NFKD)), 'ß', 'ss'),
            '([aou])\u0308', '\1e', 'g'),
            '[\s-]+', '.', 'g'),
            '[^a-z0-9_.]+', '', 'g'),
            '\.{2,}', '.', 'g'),
        '.'), 24), '[0-9.]+$', ''), ''), 'user')
$$;

-- `username_chosen`: the person picked it. `false` is a generated one, and
-- the clients ask once for a name of their own.
-- `username_changed_at`: the changes that still count against the limit
-- (two in seven days, `auth::username`).
ALTER TABLE users
    ADD COLUMN username            TEXT,
    ADD COLUMN username_chosen     BOOLEAN       NOT NULL DEFAULT false,
    ADD COLUMN username_changed_at TIMESTAMPTZ[] NOT NULL DEFAULT '{}';

UPDATE users SET username = numbered.username
FROM (
    SELECT id, base || row_number() OVER (PARTITION BY base ORDER BY created_at, id) AS username
    FROM (SELECT id, created_at, username_base(name) AS base FROM users) bases
) numbered
WHERE numbered.id = users.id;

ALTER TABLE users
    ALTER COLUMN username SET NOT NULL,
    ADD CONSTRAINT users_username_format
        CHECK (username ~ '^[a-z0-9_.]{2,32}$' AND username !~ '\.\.');
CREATE UNIQUE INDEX users_username_key ON users (username);

-- A username someone gave up, kept from everyone else for 30 days. It goes
-- with the account.
CREATE TABLE released_usernames (
    username     TEXT        PRIMARY KEY,
    user_id      UUID        NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    released_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX released_usernames_user_idx ON released_usernames (user_id);
