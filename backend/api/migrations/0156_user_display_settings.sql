-- GEL-244: how an account's clients show messages, on every device. An
-- account without a row has never changed anything: all of it is on.
CREATE TABLE user_display_settings (
    user_id       UUID        PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    autoplay_gifs BOOLEAN     NOT NULL DEFAULT true,
    link_previews BOOLEAN     NOT NULL DEFAULT true,
    reactions     BOOLEAN     NOT NULL DEFAULT true,
    updated_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);
