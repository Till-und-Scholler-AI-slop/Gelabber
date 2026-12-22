-- GEL-174: the order managers gave a server's channels and categories, the
-- same for every member. A channel's place counts among all of its server's
-- channels, not within its category. Conversations have none and keep 0.
ALTER TABLE channels ADD COLUMN position INTEGER NOT NULL DEFAULT 0;
ALTER TABLE categories ADD COLUMN position INTEGER NOT NULL DEFAULT 0;

-- Until now both were listed by when they were created.
UPDATE channels c SET position = o.position
    FROM (SELECT id, row_number() OVER (PARTITION BY server_id ORDER BY created_at, id) - 1
                     AS position
            FROM channels WHERE server_id IS NOT NULL) o
    WHERE c.id = o.id AND o.position > 0;
UPDATE categories c SET position = o.position
    FROM (SELECT id, row_number() OVER (PARTITION BY server_id ORDER BY created_at, id) - 1
                     AS position
            FROM categories) o
    WHERE c.id = o.id AND o.position > 0;
