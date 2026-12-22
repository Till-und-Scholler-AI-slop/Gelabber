-- GEL-106: the operator's profile shows the badge "Betreiber". Off until
-- the operator switches it on: a visible operator account is a target.
ALTER TABLE operator_preferences
    ADD COLUMN profile_badge BOOLEAN NOT NULL DEFAULT false;
