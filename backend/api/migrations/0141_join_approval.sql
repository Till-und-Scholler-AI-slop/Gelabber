-- GEL-153: a server may ask for approval of everyone who joins, with or
-- without the directory. Off for every server there is, also for one listed
-- "by request": that mode is about the directory alone.
ALTER TABLE servers ADD COLUMN join_approval BOOLEAN NOT NULL DEFAULT false;

-- The invite link a request came through; NULL from the directory. No foreign
-- key: the request outlives the link. The inviter goes with their account.
ALTER TABLE server_join_requests
    ADD COLUMN invite_code TEXT,
    ADD COLUMN invited_by  UUID REFERENCES users (id) ON DELETE SET NULL,
    ADD CONSTRAINT server_join_requests_invited_check
        CHECK (invited_by IS NULL OR invite_code IS NOT NULL);

-- Keeps the SET NULL on account deletion from scanning every request.
CREATE INDEX server_join_requests_invited_by_idx ON server_join_requests (invited_by)
    WHERE invited_by IS NOT NULL;
