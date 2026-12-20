-- GEL-190: the call diagnostics someone may send along with feedback, at
-- most 256 KiB. `json`, not `jsonb`: it keeps the text as it was checked,
-- while `jsonb` refuses \u0000 and writes 1e300 out in full.
ALTER TABLE feedback
    ADD COLUMN diagnostics JSON,
    ADD CONSTRAINT feedback_diagnostics_shape CHECK (
        diagnostics IS NULL
        OR (client <> 'form'
            AND json_typeof(diagnostics) = 'object'
            AND octet_length(diagnostics::text) <= 262144)
    );
