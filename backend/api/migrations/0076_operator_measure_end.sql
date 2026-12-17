-- GEL-176: an operator's block, delisting or disabling keeps its reason and
-- may end on its own. `*_until` is when the expiry worker
-- (`operator::measure::sweep`) lifts the measure; NULL: no end date. The
-- delisting's reason was only in the audit trail until now, so delistings
-- from before have none.

-- Enable and unblock always cleared the reason, but a lift by hand in SQL
-- may not have; the checks below need it gone.
UPDATE users SET disabled_reason = NULL WHERE disabled_at IS NULL AND disabled_reason IS NOT NULL;
UPDATE servers SET blocked_reason = NULL WHERE blocked_at IS NULL AND blocked_reason IS NOT NULL;

ALTER TABLE servers
    ADD COLUMN blocked_until   TIMESTAMPTZ,
    ADD COLUMN delisted_reason TEXT CHECK (char_length(delisted_reason) <= 500),
    ADD COLUMN delisted_until  TIMESTAMPTZ,
    ADD CONSTRAINT servers_block_parts CHECK (
        blocked_at IS NOT NULL OR (blocked_reason IS NULL AND blocked_until IS NULL)),
    ADD CONSTRAINT servers_delisting_parts CHECK (
        delisted_at IS NOT NULL OR (delisted_reason IS NULL AND delisted_until IS NULL));

ALTER TABLE users
    ADD COLUMN disabled_until TIMESTAMPTZ,
    ADD CONSTRAINT users_disabling_parts CHECK (
        disabled_at IS NOT NULL OR (disabled_reason IS NULL AND disabled_until IS NULL));

CREATE INDEX servers_blocked_until ON servers (blocked_until) WHERE blocked_until IS NOT NULL;
CREATE INDEX servers_delisted_until ON servers (delisted_until) WHERE delisted_until IS NOT NULL;
CREATE INDEX users_disabled_until ON users (disabled_until) WHERE disabled_until IS NOT NULL;
