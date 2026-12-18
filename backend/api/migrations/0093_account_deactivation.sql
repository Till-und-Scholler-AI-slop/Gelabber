-- GEL-287: people deactivate their own account and restore it by signing
-- in again.
--
-- `deactivated_at`: set by its owner (`POST /api/me/deactivate`), cleared
-- by the sign-in that restores it. The account keeps all its data; it has
-- no sessions, nothing new reaches it and nothing notifies it. An operator's
-- block (`disabled_at`) wins over it.
ALTER TABLE users ADD COLUMN deactivated_at TIMESTAMPTZ;

-- `restore`: the sign-in through a provider was started to restore a
-- deactivated account (`auth::oidc::routes::start`), kept from the flow to
-- the desktop app's exchange or the name step.
ALTER TABLE oidc_flows ADD COLUMN restore BOOLEAN NOT NULL DEFAULT false;
ALTER TABLE oidc_results ADD COLUMN restore BOOLEAN NOT NULL DEFAULT false;
