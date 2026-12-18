-- GEL-258: two-factor sign-in with an authenticator app (TOTP, RFC 6238)
-- and one-time recovery codes.

-- `secret_enc` is the shared secret encrypted with `API_TOTP_KEY`
-- (`auth/two_factor/key.rs`). Two-factor is on once `confirmed_at` is set;
-- until then the row is a setup nobody finished. `last_step` is the time
-- step of the last accepted code, so each code works once.
CREATE TABLE user_totp (
    user_id      UUID        PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    secret_enc   BYTEA       NOT NULL,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    confirmed_at TIMESTAMPTZ,
    last_step    BIGINT
);

-- Only hashes are stored. They go with `user_totp`: turning two-factor off
-- is one delete there.
CREATE TABLE user_recovery_codes (
    user_id   UUID  NOT NULL REFERENCES user_totp (user_id) ON DELETE CASCADE,
    code_hash BYTEA NOT NULL,
    used_at   TIMESTAMPTZ,
    PRIMARY KEY (user_id, code_hash)
);

-- `sign_in`: the password or the provider was right, the code is missing.
ALTER TABLE account_tokens
    DROP CONSTRAINT account_tokens_purpose_check,
    ADD CONSTRAINT account_tokens_purpose_check
        CHECK (purpose IN ('verify_email', 'reset_password', 'sign_in'));
