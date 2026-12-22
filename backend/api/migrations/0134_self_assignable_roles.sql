-- GEL-163: roles that members pick for themselves.
--
-- Only a role without any flag can be one, so nobody gives themselves a
-- permission. `description` says what the role is for where members choose.
ALTER TABLE server_roles
    ADD COLUMN self_assignable BOOLEAN NOT NULL DEFAULT false,
    ADD COLUMN description     TEXT,
    ADD CONSTRAINT server_roles_self_assignable_check
        CHECK (NOT self_assignable OR permissions = 0),
    ADD CONSTRAINT server_roles_description_length
        CHECK (char_length(description) BETWEEN 1 AND 100);

-- Whether the step after joining that offers these roles is still to come
-- for the member. Set at the join (`servers::joins::insert_member`), so
-- nobody who was a member before sees it.
ALTER TABLE server_members
    ADD COLUMN role_choice BOOLEAN NOT NULL DEFAULT false;

-- The position of the member's highest role, NULL without one. The only
-- place that decides it: rank, waiting period, pruning and who inherits a
-- server read it. A role members pick for themselves does not count, or
-- anyone could lift themselves above a moderator.
CREATE FUNCTION server_member_top_position(p_server UUID, p_user UUID) RETURNS INTEGER
LANGUAGE sql STABLE AS $$
  SELECT min(r.position) FROM server_member_roles mr
    JOIN server_roles r ON r.id = mr.role_id
   WHERE mr.server_id = p_server AND mr.user_id = p_user
     AND NOT r.self_assignable
$$;

-- As in 0077, but a role the member picked does not end the waiting period.
CREATE OR REPLACE FUNCTION server_member_waiting_until(p_server UUID, p_user UUID) RETURNS TIMESTAMPTZ
LANGUAGE sql STABLE AS $$
  SELECT w.until FROM (
    SELECT GREATEST(m.joined_at + make_interval(mins => sf.wait_minutes),
                    u.created_at + make_interval(days => sf.min_account_age_days)) AS until
      FROM server_members m
      JOIN servers s ON s.id = m.server_id
      JOIN users u ON u.id = m.user_id
      JOIN server_safety sf ON sf.server_id = m.server_id
     WHERE m.server_id = p_server AND m.user_id = p_user
       AND m.user_id <> s.owner_id
       AND server_member_top_position(p_server, p_user) IS NULL
  ) w
  WHERE w.until > now()
$$;
