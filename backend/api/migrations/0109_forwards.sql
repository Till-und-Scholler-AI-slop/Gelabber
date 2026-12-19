-- GEL-151: a forwarded message. Where the original is and when it was
-- written, kept as they were: no foreign keys, so a forward outlives its
-- original. The forward of a forward names the first original.
ALTER TABLE messages
    ADD COLUMN forward_channel_id UUID,
    ADD COLUMN forward_message_id UUID,
    ADD COLUMN forward_created_at TIMESTAMPTZ;

-- NOT VALID: every row there is has the defaults above, so the table need
-- not be read.
ALTER TABLE messages ADD CONSTRAINT messages_forward_whole CHECK (
    (forward_message_id IS NULL) = (forward_channel_id IS NULL)
    AND (forward_message_id IS NULL) = (forward_created_at IS NULL)
) NOT VALID;

-- The forward's attachments are rows of its own that name the same stored
-- file. `shared` is true on every row of a file that was ever forwarded, the
-- original's included (set under its row lock before the first copy exists).
ALTER TABLE attachments
    ADD COLUMN shared BOOLEAN NOT NULL DEFAULT false;

-- A deleted row of a shared file. Whether it was the file's last one is
-- decided by the cleanup worker (`attachments::cleanup::release_shared`),
-- not here: two deletes at once would each still see the other's row and the
-- file would stay forever. One row per delete and no unique key, so two
-- cascades over the same files never wait for each other.
CREATE TABLE attachment_releases (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    object_key TEXT NOT NULL,
    retain_until TIMESTAMPTZ NOT NULL,
    picture BOOLEAN NOT NULL
);

-- As 0037 for a file that was never forwarded.
CREATE OR REPLACE FUNCTION attachment_delete_intent() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    picture BOOLEAN := OLD.content_type IN ('image/jpeg', 'image/png', 'image/gif', 'image/webp');
BEGIN
    IF OLD.shared THEN
        INSERT INTO attachment_releases (object_key, retain_until, picture)
            VALUES (OLD.object_key, OLD.expires_at + interval '15 minutes', picture);
        RETURN OLD;
    END IF;
    INSERT INTO storage_cleanup (object_key, retain_until, quota_uploader, quota_day, reserved_bytes)
        VALUES (OLD.object_key, OLD.expires_at + interval '15 minutes', OLD.uploader_id, OLD.quota_day,
            CASE WHEN OLD.quota_state='reserved' THEN OLD.size_bytes ELSE 0 END)
        ON CONFLICT (object_key) DO UPDATE SET
            next_attempt=now(), retain_until=GREATEST(storage_cleanup.retain_until, EXCLUDED.retain_until),
            quota_uploader=EXCLUDED.quota_uploader, quota_day=EXCLUDED.quota_day,
            reserved_bytes=GREATEST(storage_cleanup.reserved_bytes, EXCLUDED.reserved_bytes);
    IF picture THEN
        INSERT INTO storage_cleanup (object_key, retain_until)
            VALUES (OLD.object_key || '/t400', now()), (OLD.object_key || '/t800', now())
            ON CONFLICT (object_key) DO UPDATE SET next_attempt=now();
    END IF;
    RETURN OLD;
END $$;

-- As 0008, but a row inserted as 'unused' uploaded nothing: the forward's
-- copy of a file costs its sender no quota.
CREATE OR REPLACE FUNCTION attachment_quota_insert() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.quota_state='unused' THEN RETURN NEW; END IF;
    IF NEW.message_id IS NOT NULL THEN NEW.quota_state='consumed'; END IF;
    INSERT INTO upload_daily_usage (uploader_id, day, reserved, consumed)
        VALUES (NEW.uploader_id, NEW.quota_day,
            CASE WHEN NEW.quota_state='reserved' THEN NEW.size_bytes ELSE 0 END,
            CASE WHEN NEW.quota_state='consumed' THEN NEW.size_bytes ELSE 0 END)
        ON CONFLICT (uploader_id, day) DO UPDATE SET
            reserved=upload_daily_usage.reserved+EXCLUDED.reserved,
            consumed=upload_daily_usage.consumed+EXCLUDED.consumed;
    RETURN NEW;
END $$;
