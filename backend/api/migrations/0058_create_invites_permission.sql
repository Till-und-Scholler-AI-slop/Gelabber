-- GEL-327: creating invite links is a flag (1024). Every server's base role
-- "Alle Mitglieder" gets it, as do new servers, so nothing changes until an
-- owner switches it off. Links already made keep working without it.
UPDATE servers SET member_permissions = member_permissions | 1024;
ALTER TABLE servers ALTER COLUMN member_permissions SET DEFAULT 1084;
