-- GEL-111: the status text gets an optional emoji (one standard Unicode
-- emoji, stored in the canonical form reactions use) and an end. A status
-- whose `status_until` has passed reads as unset at once; the presence
-- worker's sweep then clears the three columns and announces the change.
-- Existing status texts keep no end.

ALTER TABLE users
    ADD COLUMN status_emoji TEXT NULL,
    ADD COLUMN status_until TIMESTAMPTZ NULL;
CREATE INDEX users_status_until ON users (status_until) WHERE status_until IS NOT NULL;
