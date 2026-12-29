-- GEL-799: an approved device sign-in ends with the session that approved
-- it, however that session ends (sign-out, password change, deactivation).
ALTER TABLE device_sign_ins
    ADD COLUMN approved_session BYTEA REFERENCES sessions (token_hash) ON DELETE CASCADE;
