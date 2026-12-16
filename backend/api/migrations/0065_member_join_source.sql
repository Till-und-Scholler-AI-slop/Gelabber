-- GEL-166: how each member joined, for moderators. NULL means the member
-- joined before v0.20, when nothing recorded it. The invite code has no
-- foreign key: invites get deleted, and the code is what moderators know.
-- The inviter goes with their account.
ALTER TABLE server_members
    ADD COLUMN joined_via  TEXT CHECK (joined_via IN ('invite', 'directory', 'request', 'created')),
    ADD COLUMN invite_code TEXT,
    ADD COLUMN invited_by  UUID REFERENCES users (id) ON DELETE SET NULL,
    ADD CONSTRAINT server_members_invite_source_check CHECK (
        CASE WHEN joined_via = 'invite' THEN invite_code IS NOT NULL
             ELSE invite_code IS NULL AND invited_by IS NULL END
    );

-- Keeps the SET NULL on account deletion from scanning every membership.
CREATE INDEX server_members_invited_by_idx ON server_members (invited_by)
    WHERE invited_by IS NOT NULL;

-- The creator's membership is inserted in the transaction that creates the
-- server, and both default to now(), the transaction's start: equal times
-- mark it. Nothing else can be told apart after the fact.
UPDATE server_members m SET joined_via = 'created'
  FROM servers s
 WHERE s.id = m.server_id AND m.joined_at = s.created_at;
