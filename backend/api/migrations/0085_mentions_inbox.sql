-- no-transaction
-- GEL-221: the inbox lists a user's mentions of the last 30 days across all
-- their servers and DMs (`messages/inbox.rs`). The messages that name them
-- are found through this index instead of every channel's mentioning rows;
-- `@everyone` still walks `messages_channel_mentioning_at_idx` per channel.
-- Most messages mention nobody, so the empty arrays stay out of it, and the
-- query repeats this predicate so the planner can use the index.
--
-- Built CONCURRENTLY, so message writes go on while it reads the table;
-- that cannot run in a transaction, hence its own migration with one
-- statement. A build that fails leaves an INVALID index behind: drop it
-- (`DROP INDEX CONCURRENTLY messages_mentions_gin`) before the API starts
-- again, or IF NOT EXISTS keeps the invalid one.
CREATE INDEX CONCURRENTLY IF NOT EXISTS messages_mentions_gin
    ON messages USING gin (mentions) WHERE mentions <> '{}';
