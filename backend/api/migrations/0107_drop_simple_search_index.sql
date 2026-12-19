-- no-transaction
-- GEL-141: the search reads messages_words_idx (0106) instead of this index
-- of whole words (0010). CONCURRENTLY, so message writes go on.
DROP INDEX CONCURRENTLY IF EXISTS messages_content_search_idx;
