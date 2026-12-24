//! Persistence queries for the installation-admin unified audit log.

use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

pub struct AuditLogFilters {
    pub event_type: String,
    pub tenant_id: Option<Uuid>,
    pub user_id: Option<Uuid>,
    pub from: Option<DateTime<Utc>>,
    pub to: Option<DateTime<Utc>>,
}

#[derive(sqlx::FromRow)]
pub struct AuditRow {
    pub id: Uuid,
    pub tenant_id: Option<Uuid>,
    pub correlation_id: Option<String>,
    pub outcome: String,
    pub occurred_at: DateTime<Utc>,
    pub event_type: String,
    pub actor_label: String,
    pub action_type: String,
    pub target_type: Option<String>,
    pub target_label: Option<String>,
    pub detail: serde_json::Value,
    pub actor_id: Option<Uuid>,
}

pub struct AuditLogPage {
    pub rows: Vec<AuditRow>,
    pub total: i64,
}

struct AuditQueryPlan {
    count_sql: String,
    select_sql: String,
}

pub async fn list_audit_log(
    pool: &PgPool,
    filters: AuditLogFilters,
    per_page: i64,
    offset: i64,
) -> Result<AuditLogPage, sqlx::Error> {
    let Some(plan) = build_query_plan(&filters) else {
        return Ok(AuditLogPage {
            rows: Vec::new(),
            total: 0,
        });
    };

    macro_rules! bind_params {
        ($q:expr) => {{
            let mut q = $q;
            if let Some(tenant_id) = filters.tenant_id {
                q = q.bind(tenant_id);
            }
            if let Some(user_id) = filters.user_id {
                q = q.bind(user_id);
            }
            if let Some(from) = filters.from {
                q = q.bind(from);
            }
            if let Some(to) = filters.to {
                q = q.bind(to);
            }
            q
        }};
    }

    let count_query = bind_params!(sqlx::query_scalar::<_, i64>(&plan.count_sql));
    let total = count_query.fetch_one(pool).await?;

    let rows = if offset >= total {
        Vec::new()
    } else {
        let select_query = bind_params!(sqlx::query_as::<_, AuditRow>(&plan.select_sql))
            .bind(per_page)
            .bind(offset);
        select_query.fetch_all(pool).await?
    };

    Ok(AuditLogPage { rows, total })
}

