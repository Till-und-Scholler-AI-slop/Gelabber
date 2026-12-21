-- GEL-98: the owner of a server gives its listing a short tag, and a member
-- may wear one next to their name. Who sees it is decided on every read
-- (`directory::tags`): only while the server is listed, neither delisted nor
-- blocked. The API validates (`directory::validate`); these checks only keep
-- any other write path inside the same limits.

ALTER TABLE server_listings
    ADD COLUMN tag       TEXT,
    -- Canonical emoji (`messages::reactions::canonical`), as a role's icon.
    ADD COLUMN tag_emoji TEXT;

ALTER TABLE server_listings
    ADD CONSTRAINT server_listings_tag_length CHECK (char_length(tag) BETWEEN 2 AND 4),
    ADD CONSTRAINT server_listings_tag_emoji_length
        CHECK (octet_length(tag_emoji) BETWEEN 1 AND 64),
    ADD CONSTRAINT server_listings_tag_emoji_with_tag CHECK (tag_emoji IS NULL OR tag IS NOT NULL);

-- The server whose tag the person chose. Only a member's choice can stand:
-- leaving, a kick, a ban and the server's deletion clear it with the
-- membership, so it does not come back after rejoining.
ALTER TABLE users
    ADD COLUMN shown_tag_server_id UUID,
    ADD CONSTRAINT users_shown_tag_member
        FOREIGN KEY (shown_tag_server_id, id) REFERENCES server_members (server_id, user_id)
        ON DELETE SET NULL (shown_tag_server_id);

CREATE INDEX users_shown_tag_server_id_idx ON users (shown_tag_server_id)
    WHERE shown_tag_server_id IS NOT NULL;

-- People whose tag may look different now, for the worker that announces it
-- (`directory::tags::announce`). Written by the triggers below in the
-- transaction of the change, whatever made it, so none is lost with the
-- process. A person may be in it more than once. No foreign key: its check
-- would lock every wearer's row for the owner's request.
CREATE TABLE server_tag_changes (
    id      BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    user_id UUID   NOT NULL
);

CREATE FUNCTION shown_tag_changed() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO server_tag_changes (user_id) VALUES (NEW.id);
    RETURN NULL;
END;
$$;

CREATE TRIGGER users_shown_tag_changed
    AFTER UPDATE OF shown_tag_server_id ON users
    FOR EACH ROW WHEN (OLD.shown_tag_server_id IS DISTINCT FROM NEW.shown_tag_server_id)
    EXECUTE FUNCTION shown_tag_changed();

CREATE FUNCTION server_tag_changed() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    changed UUID;
BEGIN
    IF TG_TABLE_NAME = 'servers' THEN
        changed := NEW.id;
    ELSE
        changed := NEW.server_id;
    END IF;
    INSERT INTO server_tag_changes (user_id)
        SELECT id FROM users WHERE shown_tag_server_id = changed;
    RETURN NULL;
END;
$$;

CREATE TRIGGER server_listings_tag_changed
    AFTER UPDATE OF listed, tag, tag_emoji ON server_listings
    FOR EACH ROW WHEN ((OLD.listed, OLD.tag, OLD.tag_emoji)
                       IS DISTINCT FROM (NEW.listed, NEW.tag, NEW.tag_emoji))
    EXECUTE FUNCTION server_tag_changed();

CREATE TRIGGER servers_tag_visibility_changed
    AFTER UPDATE OF delisted_at, blocked_at ON servers
    FOR EACH ROW WHEN ((OLD.delisted_at IS NULL, OLD.blocked_at IS NULL)
                       IS DISTINCT FROM (NEW.delisted_at IS NULL, NEW.blocked_at IS NULL))
    EXECUTE FUNCTION server_tag_changed();
