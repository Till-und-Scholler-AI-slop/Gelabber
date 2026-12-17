-- GEL-183: accounts unused for API_ACCOUNT_RETENTION_DAYS are deleted
-- (`account::retention`). Every sign-in and session renewal sets
-- last_seen_on to the day. Existing accounts start at the day of this
-- migration, so nobody is due before the whole period has passed after it.
ALTER TABLE users
    ADD COLUMN last_seen_on DATE NOT NULL DEFAULT current_date,
    -- The deletion date the account was told of, or listed under in Betrieb
    -- without account mail; NULL while none is scheduled.
    ADD COLUMN retention_delete_on DATE,
    -- Warning mails sent for that date: 1 the first, 2 the reminder.
    ADD COLUMN retention_mails SMALLINT NOT NULL DEFAULT 0,
    ADD CONSTRAINT users_retention_mails_range CHECK (retention_mails BETWEEN 0 AND 2),
    ADD CONSTRAINT users_retention_mails_scheduled
        CHECK (retention_delete_on IS NOT NULL OR retention_mails = 0);

-- The worker's scan: accounts unused for long, and those scheduled.
CREATE INDEX users_last_seen_on_idx ON users (last_seen_on) WHERE deleted_at IS NULL;
CREATE INDEX users_retention_delete_on_idx ON users (retention_delete_on)
    WHERE retention_delete_on IS NOT NULL;
