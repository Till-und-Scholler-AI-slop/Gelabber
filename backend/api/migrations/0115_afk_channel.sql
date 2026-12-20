-- GEL-198: the voice channel a server moves idle members to, and after how
-- long without input or speech. NULL: nobody is moved. The API checks that
-- it is a voice channel of the same server.
ALTER TABLE servers
    ADD COLUMN afk_channel_id UUID REFERENCES channels (id) ON DELETE SET NULL,
    ADD COLUMN afk_timeout_s  INTEGER NOT NULL DEFAULT 900
        CHECK (afk_timeout_s IN (300, 900, 1800, 3600));
CREATE INDEX servers_afk_channel_idx ON servers (afk_channel_id)
    WHERE afk_channel_id IS NOT NULL;

-- As in 0061, and nobody speaks in the AFK channel, its server's owner
-- included. `Membership::talks_in` is the same rule.
CREATE OR REPLACE FUNCTION channel_talks_to(p_channel UUID, p_user UUID) RETURNS BOOLEAN
LANGUAGE sql STABLE AS $$
  SELECT s.afk_channel_id IS DISTINCT FROM c.id AND (
         c.server_id IS NULL OR NOT c.send_limited OR s.owner_id = p_user
      OR EXISTS (SELECT 1 FROM channel_send_roles cr
                   JOIN server_member_roles mr
                     ON mr.role_id = cr.role_id AND mr.server_id = cr.server_id
                    AND mr.user_id = p_user
                  WHERE cr.channel_id = c.id)
      OR EXISTS (SELECT 1 FROM server_member_roles mr
                   JOIN server_roles r ON r.id = mr.role_id
                  WHERE mr.server_id = c.server_id AND mr.user_id = p_user
                    AND r.permissions & 512 <> 0))
  FROM channels c LEFT JOIN servers s ON s.id = c.server_id
  WHERE c.id = p_channel
$$;
