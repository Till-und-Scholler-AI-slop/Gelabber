-- GEL-349: a server's own emoji, for its messages and reactions. The picture
-- is the object `server-emoji/{server_id}/{id}`; it never changes, only the
-- name does. A message or reaction names one as `<:name:id>`.

CREATE TABLE server_emoji (
    id          UUID        PRIMARY KEY,
    server_id   UUID        NOT NULL REFERENCES servers (id) ON DELETE CASCADE,
    name        TEXT        NOT NULL CHECK (name ~ '^[A-Za-z0-9_]{2,32}$'),
    -- NULL once they left the server, which deleting the account does too.
    uploader_id UUID,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    FOREIGN KEY (server_id, uploader_id) REFERENCES server_members (server_id, user_id)
        ON DELETE SET NULL (uploader_id)
);
CREATE UNIQUE INDEX server_emoji_name_idx ON server_emoji (server_id, lower(name));

-- The picture goes with its row, also when the server is deleted.
CREATE FUNCTION server_emoji_delete_intent() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO storage_cleanup (object_key, retain_until)
        VALUES ('server-emoji/' || OLD.server_id || '/' || OLD.id, now())
        ON CONFLICT (object_key) DO UPDATE SET next_attempt = now();
    RETURN OLD;
END $$;
CREATE TRIGGER server_emoji_cleanup BEFORE DELETE ON server_emoji
    FOR EACH ROW EXECUTE FUNCTION server_emoji_delete_intent();

-- Deleting an emoji finds its reactions by the id at the end of `<:name:id>`:
-- the name in it may be an old one.
CREATE INDEX message_reactions_server_emoji_idx ON message_reactions (right(emoji, 37))
    WHERE emoji LIKE '<:%';
