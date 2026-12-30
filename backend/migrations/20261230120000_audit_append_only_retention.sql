-- Audit rows are append-only for application sessions. Rollback requires
-- dropping the maintenance functions and triggers and restoring the original
-- audit foreign keys, which makes the audit history mutable again.
-- Apply this migration as a PostgreSQL superuser. The operator can grant
-- purge execution to a separate non-owner runtime role after migration.

DO $$
DECLARE
    maintainer_oid oid;
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_roles WHERE rolname = current_user AND rolsuper
    ) THEN
        RAISE EXCEPTION 'audit retention migration must run as a PostgreSQL superuser'
            USING ERRCODE = 'insufficient_privilege';
    END IF;
    SELECT oid INTO maintainer_oid
    FROM pg_roles
    WHERE rolname = 'rustshare_audit_maintainer';
    IF maintainer_oid IS NULL THEN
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
    IF maintainer_oid IS NOT NULL THEN
        IF shobj_description(maintainer_oid, 'pg_authid') IS DISTINCT FROM 'rustshare audit maintenance role v1'
           OR EXISTS (
                SELECT 1 FROM pg_roles
                WHERE oid = maintainer_oid
                  AND (rolcanlogin OR rolsuper OR rolcreatedb OR rolcreaterole OR rolinherit
                       OR rolreplication OR rolbypassrls)
           )
           OR EXISTS (
                SELECT 1 FROM pg_auth_members
                WHERE roleid = maintainer_oid OR member = maintainer_oid
           ) THEN
            RAISE EXCEPTION 'audit maintainer role exists without the expected restricted provenance'
                USING ERRCODE = 'duplicate_object';
        END IF;
    END IF;
END;
$$;
CREATE SCHEMA audit_maintenance AUTHORIZATION rustshare_audit_maintainer;

DO $$
BEGIN
    EXECUTE format('GRANT USAGE, CREATE ON SCHEMA audit_maintenance TO %I', current_user);
END;
$$;

GRANT SELECT, DELETE ON public.admin_actions, public.user_security_events,
    public.share_access_log, public.events TO rustshare_audit_maintainer;
GRANT INSERT ON public.admin_actions TO rustshare_audit_maintainer;
GRANT USAGE ON SCHEMA public TO rustshare_audit_maintainer;

CREATE FUNCTION audit_maintenance.audit_append_only_guard()
RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog
AS $$
BEGIN
    IF current_user <> 'rustshare_audit_maintainer'
       OR current_setting('rustshare.audit_maintenance', true) IS DISTINCT FROM 'on' THEN
        RAISE EXCEPTION 'audit tables are append-only'
            USING ERRCODE = 'insufficient_privilege';
    END IF;
    IF TG_OP = 'DELETE' THEN
        RETURN OLD;
    END IF;
    RETURN NEW;
END;
$$;
ALTER FUNCTION audit_maintenance.audit_append_only_guard() OWNER TO rustshare_audit_maintainer;
REVOKE ALL ON FUNCTION audit_maintenance.audit_append_only_guard() FROM PUBLIC;
DO $$
BEGIN
    EXECUTE format('GRANT EXECUTE ON FUNCTION audit_maintenance.audit_append_only_guard() TO %I', current_user);
END;
$$;

DO $$
DECLARE
    table_name text;
BEGIN
    FOREACH table_name IN ARRAY ARRAY['admin_actions', 'user_security_events', 'share_access_log', 'events'] LOOP
        EXECUTE format('CREATE TRIGGER %I BEFORE UPDATE OR DELETE ON public.%I FOR EACH ROW EXECUTE FUNCTION audit_maintenance.audit_append_only_guard()', table_name || '_append_only_guard', table_name);
        EXECUTE format('CREATE TRIGGER %I BEFORE TRUNCATE ON public.%I FOR EACH STATEMENT EXECUTE FUNCTION audit_maintenance.audit_append_only_guard()', table_name || '_truncate_guard', table_name);
    END LOOP;
END;
$$;

DROP TRIGGER IF EXISTS admin_actions_append_only ON public.admin_actions;
DROP FUNCTION IF EXISTS public.prevent_admin_action_rewrite();

-- Historical identifiers remain available after the referenced records are removed.
ALTER TABLE public.admin_actions DROP CONSTRAINT IF EXISTS admin_actions_actor_id_fkey;
ALTER TABLE public.share_access_log DROP CONSTRAINT IF EXISTS share_access_log_share_id_fkey;
ALTER TABLE public.user_security_events DROP CONSTRAINT IF EXISTS user_security_events_user_id_fkey;

