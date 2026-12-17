-- GEL-217: the people a message has mentioned before its latest edit. An
-- edit announces a mention only to someone not on it and not mentioned
-- right before the edit, so removing and adding a mention again does not
-- notify twice. A message never edited keeps it empty: its mentions are
-- in `mentions` and `hidden_mentions`.

ALTER TABLE messages ADD COLUMN announced_mentions UUID[] NOT NULL DEFAULT '{}';
