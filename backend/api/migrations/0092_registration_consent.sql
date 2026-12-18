-- GEL-251: when a new account accepted the published terms and privacy
-- policy, and when it confirmed the instance's minimum age (API_MIN_AGE).
-- NULL: not given, or the account predates the question. No birth date is
-- stored.
ALTER TABLE users
    ADD COLUMN terms_accepted_at TIMESTAMPTZ,
    ADD COLUMN age_confirmed_at  TIMESTAMPTZ;