CREATE FUNCTION audit_maintenance.purge_audit_before(
    audit_table regclass,
    cutoff timestamptz,
    reason text
) RETURNS bigint
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog
AS $$
DECLARE
    table_name text;
    rows_to_delete bigint;
    rows_deleted bigint;
BEGIN
    CASE audit_table
        WHEN 'public.admin_actions'::regclass THEN table_name := 'admin_actions';
        WHEN 'public.user_security_events'::regclass THEN table_name := 'user_security_events';
        WHEN 'public.share_access_log'::regclass THEN table_name := 'share_access_log';
        WHEN 'public.events'::regclass THEN table_name := 'events';
        ELSE RAISE EXCEPTION 'unsupported audit table' USING ERRCODE = 'invalid_parameter_value';
    END CASE;
    IF cutoff IS NULL OR cutoff > clock_timestamp() - interval '30 days' THEN
        RAISE EXCEPTION 'audit cutoff must be at least 30 days old' USING ERRCODE = 'invalid_parameter_value';
    END IF;
    IF reason IS NULL OR length(btrim(reason)) = 0 OR length(reason) > 500 THEN
        RAISE EXCEPTION 'audit purge reason must contain 1 to 500 characters' USING ERRCODE = 'invalid_parameter_value';
    END IF;

    EXECUTE format('LOCK TABLE public.%I IN SHARE ROW EXCLUSIVE MODE', table_name);
    CASE table_name
        WHEN 'admin_actions' THEN EXECUTE 'SELECT count(*) FROM public.admin_actions WHERE performed_at < $1' INTO rows_to_delete USING cutoff;
        WHEN 'user_security_events' THEN EXECUTE 'SELECT count(*) FROM public.user_security_events WHERE occurred_at < $1' INTO rows_to_delete USING cutoff;
        WHEN 'share_access_log' THEN EXECUTE 'SELECT count(*) FROM public.share_access_log WHERE accessed_at < $1' INTO rows_to_delete USING cutoff;
        WHEN 'events' THEN EXECUTE 'SELECT count(*) FROM public.events WHERE "timestamp" < $1' INTO rows_to_delete USING cutoff;
    END CASE;

    INSERT INTO public.admin_actions(action_type, target_type, detail, performed_at, outcome)
    VALUES ('audit.retention_purge', table_name,
            jsonb_build_object('table', table_name, 'cutoff', cutoff,
                               'row_count', rows_to_delete, 'caller', session_user,
                               'reason', btrim(reason)), clock_timestamp(), 'success');

    PERFORM set_config('rustshare.audit_maintenance', 'on', true);
    CASE table_name
        WHEN 'admin_actions' THEN EXECUTE 'DELETE FROM public.admin_actions WHERE performed_at < $1' USING cutoff;
        WHEN 'user_security_events' THEN EXECUTE 'DELETE FROM public.user_security_events WHERE occurred_at < $1' USING cutoff;
        WHEN 'share_access_log' THEN EXECUTE 'DELETE FROM public.share_access_log WHERE accessed_at < $1' USING cutoff;
        WHEN 'events' THEN EXECUTE 'DELETE FROM public.events WHERE "timestamp" < $1' USING cutoff;
    END CASE;
    GET DIAGNOSTICS rows_deleted = ROW_COUNT;
    IF rows_deleted <> rows_to_delete THEN
        RAISE EXCEPTION 'audit purge row count changed while locked';
    END IF;
    RETURN rows_deleted;
END;
$$;
ALTER FUNCTION audit_maintenance.purge_audit_before(regclass, timestamptz, text)
    OWNER TO rustshare_audit_maintainer;
REVOKE ALL ON FUNCTION audit_maintenance.purge_audit_before(regclass, timestamptz, text) FROM PUBLIC;

DO $$
BEGIN
    EXECUTE format('REVOKE UPDATE, DELETE, TRUNCATE ON public.admin_actions, public.user_security_events, public.share_access_log, public.events FROM %I', current_user);
    EXECUTE format('REVOKE CREATE ON SCHEMA audit_maintenance FROM %I', current_user);
    EXECUTE format('GRANT EXECUTE ON FUNCTION audit_maintenance.purge_audit_before(regclass, timestamptz, text) TO %I', current_user);
END;
$$;
