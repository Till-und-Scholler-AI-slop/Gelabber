-- GEL-228: a reply mentions the original's author unless the replier
-- switched that off. The author is stored among `mentions` like a named
-- user, so counting, highlighting and pushes need nothing new; this flag
-- only lets an edit, which resolves the mentions from the text again, keep
-- that mention.

ALTER TABLE messages ADD COLUMN reply_mention BOOLEAN NOT NULL DEFAULT false;
