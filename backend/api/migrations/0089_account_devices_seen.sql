-- GEL-254: the kinds of device (client and system, as sessions records
-- them) an account signed in from, so a sign-in from another one can be
-- told to its owner. The rows outlive the sessions, which are deleted when
-- they end (auth::seen_devices).
CREATE TABLE account_devices_seen (
    user_id      UUID        NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    client       TEXT        NOT NULL,
    os           TEXT        NOT NULL,
    last_seen_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- The sign-in that brought this kind as a new device; NULL for the
    -- account's first sign-in and for what was known before.
    new_at       TIMESTAMPTZ,
    PRIMARY KEY (user_id, client, os)
);

INSERT INTO account_devices_seen (user_id, client, os, last_seen_at)
SELECT user_id, device_client, device_os, max(last_used_at)
FROM sessions GROUP BY user_id, device_client, device_os;

-- An account without any row has never signed in, and its first sign-in is
-- not told. One whose sessions have all ended did sign in before: it gets a
-- row that is long out of date, so its next sign-in counts as new.
INSERT INTO account_devices_seen (user_id, client, os, last_seen_at)
SELECT id, 'unknown', 'other', 'epoch' FROM users u
WHERE email_verified_at IS NOT NULL
  AND NOT EXISTS (SELECT 1 FROM account_devices_seen WHERE user_id = u.id);
