-- GEL-306: a client sends a message again when it cannot tell whether the
-- first attempt arrived. The attempt's id (`nonce` in the create request,
-- #355) is kept with the message, so a repeated send by the same author
-- finds the message instead of writing it twice (`messages/mod.rs`).
--
-- NULL for messages from before this migration and for sends without a
-- nonce. Nullable without a default: a metadata-only change, no table
-- rewrite. The unique index is 0052.
ALTER TABLE messages ADD COLUMN client_nonce UUID;
