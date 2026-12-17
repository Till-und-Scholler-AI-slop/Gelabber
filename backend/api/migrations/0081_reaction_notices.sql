-- GEL-231: whether an author hears of reactions to their own messages.
-- 'dms' (the default) only in direct messages, 'all' in server channels
-- too, 'off' never. Read by `notifications::privacy` and the notice in
-- `messages::reactions`.
ALTER TABLE users ADD COLUMN reaction_notices TEXT NOT NULL DEFAULT 'dms'
    CHECK (reaction_notices IN ('off', 'dms', 'all'));
