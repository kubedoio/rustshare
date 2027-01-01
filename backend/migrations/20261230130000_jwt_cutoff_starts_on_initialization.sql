-- A migration can be applied before the server is deployed. Only a previously
-- persisted cutoff proves that the older startup path initialized this policy.
ALTER TABLE security_config
    ALTER COLUMN first_deployed_at DROP NOT NULL,
    ALTER COLUMN first_deployed_at DROP DEFAULT;

UPDATE security_config
SET first_deployed_at = NULL
WHERE jwt_legacy_accept_until IS NULL;
