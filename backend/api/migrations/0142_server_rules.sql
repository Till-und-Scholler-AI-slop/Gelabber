-- GEL-160: the rules of a server, which its members may have to accept.
--
-- `rules_text` is in message formatting (`servers::rules`), NULL without
-- rules. While `rules_required` holds, a member who has not accepted
-- `rules_version` does not act with the timeout mask 51260
-- (`Permissions::TIMEOUT`). Only "Ask everyone again" raises the version; a
-- new text does not.
ALTER TABLE servers
    ADD COLUMN rules_text TEXT
        CONSTRAINT servers_rules_text_check
        CHECK (char_length(rules_text) BETWEEN 1 AND 4000),
    ADD COLUMN rules_required BOOLEAN NOT NULL DEFAULT false,
    ADD COLUMN rules_version INTEGER NOT NULL DEFAULT 0,
    ADD CONSTRAINT servers_rules_required_check
        CHECK (rules_text IS NOT NULL OR NOT rules_required);

-- The version that counts as accepted: NULL for who joined while accepting
-- was required and has not. `rules_accepted_at` is set only by accepting,
-- not for who joined before it was required.
--
-- The default is the version every server starts with, so neither the
-- members of today nor one that an API of the previous release still adds
-- during the update is locked out once their server requires its rules.
-- `servers::joins::insert_member` always sets the column.
ALTER TABLE server_members
    ADD COLUMN rules_accepted_version INTEGER DEFAULT 0,
    ADD COLUMN rules_accepted_at TIMESTAMPTZ;

-- Whether the member still has to accept the server's rules. Never the
-- owner. The only place that decides it: `Membership::needs_rules` reads it,
-- `server_member_bits` strips the mask by it.
CREATE FUNCTION server_member_needs_rules(p_server UUID, p_user UUID) RETURNS BOOLEAN
LANGUAGE sql STABLE AS $$
  SELECT EXISTS (
    SELECT 1 FROM servers s
      JOIN server_members m ON m.server_id = s.id AND m.user_id = p_user
     WHERE s.id = p_server AND s.rules_required AND s.owner_id <> p_user
       AND m.rules_accepted_version IS DISTINCT FROM s.rules_version)
$$;

-- `server_member_bits` as 0077 left it. It says what the member does in a
-- call that already runs, which rules to accept do not cut
-- (`Membership::in_call`).
CREATE FUNCTION server_member_call_bits(p_server UUID, p_user UUID) RETURNS INTEGER
LANGUAGE sql STABLE AS $$
  SELECT CASE WHEN held.bits & 512 <> 0 THEN -1 ELSE held.bits END
       & CASE WHEN EXISTS (SELECT 1 FROM server_timeouts t
                            WHERE t.server_id = p_server AND t.user_id = p_user
                              AND t.until > now())
                OR server_member_waiting_until(p_server, p_user) IS NOT NULL
              THEN ~51260 ELSE -1 END
  FROM (SELECT s.member_permissions | COALESCE(
          (SELECT bit_or(r.permissions) FROM server_member_roles mr
             JOIN server_roles r ON r.id = mr.role_id
            WHERE mr.server_id = p_server AND mr.user_id = p_user), 0) AS bits
        FROM servers s WHERE s.id = p_server) held
$$;

-- A member's flags, as `Membership::can` decides them for a member who is not
-- the owner: those of a running call, without the timeout mask while they
-- have rules to accept.
CREATE OR REPLACE FUNCTION server_member_bits(p_server UUID, p_user UUID) RETURNS INTEGER
LANGUAGE sql STABLE AS $$
  SELECT server_member_call_bits(p_server, p_user)
       & CASE WHEN server_member_needs_rules(p_server, p_user) THEN ~51260 ELSE -1 END
$$;
