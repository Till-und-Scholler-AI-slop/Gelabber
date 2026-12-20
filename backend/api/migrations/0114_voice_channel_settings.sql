-- GEL-158: what a voice channel allows. `user_limit` is how many people may
-- be in it at once (NULL: no limit), checked when the gateway gives out a
-- seat. `audio_quality` sets the microphone bitrate its callers send with.
ALTER TABLE channels
    ADD COLUMN user_limit    SMALLINT CHECK (user_limit BETWEEN 1 AND 99),
    ADD COLUMN audio_quality TEXT NOT NULL DEFAULT 'standard'
        CHECK (audio_quality IN ('standard', 'high', 'music')),
    ADD CONSTRAINT channels_voice_settings
        CHECK (kind = 'voice' OR (user_limit IS NULL AND audio_quality = 'standard'));
