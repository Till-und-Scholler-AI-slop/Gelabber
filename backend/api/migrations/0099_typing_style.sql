-- GEL-81: how an account's typing looks to others. 'dots' (the default)
-- bounce one after the other, 'pulse' brightens all three together, 'still'
-- does not move. Read by the gateway for each typing frame and by
-- `GET /api/me/typing-style`.
ALTER TABLE users ADD COLUMN typing_style TEXT NOT NULL DEFAULT 'dots'
    CHECK (typing_style IN ('dots', 'pulse', 'still'));
