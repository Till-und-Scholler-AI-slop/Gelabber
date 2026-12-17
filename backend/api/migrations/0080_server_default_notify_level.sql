-- GEL-203: the notification level of a member without a setting of their own
-- for the server, chosen by its owner. It replaces the rule that switched a
-- server with more than 50 members to "mentions" for push: those servers
-- start at "mentions", so nothing gets louder with the update.

ALTER TABLE servers
    ADD COLUMN default_notify_level TEXT NOT NULL DEFAULT 'all'
        CHECK (default_notify_level IN ('all', 'mentions'));

UPDATE servers s SET default_notify_level = 'mentions'
WHERE (SELECT count(*) FROM server_members m WHERE m.server_id = s.id) > 50;
