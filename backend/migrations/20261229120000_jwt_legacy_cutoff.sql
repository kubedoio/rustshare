-- Persist the first successful server initialization time so applying this
-- migration ahead of rollout does not consume the legacy JWT compatibility window.
ALTER TABLE security_config
    ADD COLUMN IF NOT EXISTS first_deployed_at TIMESTAMPTZ,
    ADD COLUMN IF NOT EXISTS jwt_legacy_accept_until TIMESTAMPTZ;
