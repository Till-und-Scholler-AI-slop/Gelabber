-- no-transaction
-- GEL-141: the index of the message search, on an expression, so that the
-- upgrade does not rewrite `messages`.
--
-- Built CONCURRENTLY, so message writes go on while it reads the table;
-- that cannot run in a transaction, hence its own migration with one
-- statement. A build that fails leaves an INVALID index behind: drop it
-- (`DROP INDEX CONCURRENTLY messages_words_idx`) before the API starts
-- again, or IF NOT EXISTS keeps the invalid one.
CREATE INDEX CONCURRENTLY IF NOT EXISTS messages_words_idx
    ON messages USING GIN (message_words(content));
