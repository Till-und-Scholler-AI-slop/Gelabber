-- GEL-323: twelve role colours, and 'none' for a role without one. 'none'
-- is a string, not NULL: a v0.18 desktop app reads `color` as a string and
-- drops a role whose colour is null.
ALTER TABLE server_roles
    DROP CONSTRAINT server_roles_color_check,
    ADD CONSTRAINT server_roles_color_check CHECK (color IN (
        'amber', 'blue', 'green', 'pink', 'violet', 'coral',
        'red', 'yellow', 'lime', 'teal', 'indigo', 'fuchsia', 'none'
    ));
