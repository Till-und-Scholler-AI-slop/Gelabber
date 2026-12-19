-- GEL-309: voice messages. A voice message is an audio attachment with the
-- length and the waveform its sender's client measured: claims the API checks
-- for their bounds (`attachments::voice`) and shows, never counts with.
ALTER TABLE attachments
    ADD COLUMN voice BOOLEAN NOT NULL DEFAULT false,
    ADD COLUMN duration_ms INTEGER,
    ADD COLUMN waveform BYTEA;

-- NOT VALID: every row there is has the defaults above, so the table need
-- not be read.
ALTER TABLE attachments ADD CONSTRAINT attachments_voice_whole CHECK (
    voice = (duration_ms IS NOT NULL) AND voice = (waveform IS NOT NULL)
) NOT VALID;
