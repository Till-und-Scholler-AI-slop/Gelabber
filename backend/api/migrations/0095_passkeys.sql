-- GEL-262: passkeys and security keys (WebAuthn) sign in without a
-- password, or stand in for the authenticator code.

-- `credential` is the serialized `webauthn_rs::prelude::Passkey`: the public
-- key, its signature counter and flags. `credential_id` repeats its id, so a
-- sign-in finds the row and no two accounts register the same key.
CREATE TABLE user_passkeys (
    id            UUID        PRIMARY KEY,
    user_id       UUID        NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    credential_id BYTEA       NOT NULL UNIQUE,
    name          TEXT        NOT NULL,
    credential    JSONB       NOT NULL,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_used_at  TIMESTAMPTZ
);
CREATE INDEX user_passkeys_user_id ON user_passkeys (user_id);

-- A ceremony between start and finish, and a desktop result between the
-- browser page and the app's exchange. The client holds an opaque token;
-- only its hash is stored. Expired rows are deleted on insert.
CREATE TABLE passkey_ceremonies (
    token_hash        BYTEA       PRIMARY KEY,
    kind              TEXT        NOT NULL
        CHECK (kind IN ('register', 'sign_in', 'second_factor', 'desktop')),
    user_id           UUID        REFERENCES users (id) ON DELETE CASCADE,
    state             JSONB,      -- webauthn-rs ceremony state; NULL for desktop
    desktop_challenge TEXT,       -- desktop only: the app's PKCE challenge
    expires_at        TIMESTAMPTZ NOT NULL
);
