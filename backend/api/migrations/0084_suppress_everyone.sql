-- GEL-207: a member can ignore `@everyone` and `@here` in a server while
-- personal mentions still reach them. The switch lives on the server's row;
-- a channel's or DM's row never carries it.
ALTER TABLE notification_settings
    ADD COLUMN suppress_everyone BOOLEAN NOT NULL DEFAULT false,
    ADD CONSTRAINT notification_settings_suppress_everyone_check
        CHECK (NOT suppress_everyone OR scope_kind = 'server');

-- Whether a message names `viewer` personally: by the token `<@viewer>` in
-- its text, through one of its mentioned roles they hold (GEL-107), or as a
-- reply to a message of theirs (GEL-228, `reply_to`). Callers also require
-- `viewer` among the message's mentions, so a reply that did not mention the
-- original's author stays no mention. What reached `viewer` only through
-- `@everyone` or `@here` is not personal. The text is searched as is,
-- without telling code apart, as the web and desktop clients search it.
CREATE FUNCTION names_personally(content TEXT, roles UUID[], reply_to UUID, viewer UUID)
RETURNS boolean LANGUAGE sql STABLE AS $$
    -- Qualified: inside a query of `messages`, `content` and `reply_to`
    -- would name its columns.
    SELECT strpos(lower(names_personally.content), '<@' || names_personally.viewer::text || '>') > 0
        OR (cardinality(names_personally.roles) > 0 AND EXISTS (
            SELECT 1 FROM server_member_roles mr
            WHERE mr.user_id = names_personally.viewer
              AND mr.role_id = ANY(names_personally.roles)))
        OR (names_personally.reply_to IS NOT NULL AND EXISTS (
            SELECT 1 FROM messages o
            WHERE o.id = names_personally.reply_to AND o.author_id = names_personally.viewer))
$$;
