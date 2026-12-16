-- GEL-118: why a member was banned, as the moderator typed it (trimmed, at
-- most 500 characters, `audit::reason`). The ban list shows it, and so does
-- the invite page of the banned account. Bans from before have none.
ALTER TABLE server_bans ADD COLUMN reason TEXT CHECK (char_length(reason) <= 500);
