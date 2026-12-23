-- GEL-192: the folders an account groups its servers into on its rail. A
-- folder has no place of its own: its servers follow one another in
-- `server_members.rail_position`, and it stands where the first of them does.
CREATE TABLE rail_folders (
    user_id UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    -- Chosen by the client, so only unique within the account.
    id      UUID NOT NULL,
    name    TEXT CHECK (char_length(name) BETWEEN 1 AND 32),
    -- The palette of `server_roles.color` (0056).
    color   TEXT CHECK (color IN ('amber', 'blue', 'green', 'pink', 'violet', 'coral', 'red',
                                  'yellow', 'lime', 'teal', 'indigo', 'fuchsia')),
    PRIMARY KEY (user_id, id)
);

-- The member's folder with the server in it. It may name one that is gone:
-- without a foreign key, dissolving a folder writes no other membership. A
-- `SET NULL` would, and two servers left at once would then wait for each
-- other's row in a deadlock.
ALTER TABLE server_members ADD COLUMN rail_folder_id UUID;

-- A folder holds two servers or more. Whatever ends a membership (leaving, a
-- kick, a ban, a prune, deleting the server or the account) dissolves the
-- folders it leaves with fewer. Locked in one order, so two at once neither
-- deadlock nor count each other's server.
CREATE FUNCTION rail_folder_dissolve() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    PERFORM 1 FROM rail_folders f
        WHERE (f.user_id, f.id) IN (SELECT user_id, rail_folder_id FROM gone)
        ORDER BY f.user_id, f.id FOR UPDATE;
    IF FOUND THEN
        DELETE FROM rail_folders f
            WHERE (f.user_id, f.id) IN (SELECT user_id, rail_folder_id FROM gone)
              AND (SELECT count(*) FROM server_members m
                    WHERE m.user_id = f.user_id AND m.rail_folder_id = f.id) < 2;
    END IF;
    RETURN NULL;
END $$;
CREATE TRIGGER server_members_rail_folder_dissolve AFTER DELETE ON server_members
    REFERENCING OLD TABLE AS gone
    FOR EACH STATEMENT EXECUTE FUNCTION rail_folder_dissolve();
