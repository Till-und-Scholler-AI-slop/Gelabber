-- GEL-103: view_channels (131072). Without it a member sees no channel and
-- no category at all; with it each channel's own list applies as before.
-- The owner and administrators always see every channel. Every base role
-- and every custom role gets it, so nobody loses sight of anything, and
-- switching it off on "Alle Mitglieder" later hides the channels exactly
-- from members without a role that holds it. New roles still start empty.
UPDATE servers SET member_permissions = member_permissions | 131072;
UPDATE server_roles SET permissions = permissions | 131072;
ALTER TABLE servers ALTER COLUMN member_permissions SET DEFAULT 261180;

-- Whether p_user may see p_channel, given they are a member of its server:
-- the owner and administrators see every channel. Everybody else needs
-- view_channels from the base role or one of their roles, and then sees an
-- unlimited channel, one limited to a role they hold or one opened to them
-- alone. DMs (no server) are left to channel_members. `Membership::sees` is
-- the same rule; keep the two identical. The base role's flag is read
-- first, so the usual open channel costs no role lookup.
CREATE OR REPLACE FUNCTION channel_visible_to(p_channel UUID, p_user UUID) RETURNS BOOLEAN
LANGUAGE sql STABLE AS $$
  SELECT c.server_id IS NULL OR s.owner_id = p_user
      OR ((s.member_permissions & 131072 <> 0
           OR EXISTS (SELECT 1 FROM server_member_roles mr
                        JOIN server_roles r ON r.id = mr.role_id
                       WHERE mr.server_id = c.server_id AND mr.user_id = p_user
                         AND r.permissions & 131072 <> 0))
          AND (NOT c.limited
               OR EXISTS (SELECT 1 FROM channel_roles cr
                            JOIN server_member_roles mr
                              ON mr.role_id = cr.role_id AND mr.server_id = cr.server_id
                             AND mr.user_id = p_user
                           WHERE cr.channel_id = c.id)
               OR EXISTS (SELECT 1 FROM channel_access_members am
                           WHERE am.channel_id = c.id AND am.user_id = p_user)))
      OR EXISTS (SELECT 1 FROM server_member_roles mr
                   JOIN server_roles r ON r.id = mr.role_id
                  WHERE mr.server_id = c.server_id AND mr.user_id = p_user
                    AND r.permissions & 512 <> 0)
  FROM channels c LEFT JOIN servers s ON s.id = c.server_id
  WHERE c.id = p_channel
$$;
