-- GEL-235: Live notices on or off apart from the message level, and push
-- per device.
--
-- `live` on a server's setting is the member's own choice for Lives there;
-- NULL leaves it to the account's `live_notices` and the level, as before.
-- A channel has none, as it has no `voice` (0044).
ALTER TABLE notification_settings
    ADD COLUMN live BOOLEAN,
    ADD CONSTRAINT notification_settings_live_check CHECK (live IS NULL OR scope_kind = 'server');

ALTER TABLE users
    ADD COLUMN live_notices BOOLEAN NOT NULL DEFAULT true;

-- A device turns its push off, or takes only some kinds (`push::Kind`).
ALTER TABLE push_subscriptions
    ADD COLUMN enabled BOOLEAN NOT NULL DEFAULT true,
    ADD COLUMN kinds TEXT[] NOT NULL DEFAULT '{server,dm,request,voice}'
        CHECK (kinds <@ '{server,dm,request,voice}'::text[]);
