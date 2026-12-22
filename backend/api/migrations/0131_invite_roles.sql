-- GEL-127: the custom roles an invite link gives to whoever joins through
-- it. Deleting a role takes it off every link; revoking a link drops its
-- rows. What a link really gives is decided at each join
-- (`servers::invite::give_roles`).
CREATE TABLE invite_roles (
    invite_code TEXT NOT NULL REFERENCES invites (code) ON DELETE CASCADE,
    role_id     UUID NOT NULL REFERENCES server_roles (id) ON DELETE CASCADE,
    PRIMARY KEY (invite_code, role_id)
);

CREATE INDEX invite_roles_role_id_idx ON invite_roles (role_id);
