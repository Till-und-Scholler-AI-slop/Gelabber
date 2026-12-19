-- no-transaction
-- GEL-151: forwards share a stored file, so its key is no longer unique
-- (0111). This index takes over finding the rows of a file.
--
-- Built CONCURRENTLY, so uploads go on while it reads the table; that cannot
-- run in a transaction, hence its own migration with one statement. A build
-- that fails leaves an INVALID index behind: drop it
-- (`DROP INDEX CONCURRENTLY attachments_object_key_idx`) before the API
-- starts again, or IF NOT EXISTS keeps the invalid one.
CREATE INDEX CONCURRENTLY IF NOT EXISTS attachments_object_key_idx
    ON attachments (object_key);
