-- GEL-138: a server writes a line into a text channel of its choice when
-- someone joins (`servers::joins`). NULL: it writes none, as every server
-- there is until someone switches it on. The API checks that it is a text
-- channel of the same server.
ALTER TABLE servers
    ADD COLUMN system_channel_id UUID REFERENCES channels (id) ON DELETE SET NULL;
CREATE INDEX servers_system_channel_idx ON servers (system_channel_id)
    WHERE system_channel_id IS NOT NULL;

-- NOT VALID as in 0120: the dropped constraint held a narrower rule for every
-- row there is.
ALTER TABLE messages DROP CONSTRAINT messages_system_kind;
ALTER TABLE messages ADD CONSTRAINT messages_system_kind CHECK (
    system IS NULL
    OR system->>'kind' IN
        ('poll_ended', 'group_renamed', 'group_added', 'group_left', 'member_joined')
) NOT VALID;
