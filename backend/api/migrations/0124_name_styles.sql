-- GEL-82: a role's second colour draws its names as a two-colour gradient,
-- and its icon is one standard emoji. A person picks a font and a colour for
-- their name. The API validates (`servers::validate`, `auth::validate`);
-- these checks only keep any other write path inside the same limits.

ALTER TABLE server_roles
    ADD COLUMN color2 TEXT,
    -- Canonical emoji (`messages::reactions::canonical`). The longest
    -- sequence of Unicode 18 has 35 bytes.
    ADD COLUMN icon   TEXT;

ALTER TABLE server_roles
    ADD CONSTRAINT server_roles_color2_check CHECK (
        color2 IS NULL
        OR (color2 IN (
                'amber', 'blue', 'green', 'pink', 'violet', 'coral',
                'red', 'yellow', 'lime', 'teal', 'indigo', 'fuchsia'
            )
            AND color2 <> color
            AND color <> 'none')
    ),
    ADD CONSTRAINT server_roles_icon_length CHECK (octet_length(icon) BETWEEN 1 AND 64);

ALTER TABLE users
    ADD COLUMN name_font  TEXT,
    ADD COLUMN name_color TEXT;

ALTER TABLE users
    ADD CONSTRAINT users_name_font_known CHECK (name_font IN ('italic', 'bold', 'light')),
    ADD CONSTRAINT users_name_color_known CHECK (name_color IN (
        'amber', 'blue', 'green', 'pink', 'violet', 'coral',
        'red', 'yellow', 'lime', 'teal', 'indigo', 'fuchsia'
    ));
