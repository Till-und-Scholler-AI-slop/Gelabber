-- GEL-95: a category carries the two role lists of a channel, who sees it
-- (`limited`, `category_roles`) and who writes or speaks
-- (`send_limited`, `category_send_roles`). New channels in it start with
-- them; channels already in it keep their own until someone applies the
-- category's lists to them. A limited list whose last role is deleted stays
-- limited, as on a channel. Deleting a category drops only its own rows.
ALTER TABLE categories ADD COLUMN limited BOOLEAN NOT NULL DEFAULT false;
ALTER TABLE categories ADD COLUMN send_limited BOOLEAN NOT NULL DEFAULT false;
ALTER TABLE categories ADD CONSTRAINT categories_id_server_key UNIQUE (id, server_id);

CREATE TABLE category_roles (
    server_id   UUID NOT NULL,
    category_id UUID NOT NULL,
    role_id     UUID NOT NULL,
    PRIMARY KEY (category_id, role_id),
    FOREIGN KEY (category_id, server_id) REFERENCES categories (id, server_id) ON DELETE CASCADE,
    FOREIGN KEY (role_id, server_id) REFERENCES server_roles (id, server_id) ON DELETE CASCADE
);
CREATE INDEX category_roles_role_idx ON category_roles (role_id);

CREATE TABLE category_send_roles (
    server_id   UUID NOT NULL,
    category_id UUID NOT NULL,
    role_id     UUID NOT NULL,
    PRIMARY KEY (category_id, role_id),
    FOREIGN KEY (category_id, server_id) REFERENCES categories (id, server_id) ON DELETE CASCADE,
    FOREIGN KEY (role_id, server_id) REFERENCES server_roles (id, server_id) ON DELETE CASCADE
);
CREATE INDEX category_send_roles_role_idx ON category_send_roles (role_id);
