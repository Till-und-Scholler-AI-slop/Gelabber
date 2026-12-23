-- GEL-284: one shared whiteboard per server, kept until it is cleared.
--
-- `revision` rises by one with every change of the board and numbers it on
-- the gateway. Removals up to `floor` are forgotten: a client that knows the
-- board only from before it reads everything again.
CREATE TABLE server_whiteboards (
    server_id UUID PRIMARY KEY REFERENCES servers(id) ON DELETE CASCADE,
    revision BIGINT NOT NULL DEFAULT 0,
    floor BIGINT NOT NULL DEFAULT 0 CHECK (floor <= revision)
);

-- `z` is the revision that first put the element on the board: later ones
-- cover earlier ones. A removed element keeps its row, without its content,
-- until clients had the time to hear of it (`servers::whiteboard`).
CREATE TABLE whiteboard_elements (
    server_id UUID NOT NULL REFERENCES server_whiteboards(server_id) ON DELETE CASCADE,
    id UUID NOT NULL,
    author_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK (kind IN ('pen', 'note', 'rect', 'arrow')),
    data JSONB,
    z BIGINT NOT NULL,
    revision BIGINT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    deleted_at TIMESTAMPTZ,
    PRIMARY KEY (server_id, id),
    CHECK ((data IS NULL) = (deleted_at IS NOT NULL))
);
CREATE UNIQUE INDEX whiteboard_elements_revision_key ON whiteboard_elements (server_id, revision);
CREATE INDEX whiteboard_elements_author_id_idx ON whiteboard_elements (author_id, server_id, id);
