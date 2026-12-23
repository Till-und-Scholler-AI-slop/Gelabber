-- GEL-232: the accent colour a server suggests, shown in place of the accent of
-- each member's own theme while they are in the server. NULL without one.
-- Members switch it off for themselves in their theme document
-- (`account_themes`, `useServerAccents`).
ALTER TABLE servers
    ADD COLUMN accent TEXT
        CONSTRAINT servers_accent_check
        CHECK (accent ~ '^#[0-9a-f]{6}$');