fn build_query_plan(filters: &AuditLogFilters) -> Option<AuditQueryPlan> {
    let include_share_access = matches!(filters.event_type.as_str(), "all" | "share_access");
    let include_security_event = matches!(filters.event_type.as_str(), "all" | "security_event");
    let include_admin_action = matches!(filters.event_type.as_str(), "all" | "admin_action");
    let user_id_active = filters.user_id.is_some();
    let effective_share_access = include_share_access && !user_id_active;

    let mut branches: Vec<String> = Vec::new();

    if effective_share_access {
        branches.push(
            "SELECT
                sal.id,
                s.tenant_id,
                NULL::text AS correlation_id,
                CASE WHEN sal.success THEN 'success' ELSE 'failure' END::text AS outcome,
                sal.accessed_at AS occurred_at,
                'share_access'::text AS event_type,
                'anonymous'::text AS actor_label,
                sal.action::text AS action_type,
                'share'::text AS target_type,
                sal.share_id::text AS target_label,
                json_build_object('success', sal.success)::jsonb AS detail,
                NULL::uuid AS actor_id
            FROM share_access_log sal
            JOIN shares s ON s.id = sal.share_id"
                .to_string(),
        );
    }

    if include_security_event {
        branches.push(
            "SELECT
                use2.id,
                u.tenant_id,
                NULL::text AS correlation_id,
                'observed'::text AS outcome,
                use2.occurred_at,
                'security_event'::text AS event_type,
                COALESCE(u.username, 'deleted_user')::text AS actor_label,
                use2.event_type::text AS action_type,
                NULL::text AS target_type,
                NULL::text AS target_label,
                '{}'::jsonb AS detail,
                use2.user_id AS actor_id
            FROM user_security_events use2
            LEFT JOIN users u ON u.id = use2.user_id"
                .to_string(),
        );
    }

    if include_admin_action {
        branches.push(
            "SELECT
                aa.id,
                aa.tenant_id,
                aa.correlation_id,
                aa.outcome,
                aa.performed_at AS occurred_at,
                'admin_action'::text AS event_type,
                CASE
                    WHEN COALESCE(aa.actor_principal_id, aa.actor_id) IS NULL
                    THEN CASE
                        WHEN aa.action_type = 'organization_admin.revoked'
                             AND aa.detail->>'actor_kind' = 'scim'
                        THEN 'scim'
                        ELSE 'system'
                    END
                    ELSE COALESCE(u.username, 'deleted_user')
                END::text AS actor_label,
                aa.action_type::text AS action_type,
                aa.target_type::text AS target_type,
                aa.target_id::text AS target_label,
                COALESCE(aa.detail, '{}'::jsonb) AS detail,
                COALESCE(aa.actor_principal_id, aa.actor_id) AS actor_id
            FROM admin_actions aa
            LEFT JOIN users u ON u.id = COALESCE(aa.actor_principal_id, aa.actor_id)"
                .to_string(),
        );
    }

    if branches.is_empty() {
        return None;
    }

    let union_sql = branches.join("\nUNION ALL\n");
    let cte_sql = format!("WITH all_events AS (\n{}\n)", union_sql);
    let mut where_parts: Vec<String> = Vec::new();
    let mut bind_index: u32 = 1;

    if filters.tenant_id.is_some() {
        where_parts.push(format!("tenant_id = ${bind_index}"));
        bind_index += 1;
    }

    if user_id_active {
        let pos = bind_index;
        where_parts.push(format!("actor_id = ${}", pos));
        bind_index += 1;
    }

    if filters.from.is_some() {
        let pos = bind_index;
        where_parts.push(format!("occurred_at >= ${}", pos));
        bind_index += 1;
    }

    if filters.to.is_some() {
        let pos = bind_index;
        where_parts.push(format!("occurred_at <= ${}", pos));
        bind_index += 1;
    }

    let where_clause = if where_parts.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", where_parts.join(" AND "))
    };

    let limit_pos = bind_index;
    bind_index += 1;
    let offset_pos = bind_index;
    let count_sql = format!("{cte_sql}\nSELECT COUNT(*) FROM all_events {where_clause}");
    let select_sql = format!(
        "{cte_sql}
SELECT id, tenant_id, correlation_id, outcome, occurred_at, event_type, actor_label,
       action_type, target_type, target_label, detail, actor_id
FROM all_events
{where_clause}
ORDER BY occurred_at DESC, id DESC, event_type ASC
LIMIT ${limit_pos} OFFSET ${offset_pos}"
    );

    Some(AuditQueryPlan {
        count_sql,
        select_sql,
    })
}

#[cfg(test)]
mod tests {
    use super::{build_query_plan, AuditLogFilters};
    use uuid::Uuid;

    #[test]
    fn query_plan_preserves_filter_and_pagination_bind_order() {
        let filters = AuditLogFilters {
            event_type: "all".to_string(),
            tenant_id: Some(Uuid::new_v4()),
            user_id: Some(Uuid::new_v4()),
            from: Some(chrono::Utc::now()),
            to: Some(chrono::Utc::now()),
        };

        let plan = build_query_plan(&filters).expect("all includes query branches");

        assert!(plan.count_sql.contains(
            "WHERE tenant_id = $1 AND actor_id = $2 AND occurred_at >= $3 AND occurred_at <= $4"
        ));
        assert!(plan.select_sql.ends_with("LIMIT $5 OFFSET $6"));
    }

    #[test]
    fn query_plan_excludes_share_access_when_filtering_by_user() {
        let filters = AuditLogFilters {
            event_type: "all".to_string(),
            tenant_id: None,
            user_id: Some(Uuid::new_v4()),
            from: None,
            to: None,
        };

        let plan = build_query_plan(&filters).expect("other audit branches remain active");

        assert!(!plan.count_sql.contains("FROM share_access_log"));
    }
}
