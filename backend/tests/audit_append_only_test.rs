//! Append-only audit storage and self-auditing retention regression tests.
//! Run against a disposable PostgreSQL database only.

mod support;

use sqlx::Row;
use uuid::Uuid;

async fn pool() -> sqlx::PgPool {
    support::calendar_harness::connect_pool().await
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL database"]
async fn audit_rows_are_append_only_and_purge_is_self_audited() {
    let pool = pool().await;
    let quote_ident = |value: &str| format!("\"{}\"", value.replace('"', "\"\""));
    let maintenance_role_can_login: bool = sqlx::query_scalar(
        "SELECT rolcanlogin FROM pg_roles WHERE rolname = 'rustshare_audit_maintainer'",
    )
    .fetch_one(&pool)
    .await
    .expect("maintenance role exists");
    assert!(
        !maintenance_role_can_login,
        "audit maintenance role must be NOLOGIN"
    );
    let maintenance_role_comment: Option<String> = sqlx::query_scalar(
        "SELECT shobj_description(oid, 'pg_authid') FROM pg_roles WHERE rolname = 'rustshare_audit_maintainer'",
    )
    .fetch_one(&pool)
    .await
    .expect("maintenance role provenance comment");
    assert_eq!(
        maintenance_role_comment.as_deref(),
        Some("rustshare audit maintenance role v1")
    );
    let maintenance_role_is_restricted: bool = sqlx::query_scalar(
        "SELECT NOT rolsuper AND NOT rolcreatedb AND NOT rolcreaterole AND NOT rolinherit AND NOT rolreplication AND NOT rolbypassrls FROM pg_roles WHERE rolname = 'rustshare_audit_maintainer'",
    )
    .fetch_one(&pool)
    .await
    .expect("maintenance role attributes");
    assert!(maintenance_role_is_restricted);
    let purge_owner: String = sqlx::query_scalar(
        "SELECT pg_get_userbyid(p.proowner) FROM pg_proc p WHERE p.oid = 'audit_maintenance.purge_audit_before(regclass,timestamptz,text)'::regprocedure",
    )
    .fetch_one(&pool)
    .await
    .expect("purge function exists");
    assert_eq!(purge_owner, "rustshare_audit_maintainer");
    let migration_role_has_maintainer_membership: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM pg_auth_members m JOIN pg_roles r ON r.oid = m.member WHERE r.rolname = current_user AND m.roleid = (SELECT oid FROM pg_roles WHERE rolname = 'rustshare_audit_maintainer'))",
    )
    .fetch_one(&pool)
    .await
    .expect("migration role membership query");
    assert!(
        !migration_role_has_maintainer_membership,
        "migration role must not be a maintainer member"
    );
    let maintenance_role_has_memberships: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM pg_auth_members WHERE member=(SELECT oid FROM pg_roles WHERE rolname='rustshare_audit_maintainer') OR roleid=(SELECT oid FROM pg_roles WHERE rolname='rustshare_audit_maintainer'))",
    )
    .fetch_one(&pool)
    .await
    .expect("audit maintainer membership query");
    assert!(!maintenance_role_has_memberships);
    let user_id = Uuid::new_v4();
    let security_id = Uuid::new_v4();
    let recent_security_id = Uuid::new_v4();
    let share_id = Uuid::new_v4();
    let share_log_id = Uuid::new_v4();
    let recent_share_log_id = Uuid::new_v4();
    let event_id = Uuid::new_v4();
    let file_id = Uuid::new_v4();
    let old = chrono::Utc::now() - chrono::Duration::days(60);
    let reason = format!("audit test {}", Uuid::new_v4().simple());
    let recent_event_type = format!("audit.recent.{}", Uuid::new_v4().simple());

    sqlx::query("INSERT INTO users (id, username, email, password_hash, display_name, is_admin, storage_quota) VALUES ($1,$2,$3,'x','x',false,1)")
        .bind(user_id).bind(format!("audit_{user_id}")).bind(format!("{user_id}@test.local"))
        .execute(&pool).await.expect("seed user");
    sqlx::query("INSERT INTO admin_actions (actor_id, action_type, performed_at) VALUES ($1,'audit.test',$2)")
        .bind(user_id).bind(old).execute(&pool).await.expect("seed old admin action");
    sqlx::query("INSERT INTO user_security_events (id,user_id,event_type,description,occurred_at) VALUES ($1,$2,'test','test',$3)")
        .bind(security_id).bind(user_id).bind(old).execute(&pool).await.expect("seed security event");
    sqlx::query("INSERT INTO user_security_events (id,user_id,event_type,description) VALUES ($1,$2,'test.recent','recent')")
        .bind(recent_security_id).bind(user_id).execute(&pool).await.expect("seed recent security event");
    sqlx::query("INSERT INTO files (id,name,path,size,content_hash,storage_key,mime_type,owner_id,current_version,tenant_id) VALUES ($1,'audit','/audit',1,'hash',$2,'text/plain',$3,1,$4)")
        .bind(file_id).bind(format!("audit/{file_id}")).bind(user_id).bind(Uuid::new_v4())
        .execute(&pool).await.expect("seed file");
    sqlx::query("INSERT INTO shares (id,file_id,share_token,permissions,upload_only,access_count,created_by,tenant_id) VALUES ($1,$2,$3,'View',false,0,$4,$5)")
        .bind(share_id).bind(file_id).bind(format!("audit-{share_id}")).bind(user_id).bind(Uuid::new_v4())
        .execute(&pool).await.expect("seed share");
    sqlx::query(
        "INSERT INTO share_access_log (id,share_id,action,accessed_at) VALUES ($1,$2,'test',$3)",
    )
    .bind(share_log_id)
    .bind(share_id)
    .bind(old)
    .execute(&pool)
    .await
    .expect("seed share access");
    sqlx::query("INSERT INTO share_access_log (id,share_id,action) VALUES ($1,$2,'test.recent')")
        .bind(recent_share_log_id)
        .bind(share_id)
        .execute(&pool)
        .await
        .expect("seed recent share access");
    sqlx::query("INSERT INTO events (event_type,aggregate_id,aggregate_type,payload,user_id,timestamp,version,event_id) VALUES ('test',$1,'test','{}',$2,$3,1,$4)")
        .bind(Uuid::new_v4()).bind(user_id).bind(old).bind(event_id)
        .execute(&pool).await.expect("seed event");
    sqlx::query("INSERT INTO events (event_type,aggregate_id,aggregate_type,payload,user_id,version,event_id) VALUES ($1,$2,'test','{}',$3,1,$4)")
        .bind(&recent_event_type).bind(Uuid::new_v4()).bind(user_id).bind(Uuid::new_v4())
        .execute(&pool).await.expect("seed recent event");

    let runtime_role = format!("audit_runtime_{}", Uuid::new_v4().simple());
    let session_role: String = sqlx::query_scalar("SELECT current_user")
        .fetch_one(&pool)
        .await
        .unwrap();
    sqlx::query(&format!(
        "CREATE ROLE {} NOLOGIN",
        quote_ident(&runtime_role)
    ))
    .execute(&pool)
    .await
    .expect("create simulated non-owner runtime role");
    sqlx::query(&format!(
        "GRANT {} TO {}",
        quote_ident(&runtime_role),
        quote_ident(&session_role)
    ))
    .execute(&pool)
    .await
    .expect("allow test session to assume runtime role");
    sqlx::query(&format!(
        "GRANT USAGE ON SCHEMA public, audit_maintenance TO {}",
        quote_ident(&runtime_role)
    ))
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(&format!("GRANT SELECT, INSERT ON public.admin_actions, public.user_security_events, public.share_access_log, public.events TO {}", quote_ident(&runtime_role)))
        .execute(&pool).await.unwrap();
    sqlx::query(&format!(
        "GRANT USAGE, SELECT ON SEQUENCE public.events_id_seq TO {}",
        quote_ident(&runtime_role)
    ))
    .execute(&pool)
    .await
    .unwrap();

    let mut conn = pool.acquire().await.expect("acquire test connection");
    sqlx::query(&format!("SET ROLE {}", quote_ident(&runtime_role)))
        .execute(&mut *conn)
        .await
        .expect("assume non-owner runtime role");
    sqlx::query("INSERT INTO events (event_id,event_type,aggregate_id,aggregate_type,payload,user_id,version) VALUES ($1,'audit.runtime.insert',$2,'test','{}',$3,1)")
        .bind(Uuid::new_v4()).bind(Uuid::new_v4()).bind(user_id)
        .execute(&mut *conn).await.expect("non-owner runtime role can append events");
    for (table, privilege) in [
        ("admin_actions", "UPDATE"),
        ("admin_actions", "DELETE"),
        ("admin_actions", "TRUNCATE"),
        ("user_security_events", "UPDATE"),
        ("user_security_events", "DELETE"),
        ("user_security_events", "TRUNCATE"),
        ("share_access_log", "UPDATE"),
        ("share_access_log", "DELETE"),
        ("share_access_log", "TRUNCATE"),
        ("events", "UPDATE"),
        ("events", "DELETE"),
        ("events", "TRUNCATE"),
    ] {
        let allowed: bool = sqlx::query_scalar("SELECT has_table_privilege(current_user, $1, $2)")
            .bind(format!("public.{table}"))
            .bind(privilege)
            .fetch_one(&mut *conn)
            .await
            .unwrap();
        assert!(
            !allowed,
            "runtime role unexpectedly has {privilege} on {table}"
        );
    }
    assert!(
        sqlx::query("UPDATE admin_actions SET action_type='rewritten' WHERE actor_id=$1")
            .bind(user_id)
            .execute(&mut *conn)
            .await
            .is_err()
    );
    assert!(sqlx::query("DELETE FROM user_security_events WHERE id=$1")
        .bind(security_id)
        .execute(&mut *conn)
        .await
        .is_err());
    assert!(sqlx::query("TRUNCATE share_access_log")
        .execute(&mut *conn)
        .await
        .is_err());
    assert!(sqlx::query("DELETE FROM events WHERE user_id=$1")
        .bind(user_id)
        .execute(&mut *conn)
        .await
        .is_err());

    sqlx::query("RESET ROLE").execute(&mut *conn).await.unwrap();
    sqlx::query(&format!("GRANT UPDATE, DELETE, TRUNCATE ON public.admin_actions, public.user_security_events, public.share_access_log, public.events TO {}", quote_ident(&runtime_role)))
        .execute(&mut *conn).await.unwrap();
    sqlx::query(&format!("GRANT EXECUTE ON FUNCTION audit_maintenance.purge_audit_before(regclass, timestamptz, text) TO {}", quote_ident(&runtime_role)))
        .execute(&mut *conn).await.unwrap();
    sqlx::query(&format!("SET ROLE {}", quote_ident(&runtime_role)))
        .execute(&mut *conn)
        .await
        .unwrap();
    sqlx::query("SELECT set_config('rustshare.audit_maintenance','on',false)")
        .execute(&mut *conn)
        .await
        .unwrap();
    assert!(
        sqlx::query("UPDATE admin_actions SET action_type='rewritten' WHERE actor_id=$1")
            .bind(user_id)
            .execute(&mut *conn)
            .await
            .is_err()
    );
    assert!(sqlx::query("DELETE FROM user_security_events WHERE id=$1")
        .bind(security_id)
        .execute(&mut *conn)
        .await
        .is_err());
    assert!(sqlx::query("TRUNCATE share_access_log")
        .execute(&mut *conn)
        .await
        .is_err());
    assert!(sqlx::query("DELETE FROM events WHERE user_id=$1")
        .bind(user_id)
        .execute(&mut *conn)
        .await
        .is_err());
    sqlx::query("SELECT set_config('rustshare.audit_maintenance','off',false)")
        .execute(&mut *conn)
        .await
        .unwrap();

    let rejected: Result<i64, _> = sqlx::query_scalar("SELECT audit_maintenance.purge_audit_before('public.admin_actions'::regclass, now() - interval '1 day', 'too recent')")
        .fetch_one(&mut *conn).await;
    assert!(
        rejected.is_err(),
        "retention floor must reject a recent cutoff"
    );
    let rejected: Result<i64, _> = sqlx::query_scalar("SELECT audit_maintenance.purge_audit_before('public.users'::regclass, now() - interval '60 days', 'bad table')")
        .fetch_one(&mut *conn).await;
    assert!(rejected.is_err(), "unknown table must be rejected");

    for (table, event_id) in [
        ("user_security_events", security_id),
        ("share_access_log", share_log_id),
    ] {
        let purged: i64 = sqlx::query_scalar("SELECT audit_maintenance.purge_audit_before($1::regclass, now() - interval '30 days', $2)")
            .bind(format!("public.{table}"))
            .bind(&reason)
            .fetch_one(&mut *conn).await.expect("purge old audit rows");
        assert!(purged >= 1, "purge count for {table}");
        let row_remains: bool = match table {
            "user_security_events" => {
                sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM user_security_events WHERE id=$1)")
                    .bind(event_id)
                    .fetch_one(&pool)
                    .await
                    .unwrap()
            }
            _ => sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM share_access_log WHERE id=$1)")
                .bind(event_id)
                .fetch_one(&pool)
                .await
                .unwrap(),
        };
        assert!(!row_remains, "old row remains in {table}");
    }
    let purged_events: i64 = sqlx::query_scalar("SELECT audit_maintenance.purge_audit_before('public.events'::regclass, now() - interval '30 days', $1)")
        .bind(&reason)
        .fetch_one(&mut *conn).await.expect("purge old events");
    assert!(purged_events >= 1);
    let old_event_remains: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM events WHERE event_id=$1)")
            .bind(event_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(!old_event_remains);

    let purged: i64 = sqlx::query_scalar("SELECT audit_maintenance.purge_audit_before('public.admin_actions'::regclass, now() - interval '30 days', $1)")
        .bind(&reason)
        .fetch_one(&mut *conn).await.expect("run authorized purge as runtime role");
    sqlx::query("SELECT set_config('rustshare.audit_maintenance','off',false)")
        .execute(&mut *conn)
        .await
        .unwrap();
    sqlx::query("RESET ROLE").execute(&mut *conn).await.unwrap();
    drop(conn);
    assert!(purged >= 1);
    let record = sqlx::query("SELECT detail FROM admin_actions WHERE action_type='audit.retention_purge' AND detail->>'reason'=$1 ORDER BY performed_at DESC LIMIT 1")
        .bind(&reason)
        .fetch_one(&pool).await.expect("purge record survives its own purge");
    let detail: serde_json::Value = record.try_get("detail").unwrap();
    assert_eq!(detail["table"], "admin_actions");
    assert_eq!(detail["row_count"], purged);
    assert_eq!(detail["reason"], reason);

    let preserved_recent_rows: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM user_security_events WHERE id=$1) + (SELECT count(*) FROM share_access_log WHERE id=$2) + (SELECT count(*) FROM events WHERE event_type=$3 AND user_id=$4)",
    )
    .bind(recent_security_id)
    .bind(recent_share_log_id)
    .bind(recent_event_type)
    .bind(user_id)
    .fetch_one(&pool)
    .await
    .expect("recent audit rows remain");
    assert_eq!(preserved_recent_rows, 3);
    let purge_records: i64 = sqlx::query_scalar(
        "SELECT count(DISTINCT detail->>'table') FROM admin_actions WHERE action_type='audit.retention_purge' AND detail->>'reason'=$1 AND (detail->>'row_count')::bigint > 0",
    )
    .bind(&reason)
    .fetch_one(&pool)
    .await
    .expect("self-auditing retention records");
    assert_eq!(purge_records, 4);

    let recent_action_id: Uuid = sqlx::query_scalar(
        "INSERT INTO admin_actions (actor_id, action_type) VALUES ($1, 'audit.test.recent') RETURNING id",
    )
    .bind(user_id)
    .fetch_one(&pool)
    .await
    .expect("seed recent admin action");

    for statement in [
        format!("REVOKE ALL ON public.admin_actions, public.user_security_events, public.share_access_log, public.events FROM {}", quote_ident(&runtime_role)),
        format!("REVOKE ALL ON SEQUENCE public.events_id_seq FROM {}", quote_ident(&runtime_role)),
        format!("REVOKE ALL ON FUNCTION audit_maintenance.purge_audit_before(regclass, timestamptz, text) FROM {}", quote_ident(&runtime_role)),
        format!("REVOKE ALL ON SCHEMA public, audit_maintenance FROM {}", quote_ident(&runtime_role)),
        format!("REVOKE {} FROM {}", quote_ident(&runtime_role), quote_ident(&session_role)),
        format!("DROP ROLE {}", quote_ident(&runtime_role)),
    ] {
        sqlx::query(&statement).execute(&pool).await.expect("remove simulated runtime role");
    }

    sqlx::query("DELETE FROM shares WHERE id=$1")
        .bind(share_id)
        .execute(&pool)
        .await
        .expect("share deletion keeps access logs");
    let preserved: i64 = sqlx::query_scalar("SELECT count(*) FROM share_access_log WHERE id=$1")
        .bind(recent_share_log_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(preserved, 1);
    sqlx::query("DELETE FROM users WHERE id=$1")
        .bind(user_id)
        .execute(&pool)
        .await
        .expect("user deletion keeps security events");
    let preserved: i64 =
        sqlx::query_scalar("SELECT count(*) FROM user_security_events WHERE id=$1")
            .bind(recent_security_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(preserved, 1);
    let preserved_actor: Option<Uuid> =
        sqlx::query_scalar("SELECT actor_id FROM admin_actions WHERE id = $1")
            .bind(recent_action_id)
            .fetch_one(&pool)
            .await
            .expect("historical admin action survives user deletion");
    assert_eq!(preserved_actor, Some(user_id));
    pool.close().await;
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL database"]
async fn startup_guard_verifier_fails_when_a_guard_is_missing() {
    let pool = pool().await;
    rustshare_server::retention::verify_audit_guards(&pool)
        .await
        .expect("all guards present");
    sqlx::query("DROP TRIGGER admin_actions_truncate_guard ON public.admin_actions")
        .execute(&pool)
        .await
        .unwrap();
    let missing_guard = rustshare_server::retention::verify_audit_guards(&pool).await;
    sqlx::query("CREATE TRIGGER admin_actions_truncate_guard BEFORE TRUNCATE ON public.admin_actions FOR EACH STATEMENT EXECUTE FUNCTION audit_maintenance.audit_append_only_guard()")
        .execute(&pool).await.unwrap();
    assert!(missing_guard.is_err());
    rustshare_server::retention::verify_audit_guards(&pool)
        .await
        .expect("restored guards");
    pool.close().await;
}
