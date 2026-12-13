-- no-transaction
-- GEL-306: one message per author and send attempt (0051). Two sends of
-- the same attempt that race each other both pass the lookup before the
-- insert; this index makes the second insert fail, and that send answers
-- with the first one's message. It also serves that lookup.
--
-- Built CONCURRENTLY, so message writes go on while it reads the table;
-- that cannot run in a transaction, hence its own migration with one
-- statement. A build that fails leaves an INVALID index behind: drop it
-- (`DROP INDEX CONCURRENTLY messages_author_client_nonce_key`) before the
-- API starts again, or IF NOT EXISTS keeps the invalid one.
CREATE UNIQUE INDEX CONCURRENTLY IF NOT EXISTS messages_author_client_nonce_key
    ON messages (author_id, client_nonce) WHERE client_nonce IS NOT NULL;
