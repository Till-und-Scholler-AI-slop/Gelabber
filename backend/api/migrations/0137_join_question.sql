-- GEL-150: what a server asks the people who want to join it, and whether
-- they have to answer. On the server, not on its listing: requests are to
-- work without the directory, too (GEL-153). NULL is no question.
ALTER TABLE servers
    ADD COLUMN join_request_prompt TEXT
        CHECK (char_length(join_request_prompt) BETWEEN 1 AND 200),
    ADD COLUMN join_message_required BOOLEAN NOT NULL DEFAULT false;

-- A person reads their own requests, declined ones included.
DROP INDEX server_join_requests_user_idx;
CREATE INDEX server_join_requests_user_idx ON server_join_requests (user_id);
