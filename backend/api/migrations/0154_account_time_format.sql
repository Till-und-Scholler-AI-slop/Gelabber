-- GEL-260: whether an account reads times of day with a 12-hour (h12) or a
-- 24-hour clock (h23). 'auto' follows its language (`users.locale`).
ALTER TABLE users
    ADD COLUMN time_format TEXT NOT NULL DEFAULT 'auto'
        CHECK (time_format IN ('auto', 'h12', 'h23'));
