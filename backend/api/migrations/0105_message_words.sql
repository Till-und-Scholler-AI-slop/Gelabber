-- GEL-141: the words of a message as the search compares them: as written,
-- and their stems in German and in English. One function for the index
-- (0106) and the queries, which must be the same expression. PostgreSQL does
-- not notice when it changes: what it returns is never edited, a later
-- version gets a new name and a new index.
CREATE FUNCTION message_words(content TEXT) RETURNS tsvector
LANGUAGE sql IMMUTABLE PARALLEL SAFE AS $$
    SELECT to_tsvector('pg_catalog.simple', content)
        || to_tsvector('pg_catalog.german', content)
        || to_tsvector('pg_catalog.english', content)
$$;
