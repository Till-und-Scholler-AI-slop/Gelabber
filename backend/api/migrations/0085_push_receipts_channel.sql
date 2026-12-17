-- GEL-239: a read withdraws the notifications of the account's other
-- devices (`push::withdraw`). It finds them by the conversation the pushed
-- message belongs to. Receipts written before this have none and age out
-- on their own.
ALTER TABLE push_receipts ADD COLUMN channel_id UUID;

-- The receipts of a subscription in one conversation. Leading with the
-- endpoint, it also serves the cascade from `push_subscriptions`.
CREATE INDEX push_receipts_endpoint_channel_idx ON push_receipts (endpoint, channel_id);
DROP INDEX push_receipts_endpoint_idx;
