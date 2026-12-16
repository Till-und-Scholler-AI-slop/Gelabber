-- GEL-113: a moderator's timeout. Until `until` the member does not act with
-- send_messages, send_files, join_voice, go_live, add_reactions, speak and
-- camera (mask 51260, `Permissions::TIMEOUT`) in the server; the flags their
-- roles grant stay as they are. A table apart from the membership, like
-- `server_bans`, so leaving and rejoining does not end a timeout. A row whose
-- `until` has passed means nothing: every read compares it with now(), so no
-- sweep is needed. Lifting deletes the row; handing the server over deletes
-- the new owner's, since the owner holds every flag.
CREATE TABLE server_timeouts (
    server_id UUID        NOT NULL REFERENCES servers (id) ON DELETE CASCADE,
    user_id   UUID        NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    until     TIMESTAMPTZ NOT NULL,
    PRIMARY KEY (server_id, user_id)
);

-- The account purge deletes by user.
CREATE INDEX server_timeouts_user ON server_timeouts (user_id);

-- A member's flags, as `Membership::can` decides them for a member who is not
-- the owner: -1 (every flag, present and future) with administrator, then
-- without the timeout mask while a timeout runs.
CREATE OR REPLACE FUNCTION server_member_bits(p_server UUID, p_user UUID) RETURNS INTEGER
LANGUAGE sql STABLE AS $$
  SELECT CASE WHEN held.bits & 512 <> 0 THEN -1 ELSE held.bits END
       & CASE WHEN EXISTS (SELECT 1 FROM server_timeouts t
                            WHERE t.server_id = p_server AND t.user_id = p_user
                              AND t.until > now())
              THEN ~51260 ELSE -1 END
  FROM (SELECT s.member_permissions | COALESCE(
          (SELECT bit_or(r.permissions) FROM server_member_roles mr
             JOIN server_roles r ON r.id = mr.role_id
            WHERE mr.server_id = p_server AND mr.user_id = p_user), 0) AS bits
        FROM servers s WHERE s.id = p_server) held
$$;
