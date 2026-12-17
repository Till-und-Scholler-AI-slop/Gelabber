-- GEL-331: what an export contains, as its request chose it, and why a
-- failed one failed. An option that is missing counts as chosen, so exports
-- requested before this contain everything; a failure from before has no
-- reason.

ALTER TABLE account_exports
    ADD COLUMN options JSONB NOT NULL DEFAULT '{}'
        CHECK (jsonb_typeof(options) = 'object'),
    ADD COLUMN failure TEXT CHECK (failure IN ('too_large', 'internal'));
