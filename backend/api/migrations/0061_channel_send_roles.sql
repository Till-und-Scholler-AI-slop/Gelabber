-- GEL-92: who writes in a text channel and who speaks in a voice channel.
-- A send-limited channel takes messages (text) or the microphone (voice)
-- only from the owner, administrators and holders of one of its roles; the
-- server-wide send_messages and speak still apply on top. It stays limited
-- when its last role is deleted (then only the owner and administrators),
-- as `limited` does.
ALTER TABLE channels ADD COLUMN send_limited BOOLEAN NOT NULL DEFAULT false;

CREATE TABLE channel_send_roles (
    server_id  UUID NOT NULL,
    channel_id UUID NOT NULL,
    role_id    UUID NOT NULL,
    PRIMARY KEY (channel_id, role_id),
    FOREIGN KEY (channel_id, server_id) REFERENCES channels (id, server_id) ON DELETE CASCADE,
    FOREIGN KEY (role_id, server_id) REFERENCES server_roles (id, server_id) ON DELETE CASCADE
);
CREATE INDEX channel_send_roles_role_idx ON channel_send_roles (role_id);

-- Whether p_user writes in (text) or speaks in (voice) p_channel by the
-- channel's rule, given they are a member of its server; the flags are
-- checked apart. DMs (no server) always. `Membership::talks_in` is the same
-- rule, as `channel_visible_to` is `Membership::sees`.
CREATE FUNCTION channel_talks_to(p_channel UUID, p_user UUID) RETURNS BOOLEAN
LANGUAGE sql STABLE AS $$
  SELECT c.server_id IS NULL OR NOT c.send_limited OR s.owner_id = p_user
      OR EXISTS (SELECT 1 FROM channel_send_roles cr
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
