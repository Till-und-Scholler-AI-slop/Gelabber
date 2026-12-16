-- GEL-131: a report names a server, a message or an account
-- (operator::reports::Target). `target_id` has no foreign key: the report
-- outlives the message or account, and its snapshot keeps what the
-- reporter saw. `server_id` is set for server reports only, so deleting,
-- blocking or delisting a server acts on its server reports alone; a
-- message report keeps its server in the snapshot.
ALTER TABLE reports
    ADD COLUMN target_kind TEXT,
    ADD COLUMN target_id   UUID;
UPDATE reports SET target_kind = 'server', target_id = server_id;
ALTER TABLE reports
    ALTER COLUMN target_kind SET NOT NULL,
    ALTER COLUMN target_id   SET NOT NULL,
    ALTER COLUMN server_id   DROP NOT NULL,
    ADD CHECK (target_kind IN ('server', 'message', 'account')),
    ADD CHECK ((target_kind = 'server') = (server_id IS NOT NULL)),
    ADD CHECK (server_id IS NULL OR server_id = target_id),
    ADD CHECK (target_kind = 'server' OR snapshot IS NOT NULL);

-- One open report per person and target; a repeat returns the open one.
DROP INDEX reports_one_open_per_reporter;
CREATE UNIQUE INDEX reports_one_open_per_reporter
    ON reports (target_kind, target_id, reporter_id) WHERE status = 'open';
