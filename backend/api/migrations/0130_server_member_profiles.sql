-- GEL-94: what a member shows in one server in place of their account's
-- picture, banner, about text and pronouns; NULL: the account's value. Like
-- `nickname` (GEL-91) they go with the membership row, so leaving, a kick, a
-- ban, a prune, the deletion of the account and of the server delete them.
-- The limits are those of `users` (0013, 0121). A picture is the object its
-- path names after `/api/`: `server-avatars/{server}/{user}/{file}` and
-- `server-banners/{server}/{user}/{file}` (`servers::member_profile`).
ALTER TABLE server_members
    ADD COLUMN avatar_url TEXT,
    ADD COLUMN banner_url TEXT,
    ADD COLUMN bio        TEXT,
    ADD COLUMN pronouns   TEXT,
    ADD CONSTRAINT server_members_avatar_url_own CHECK (
        avatar_url ~ ('^/api/server-avatars/' || server_id::text || '/' || user_id::text
            || '/[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$')),
    ADD CONSTRAINT server_members_banner_url_own CHECK (
        banner_url ~ ('^/api/server-banners/' || server_id::text || '/' || user_id::text
            || '/[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$')),
    ADD CONSTRAINT server_members_bio_length CHECK (char_length(bio) BETWEEN 1 AND 300),
    ADD CONSTRAINT server_members_pronouns_length CHECK (char_length(pronouns) BETWEEN 1 AND 40);

-- A picture goes with the row that shows it, or when another replaces it, in
-- the same transaction; the cleanup worker deletes the object.
CREATE FUNCTION server_member_picture_cleanup() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO storage_cleanup (object_key, retain_until)
        SELECT substr(gone.url, length('/api/') + 1), now()
        FROM (VALUES
            (OLD.avatar_url, CASE WHEN TG_OP = 'UPDATE' THEN NEW.avatar_url END),
            (OLD.banner_url, CASE WHEN TG_OP = 'UPDATE' THEN NEW.banner_url END)
        ) AS gone (url, stays)
        WHERE gone.url IS NOT NULL AND gone.url IS DISTINCT FROM gone.stays
        ON CONFLICT (object_key) DO UPDATE SET next_attempt = now();
    RETURN NULL;
END $$;
CREATE TRIGGER server_member_picture_deleted AFTER DELETE ON server_members
    FOR EACH ROW WHEN (OLD.avatar_url IS NOT NULL OR OLD.banner_url IS NOT NULL)
    EXECUTE FUNCTION server_member_picture_cleanup();
CREATE TRIGGER server_member_picture_replaced AFTER UPDATE OF avatar_url, banner_url ON server_members
    FOR EACH ROW WHEN (OLD.avatar_url IS NOT NULL OR OLD.banner_url IS NOT NULL)
    EXECUTE FUNCTION server_member_picture_cleanup();
