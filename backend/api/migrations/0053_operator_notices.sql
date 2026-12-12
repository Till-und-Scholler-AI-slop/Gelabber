-- GEL-308: the notice operators publish to everyone signed in (maintenance
-- or outage). A row is one version and is never edited: publishing inserts
-- a new row and marks the previous one removed, so a client that dismissed
-- one id shows the next. `operator/notice.rs` writes it.
CREATE TABLE operator_notices (
    id         UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    kind       TEXT        NOT NULL CHECK (kind IN ('maintenance', 'outage')),
    text_de    TEXT        NOT NULL CHECK (char_length(text_de) BETWEEN 1 AND 500),
    text_en    TEXT        NOT NULL CHECK (char_length(text_en) BETWEEN 1 AND 500),
    starts_at  TIMESTAMPTZ,
    ends_at    TIMESTAMPTZ,
    created_by UUID        REFERENCES users (id) ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    removed_at TIMESTAMPTZ,
    CHECK (starts_at IS NULL OR ends_at IS NULL OR starts_at < ends_at)
);
-- At most one notice is active; an expired one still holds the slot until
-- the next publish or remove replaces it.
CREATE UNIQUE INDEX operator_notices_one_active ON operator_notices ((true))
    WHERE removed_at IS NULL;
