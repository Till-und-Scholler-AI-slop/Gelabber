-- GEL-91: the name a member chose for themselves in one server. Inside the
-- server it replaces their account name; NULL: the account name. It goes
-- with the membership row, so leaving, a kick or a ban deletes it and a
-- rejoin starts without one. The rules are the account name's
-- (`servers::validate::nickname`).
ALTER TABLE server_members
    ADD COLUMN nickname TEXT,
    ADD CONSTRAINT server_members_nickname_length
        CHECK (nickname IS NULL OR char_length(nickname) BETWEEN 1 AND 64);
