-- GEL-130: a server has a banner and a description of its own, whether or not
-- it is in the directory.
--
-- The banner is an uploaded image, `/api/server-banners/{server}/{file}`,
-- never a link. Same shape as `icon_url` (0028) and `servers::image`.
ALTER TABLE servers
    ADD COLUMN banner_url  TEXT,
    ADD COLUMN description TEXT NOT NULL DEFAULT '',
    ADD CONSTRAINT servers_banner_url_uploaded
        CHECK (banner_url ~ '^/api/server-banners/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$'),
    ADD CONSTRAINT servers_description_length CHECK (char_length(description) <= 300);

-- The directory shows the server's description from now on, so there is one.
UPDATE servers s SET description = l.description
FROM server_listings l
WHERE l.server_id = s.id AND l.description <> '';

-- Takes `server_listings_listed_has_description` with it. That a listed
-- server has a description now spans two tables: `directory::settings::save`
-- and `servers::update_server` keep it, both under the server's row lock.
ALTER TABLE server_listings DROP COLUMN description;
