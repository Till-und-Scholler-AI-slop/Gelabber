-- GEL-171: a member's notification level and mute for a whole category.
-- They hold for its channels without a level of their own; a channel's
-- setting goes before its category's, and that before the server's.
--
-- NOT VALID: the dropped constraint held a narrower rule for every row there
-- is, so the table need not be read again.
ALTER TABLE notification_settings DROP CONSTRAINT notification_settings_scope_kind_check;
ALTER TABLE notification_settings ADD CONSTRAINT notification_settings_scope_kind_check
    CHECK (scope_kind IN ('server', 'category', 'channel')) NOT VALID;

-- As for a server or channel (0015): a deleted category takes its settings
-- with it.
CREATE FUNCTION notification_settings_forget_category() RETURNS trigger AS $$
BEGIN
    DELETE FROM notification_settings WHERE scope_kind = 'category' AND scope_id = OLD.id;
    RETURN OLD;
END $$ LANGUAGE plpgsql;
CREATE TRIGGER categories_forget_notification_settings
    AFTER DELETE ON categories FOR EACH ROW EXECUTE FUNCTION notification_settings_forget_category();
