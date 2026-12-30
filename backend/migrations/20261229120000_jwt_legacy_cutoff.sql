-- Persist the first deployment time so the legacy JWT compatibility deadline
-- cannot move forward when the server restarts or its access-token TTL changes.
ALTER TABLE security_config
    ADD COLUMN IF NOT EXISTS first_deployed_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    ADD COLUMN IF NOT EXISTS jwt_legacy_accept_until TIMESTAMPTZ;
