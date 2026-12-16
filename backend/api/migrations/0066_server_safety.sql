-- GEL-154: a server's spam limits. `mention_limit` caps the distinct users
-- and roles one message names (NULL: no limit); a person whose name
-- contains one of `blocked_name_words` (stored trimmed and lowercased)
-- cannot join. No row means no limit and no words.
CREATE TABLE server_safety (
    server_id UUID PRIMARY KEY REFERENCES servers(id) ON DELETE CASCADE,
    mention_limit SMALLINT NULL CHECK (mention_limit BETWEEN 5 AND 100),
    blocked_name_words TEXT[] NOT NULL DEFAULT '{}',
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
