-- GEL-320: who may send the account message requests and friend requests.
--
-- `message_requests` off: members of a shared server can no longer start a
-- message request with the account; friends still open a DM, and DMs and
-- requests that exist stay. `friend_requests_from` is who may send a
-- friend request, from open to closed (`privacy::FriendRequestsFrom`). The
-- defaults are the rules from before, so no account changes.
ALTER TABLE users
    ADD COLUMN message_requests BOOLEAN NOT NULL DEFAULT true,
    ADD COLUMN friend_requests_from TEXT NOT NULL DEFAULT 'everyone'
        CHECK (friend_requests_from IN ('everyone', 'servers', 'code', 'none'));
