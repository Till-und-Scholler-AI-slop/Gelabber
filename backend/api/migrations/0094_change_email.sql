-- GEL-273: an account moves to another address once a link mailed there
-- was opened. `new_email` is that address; only a `change_email` token
-- has one.
ALTER TABLE account_tokens
    ADD COLUMN new_email TEXT,
    DROP CONSTRAINT account_tokens_purpose_check,
    ADD CONSTRAINT account_tokens_purpose_check
        CHECK (purpose IN ('verify_email', 'reset_password', 'sign_in', 'change_email')),
    ADD CONSTRAINT account_tokens_new_email_check
        CHECK ((purpose = 'change_email') = (new_email IS NOT NULL));
