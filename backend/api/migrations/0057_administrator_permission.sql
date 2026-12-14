-- GEL-319: the administrator flag (512). A member whose custom roles hold it
-- holds every flag and sees every channel, limited ones included, like the
-- owner. Only the owner switches it on a role (`servers/roles.rs`); the base
-- role "Alle Mitglieder" never holds it, or every member would be one.
ALTER TABLE servers
    ADD CONSTRAINT servers_member_permissions_not_administrator
    CHECK (member_permissions & 512 = 0);

-- A member's flags, as `Membership::permissions` computes them for a member
-- who is not the owner: -1 (every flag, present and future) with
-- administrator.
CREATE OR REPLACE FUNCTION server_member_bits(p_server UUID, p_user UUID) RETURNS INTEGER
LANGUAGE sql STABLE AS $$
  SELECT CASE WHEN held.bits & 512 <> 0 THEN -1 ELSE held.bits END
  FROM (SELECT s.member_permissions | COALESCE(
          (SELECT bit_or(r.permissions) FROM server_member_roles mr
             JOIN server_roles r ON r.id = mr.role_id
            WHERE mr.server_id = p_server AND mr.user_id = p_user), 0) AS bits
        FROM servers s WHERE s.id = p_server) held
$$;

-- Whether p_user may see p_channel, given they are a member of its server:
-- the owner and administrators see every channel. DMs (no server) are left
-- to channel_members. `Membership::sees` is the same rule.
CREATE OR REPLACE FUNCTION channel_visible_to(p_channel UUID, p_user UUID) RETURNS BOOLEAN
LANGUAGE sql STABLE AS $$
  SELECT c.server_id IS NULL OR NOT c.limited OR s.owner_id = p_user
      OR EXISTS (SELECT 1 FROM channel_roles cr
                   JOIN server_member_roles mr
                     ON mr.role_id = cr.role_id AND mr.server_id = cr.server_id
                    AND mr.user_id = p_user
                  WHERE cr.channel_id = c.id)
      OR EXISTS (SELECT 1 FROM server_member_roles mr
                   JOIN server_roles r ON r.id = mr.role_id
                  WHERE mr.server_id = c.server_id AND mr.user_id = p_user
                    AND r.permissions & 512 <> 0)
  FROM channels c LEFT JOIN servers s ON s.id = c.server_id
  WHERE c.id = p_channel
$$;
