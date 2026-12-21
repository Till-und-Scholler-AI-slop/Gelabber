-- GEL-282: each side of a DM pins it to the top of their list or closes it.
-- `pinned_at` orders pinned DMs, the most recently pinned first.
-- `closed_at` leaves the DM out of its member's list, history kept, until a
-- message the member reads arrives or they open the DM again: both set it
-- back to NULL (`dms::reopen`), so no clock is compared. NULL: not pinned,
-- not closed.
ALTER TABLE channel_members
    ADD COLUMN pinned_at TIMESTAMPTZ,
    ADD COLUMN closed_at TIMESTAMPTZ;
