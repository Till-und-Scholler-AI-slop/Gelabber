-- GEL-266: a new device signs in once a signed-in device of the account
-- approves the code it shows. The new device holds the code and a poll
-- secret; only their hashes are stored, and nothing about where it is.

-- `device_client`, `device_os` and `device_version` are the codes of
-- `sessions` (`auth/device.rs`), shown to the approver. A row lives two
-- minutes until approved, then a minute for the new device to pick up its
-- session, which deletes it. Expired rows are deleted on insert.
CREATE TABLE device_sign_ins (
    id             UUID        PRIMARY KEY,
    code_hash      BYTEA       NOT NULL UNIQUE,
    poll_hash      BYTEA       NOT NULL UNIQUE,
    device_client  TEXT        NOT NULL,
    device_os      TEXT        NOT NULL,
    device_version TEXT,
    created_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
    expires_at     TIMESTAMPTZ NOT NULL,
    approved_by    UUID        REFERENCES users (id) ON DELETE CASCADE,
    approved_at    TIMESTAMPTZ
);
