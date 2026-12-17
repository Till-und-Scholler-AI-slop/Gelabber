-- GEL-277: the version of a session's app or browser, so two sessions of
-- the same browser can be told apart. Only the major version of a browser
-- ("133") and the minor one of the desktop app ("0.22"), parsed from
-- User-Agent like device_client (auth::device). NULL where it is not known;
-- a session from before this gets it at its next renewal (session::touch).
ALTER TABLE sessions ADD COLUMN device_version TEXT;
