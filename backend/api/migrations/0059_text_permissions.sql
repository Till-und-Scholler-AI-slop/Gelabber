-- GEL-329: three text flags. add_reactions (2048) splits reacting from
-- send_messages, embed_links (4096) gates link previews of a member's
-- messages, read_history (8192) the messages from before one joined. Every
-- role keeps what it could do: reacting and previews went with
-- send_messages, the history with membership itself, so the base role
-- "Alle Mitglieder" reads it always.
UPDATE servers
   SET member_permissions = member_permissions | 8192
       | CASE WHEN member_permissions & 4 <> 0 THEN 2048 | 4096 ELSE 0 END;
UPDATE server_roles
   SET permissions = permissions | 2048 | 4096 | 8192
 WHERE permissions & 4 <> 0;
ALTER TABLE servers ALTER COLUMN member_permissions SET DEFAULT 15420;
