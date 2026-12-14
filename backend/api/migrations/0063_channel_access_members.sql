-- GEL-99: a limited channel can also be opened to single members, next to
-- its roles. Leaving, kick and ban drop the row with the membership, so a
-- rejoin does not bring the access back.
CREATE TABLE channel_access_members (
    server_id  UUID NOT NULL,
    channel_id UUID NOT NULL,
    user_id    UUID NOT NULL,
    PRIMARY KEY (channel_id, user_id),
    FOREIGN KEY (channel_id, server_id) REFERENCES channels (id, server_id) ON DELETE CASCADE,
    FOREIGN KEY (server_id, user_id) REFERENCES server_members (server_id, user_id) ON DELETE CASCADE
);
CREATE INDEX channel_access_members_member_idx ON channel_access_members (server_id, user_id);

-- Whether p_user may see p_channel, given they are a member of its server:
-- the owner and administrators see every channel, everybody else an
-- unlimited one, one limited to a role they hold or one opened to them
-- alone. DMs (no server) are left to channel_members. `Membership::sees` is
-- the same rule.
CREATE OR REPLACE FUNCTION channel_visible_to(p_channel UUID, p_user UUID) RETURNS BOOLEAN
LANGUAGE sql STABLE AS $$
  SELECT c.server_id IS NULL OR NOT c.limited OR s.owner_id = p_user
      OR EXISTS (SELECT 1 FROM channel_roles cr
                   JOIN server_member_roles mr
                     ON mr.role_id = cr.role_id AND mr.server_id = cr.server_id
                    AND mr.user_id = p_user
                  WHERE cr.channel_id = c.id)
      OR EXISTS (SELECT 1 FROM channel_access_members am
                  WHERE am.channel_id = c.id AND am.user_id = p_user)
      OR EXISTS (SELECT 1 FROM server_member_roles mr
                   JOIN server_roles r ON r.id = mr.role_id
                  WHERE mr.server_id = c.server_id AND mr.user_id = p_user
                    AND r.permissions & 512 <> 0)
  FROM channels c LEFT JOIN servers s ON s.id = c.server_id
  WHERE c.id = p_channel
$$;
