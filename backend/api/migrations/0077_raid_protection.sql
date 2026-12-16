-- GEL-157: raid protection.
--
-- A waiting period: a new member does not act with the timeout mask 51260
-- (`Permissions::TIMEOUT`: writing, files, reactions and voice) until
-- `wait_minutes` after joining and, with `min_account_age_days`, until their
-- account is that old, whichever ends later. The owner and members holding
-- a custom role do not wait. NULL switches a setting off.
--
-- A pause of joins: while it is active, nobody joins by invite, by the
-- directory or by a request to join. `joins_paused_until` NULL with
-- `joins_paused_at` set pauses until a moderator resumes; `dms_paused` also
-- keeps people who share only paused servers from starting a DM. Resuming
-- sets all three back to NULL, NULL, false.
--
-- Neither needs a sweep: every read compares with now().
ALTER TABLE server_safety
    ADD COLUMN wait_minutes INTEGER NULL CHECK (wait_minutes IN (5, 10, 60, 1440)),
    ADD COLUMN min_account_age_days INTEGER NULL CHECK (min_account_age_days IN (1, 7)),
    ADD COLUMN joins_paused_at TIMESTAMPTZ NULL,
    ADD COLUMN joins_paused_until TIMESTAMPTZ NULL,
    ADD COLUMN dms_paused BOOLEAN NOT NULL DEFAULT false;

-- The pauses active now, one row per server: the only place that decides
-- whether a pause is active.
CREATE VIEW server_joins_pauses AS
  SELECT server_id, joins_paused_until AS until, dms_paused AS dms
    FROM server_safety
   WHERE joins_paused_at IS NOT NULL
     AND (joins_paused_until IS NULL OR joins_paused_until > now());

-- When the member's waiting period ends, while it runs; NULL when they do
-- not wait. The only place that decides it: `Membership::waiting_until`
-- reads it, `server_member_bits` strips the mask by it.
CREATE FUNCTION server_member_waiting_until(p_server UUID, p_user UUID) RETURNS TIMESTAMPTZ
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
       AND NOT EXISTS (SELECT 1 FROM server_member_roles mr
                        WHERE mr.server_id = p_server AND mr.user_id = p_user)
  ) w
  WHERE w.until > now()
$$;

-- A member's flags, as `Membership::can` decides them for a member who is not
-- the owner: -1 (every flag, present and future) with administrator, then
-- without the timeout mask while a timeout or a waiting period runs.
CREATE OR REPLACE FUNCTION server_member_bits(p_server UUID, p_user UUID) RETURNS INTEGER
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
