-- GEL-311: group conversations among friends. A group is a channel of kind
-- 'group' outside any server, like a DM but without a pair key: its members
-- are its `channel_members` rows, and each member's `joined_at` (the last
-- time they were added) bounds what they read. `name` is the group's name,
-- '' while it has none.

ALTER TABLE channels DROP CONSTRAINT channels_kind_check;
ALTER TABLE channels ADD CONSTRAINT channels_kind_check
    CHECK (kind IN ('text', 'voice', 'dm', 'group'));

ALTER TABLE channels DROP CONSTRAINT channels_dm_shape;
ALTER TABLE channels ADD CONSTRAINT channels_dm_shape CHECK (
    (kind = 'dm'
        AND server_id IS NULL
        AND category_id IS NULL
        AND pair_key IS NOT NULL)
    OR (kind = 'group'
        AND server_id IS NULL
        AND category_id IS NULL
        AND pair_key IS NULL)
    OR (kind IN ('text', 'voice')
        AND server_id IS NOT NULL
        AND pair_key IS NULL)
);

-- The lines a group writes about itself (`messages::system`). NOT VALID: the
-- dropped constraint held a narrower rule for every row there is, so the
-- table need not be read again.
ALTER TABLE messages DROP CONSTRAINT messages_system_kind;
ALTER TABLE messages ADD CONSTRAINT messages_system_kind CHECK (
    system IS NULL
    OR system->>'kind' IN ('poll_ended', 'group_renamed', 'group_added', 'group_left')
) NOT VALID;

-- The `group` gateway frame goes out through the outbox, as `dm` does.
ALTER TABLE gateway_outbox DROP CONSTRAINT gateway_outbox_kind_check;
ALTER TABLE gateway_outbox ADD CONSTRAINT gateway_outbox_kind_check
    CHECK (kind IN ('c', 'e', 'd', 'dm', 'group'));

-- As in 0064, except that a channel outside a server is visible to its
-- members only, not to everyone: someone who left a group no longer sees
-- it, so their sockets lose its topic (`Gateway::reconcile_access`).
CREATE OR REPLACE FUNCTION channel_visible_to(p_channel UUID, p_user UUID) RETURNS BOOLEAN
LANGUAGE sql STABLE AS $$
  SELECT CASE WHEN c.server_id IS NULL
    THEN EXISTS (SELECT 1 FROM channel_members cm
                  WHERE cm.channel_id = c.id AND cm.user_id = p_user)
    ELSE s.owner_id = p_user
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
    END
  FROM channels c LEFT JOIN servers s ON s.id = c.server_id
  WHERE c.id = p_channel
$$;
