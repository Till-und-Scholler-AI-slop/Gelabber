-- GEL-151: several attachments may name the same stored file (0109).
ALTER TABLE attachments DROP CONSTRAINT attachments_object_key_key;
