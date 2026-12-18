-- GEL-291: deleting an account starts a grace period, and the row stays as
-- a tombstone after the purge.
--
-- `deletion_due_at`: its owner asked to delete the account
-- (`DELETE /api/me`); it is deactivated until then and the purge worker
-- deletes it at that time. A sign-in that restores it clears it.
-- `deletion_keep_messages`: its messages in servers stay for the others,
-- without the name (`false`: they are deleted with the account).
-- `purged_at`: the purge is done. The row keeps only its id and dates, so
-- the messages that stay still have an author; everything else is reset.
ALTER TABLE users
    ADD COLUMN deletion_due_at        TIMESTAMPTZ,
    ADD COLUMN deletion_keep_messages BOOLEAN NOT NULL DEFAULT false,
    ADD COLUMN purged_at              TIMESTAMPTZ;

CREATE INDEX users_deletion_due_at_idx ON users (deletion_due_at)
    WHERE deletion_due_at IS NOT NULL;
CREATE INDEX users_purge_pending_idx ON users (deleted_at)
    WHERE deleted_at IS NOT NULL AND purged_at IS NULL;

-- A tombstone's username is its id, which no username can be (`-`), so it
-- never takes a name someone could want, nor collides with one.
ALTER TABLE users DROP CONSTRAINT users_username_format;
ALTER TABLE users ADD CONSTRAINT users_username_format CHECK (
    purged_at IS NOT NULL
    OR (username ~ '^[a-z0-9_.]{2,32}$' AND username !~ '\.\.')
);
