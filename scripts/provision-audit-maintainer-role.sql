DO $$
DECLARE
    maintainer_oid oid;
BEGIN
    SELECT oid INTO maintainer_oid
    FROM pg_roles
    WHERE rolname = 'rustshare_audit_maintainer';
    IF maintainer_oid IS NULL THEN
        IF NOT EXISTS (
            SELECT 1 FROM pg_roles WHERE rolname = current_user AND rolsuper
        ) THEN
            RAISE EXCEPTION 'restoring this backup needs a PostgreSQL superuser to provision the audit maintenance role'
                USING ERRCODE = 'insufficient_privilege';
        END IF;
        BEGIN
            CREATE ROLE rustshare_audit_maintainer
                NOLOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOREPLICATION NOBYPASSRLS;
            EXECUTE 'COMMENT ON ROLE rustshare_audit_maintainer IS ''rustshare audit maintenance role v1''';
        EXCEPTION WHEN duplicate_object OR unique_violation THEN
            SELECT oid INTO maintainer_oid
            FROM pg_roles
            WHERE rolname = 'rustshare_audit_maintainer';
        END;
    END IF;
    IF maintainer_oid IS NOT NULL AND (
        shobj_description(maintainer_oid, 'pg_authid') IS DISTINCT FROM 'rustshare audit maintenance role v1'
        OR EXISTS (
            SELECT 1 FROM pg_roles
            WHERE oid = maintainer_oid
              AND (rolcanlogin OR rolsuper OR rolcreatedb OR rolcreaterole OR rolinherit
                   OR rolreplication OR rolbypassrls)
        )
        OR EXISTS (
            SELECT 1 FROM pg_auth_members
            WHERE roleid = maintainer_oid OR member = maintainer_oid
        )
    ) THEN
        RAISE EXCEPTION 'existing audit maintenance role lacks expected restricted provenance'
            USING ERRCODE = 'duplicate_object';
    END IF;
END;
$$;
