-- GEL-136: a member flags a message to the server's moderators
-- (servers::flags), and a reporter hears that their report or flag was
-- handled (operator::report_notices).

-- `message_id` and `channel_id` have no foreign key: the flag and its
-- snapshot (operator::reports::message_snapshot) outlive the message and
-- its channel. Deleting the server takes its flags along.
CREATE TABLE message_flags (
    id          UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    server_id   UUID        NOT NULL REFERENCES servers (id) ON DELETE CASCADE,
    channel_id  UUID        NOT NULL,
    message_id  UUID        NOT NULL,
    reporter_id UUID        REFERENCES users (id) ON DELETE SET NULL,
    reason      TEXT        NOT NULL
                            CHECK (reason IN ('spam', 'harassment', 'sexual', 'illegal', 'other')),
    details     TEXT        NOT NULL DEFAULT '' CHECK (char_length(details) <= 1000),
    snapshot    JSONB       NOT NULL,
    status      TEXT        NOT NULL DEFAULT 'open' CHECK (status IN ('open', 'done')),
    handled_by  UUID        REFERENCES users (id) ON DELETE SET NULL,
    handled_at  TIMESTAMPTZ,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK ((status = 'open') = (handled_at IS NULL))
);
-- One open flag per person and message; a repeat returns the open one.
CREATE UNIQUE INDEX message_flags_one_open_per_reporter
    ON message_flags (message_id, reporter_id) WHERE status = 'open';
-- The moderators' list and its count.
CREATE INDEX message_flags_open_idx
    ON message_flags (server_id, created_at) WHERE status = 'open';

-- Whether `p_user` may see a flag on a message in `p_channel` of
-- `p_server`: a moderator sees only the flags of channels they can see.
-- Once the channel is gone, only the owner sees its flags.
CREATE FUNCTION flag_visible_to(p_channel UUID, p_server UUID, p_user UUID) RETURNS BOOLEAN
LANGUAGE sql STABLE AS $$
  SELECT COALESCE(channel_visible_to(p_channel, p_user),
                  EXISTS (SELECT 1 FROM servers WHERE id = p_server AND owner_id = p_user))
$$;

-- What a reporter is told once an operator closed their report or a
-- moderator marked their flag done: the target's kind and name, never the
-- outcome. Kept until the reporter dismisses it.
CREATE TABLE report_notices (
    id          UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id     UUID        NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    target_kind TEXT        NOT NULL CHECK (target_kind IN ('server', 'message', 'account')),
    target_name TEXT        NOT NULL,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX report_notices_user_idx ON report_notices (user_id, created_at);
