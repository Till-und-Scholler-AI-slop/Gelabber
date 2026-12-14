-- GEL-84: three voice flags. speak (16384) publishes the microphone,
-- camera (32768) the camera, voice_activity (65536) lets the clients open
-- the microphone by voice activity instead of only push-to-talk. Every role
-- keeps what it could do: all three went with join_voice (16).
UPDATE servers
   SET member_permissions = member_permissions | 16384 | 32768 | 65536
 WHERE member_permissions & 16 <> 0;
UPDATE server_roles
   SET permissions = permissions | 16384 | 32768 | 65536
 WHERE permissions & 16 <> 0;
ALTER TABLE servers ALTER COLUMN member_permissions SET DEFAULT 130108;
