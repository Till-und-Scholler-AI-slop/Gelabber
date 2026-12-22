-- GEL-156: the text a server shows at the top of its overview, in message
-- formatting (`servers::welcome`). NULL: none. `welcome_updated_at` is when
-- the text last changed; clients keep a collapsed text collapsed until then.
ALTER TABLE servers
    ADD COLUMN welcome_text TEXT
        CONSTRAINT servers_welcome_text_check
        CHECK (char_length(welcome_text) BETWEEN 1 AND 2000),
    ADD COLUMN welcome_updated_at TIMESTAMPTZ,
    ADD CONSTRAINT servers_welcome_updated_at_check
        CHECK ((welcome_text IS NULL) = (welcome_updated_at IS NULL));
