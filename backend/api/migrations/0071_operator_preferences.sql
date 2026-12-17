-- GEL-172: what each operator wants from the console. No row means the
-- defaults. `report_mail_at` is when this operator's last report mail
-- went out (operator::report_mail); reports filed after it are the next
-- mail's count.
CREATE TABLE operator_preferences (
    user_id        UUID        PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    report_mail    BOOLEAN     NOT NULL DEFAULT true,
    report_mail_at TIMESTAMPTZ
);
