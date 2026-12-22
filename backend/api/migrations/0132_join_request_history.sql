-- GEL-146: who decided which join request, and which requests the people who
-- answer them were told about.

-- Accepted and declined requests of the last 30 days
-- (`directory::requests::HISTORY_DAYS`; the worker there deletes older
-- ones). A table of its own: a row of `server_join_requests` that is not
-- pending is a cooldown and keeps its person from asking again. The text of
-- the request is not kept, and a withdrawn request leaves nothing.
CREATE TABLE server_join_decisions (
    id         BIGINT      GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    server_id  UUID        NOT NULL REFERENCES servers (id) ON DELETE CASCADE,
    user_id    UUID        NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    decision   TEXT        NOT NULL CHECK (decision IN ('accepted', 'declined')),
    -- NULL once that account was deleted.
    decided_by UUID        REFERENCES users (id) ON DELETE SET NULL,
    decided_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX server_join_decisions_server_idx ON server_join_decisions (server_id, id DESC);
CREATE INDEX server_join_decisions_user_idx ON server_join_decisions (user_id);
CREATE INDEX server_join_decisions_decided_idx ON server_join_decisions (decided_at);

-- The declined requests that are still there; accepted ones were deleted.
INSERT INTO server_join_decisions (server_id, user_id, decision, decided_by, decided_at)
SELECT server_id, user_id, 'declined', decided_by, decided_at
FROM server_join_requests
WHERE status = 'declined' AND decided_at > now() - interval '30 days'
ORDER BY decided_at, user_id;

-- Whether a notice named or counted the request. The ones from before are
-- not news.
ALTER TABLE server_join_requests ADD COLUMN announced BOOLEAN NOT NULL DEFAULT true;
ALTER TABLE server_join_requests ALTER COLUMN announced SET DEFAULT false;

CREATE INDEX server_join_requests_unannounced_idx
    ON server_join_requests (server_id) WHERE status = 'pending' AND NOT announced;

-- When a server's last notice of new requests went out.
CREATE TABLE server_join_notices (
    server_id UUID        PRIMARY KEY REFERENCES servers (id) ON DELETE CASCADE,
    sent_at   TIMESTAMPTZ NOT NULL
);

-- The servers where p_requester waits for an answer that p_viewer may give:
-- the owner and whoever holds `moderate_members` (256), not in a blocked
-- server.
CREATE FUNCTION join_requests_answered_by(p_requester UUID, p_viewer UUID) RETURNS SETOF UUID
LANGUAGE sql STABLE AS $$
  SELECT r.server_id
  FROM server_join_requests r
  JOIN servers s ON s.id = r.server_id AND s.blocked_at IS NULL
  JOIN server_members m ON m.server_id = r.server_id AND m.user_id = p_viewer
  WHERE r.user_id = p_requester AND r.status = 'pending'
    AND (s.owner_id = p_viewer OR server_member_bits(r.server_id, p_viewer) & 256 <> 0)
$$;
