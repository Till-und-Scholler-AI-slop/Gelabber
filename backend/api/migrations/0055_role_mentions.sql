-- GEL-107: a message can mention a role (`<@&role-id>`). Anyone may mention
-- a mentionable role ("Jeder darf diese Rolle erwähnen"), others only who
-- holds mention_everyone. The holders who see the channel join
-- messages.mentions; mention_roles keeps the roles mentioned with effect,
-- in text order, for clients to draw them.
ALTER TABLE server_roles ADD COLUMN mentionable BOOLEAN NOT NULL DEFAULT false;
ALTER TABLE messages ADD COLUMN mention_roles UUID[] NOT NULL DEFAULT '{}';
