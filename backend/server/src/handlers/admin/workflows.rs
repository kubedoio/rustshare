use axum::{
    extract::{Path, State},
    Json,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    handlers::{AdminUser, AppError},
    services::workflow_queries::{WorkflowError, WorkflowQueries, WorkflowRow, WorkflowUpdate},
    AppState,
};

#[derive(Serialize, utoipa::ToSchema)]
pub struct WorkflowResponse {
    pub id: String,
    pub key: String,
    pub name: String,
    pub trigger_type: String,
    pub status: String,
    pub subject: Option<String>,
    pub body: Option<String>,
    pub terms_enabled: bool,
    pub terms_text: Option<String>,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub updated_at: chrono::DateTime<chrono::Utc>,
    pub updated_by: Option<String>,
}

#[derive(Deserialize, utoipa::ToSchema)]
pub struct UpdateWorkflowRequest {
    pub subject: Option<String>,
    pub body: Option<String>,
    pub terms_enabled: Option<bool>,
    pub terms_text: Option<String>,
    pub status: Option<String>,
}

#[utoipa::path(
    get,
    path = "/api/v1/admin/workflows",
    tag = "Admin",
    responses(
        (status = 200, description = "Success"),
        (status = 401, description = "Unauthorized", body = crate::handlers::ErrorResponse),
    ),
)]
pub async fn list_workflows(
    State(state): State<AppState>,
    AdminUser { .. }: AdminUser,
) -> Result<Json<Vec<WorkflowResponse>>, AppError> {
    let rows = WorkflowQueries::list(&state.db_pool)
        .await
        .map_err(|e| AppError::internal(e.to_string()))?;

    Ok(Json(rows.into_iter().map(WorkflowResponse::from).collect()))
}

#[utoipa::path(
    get,
    path = "/api/v1/admin/workflows/{id}",
    tag = "Admin",
    responses(
        (status = 200, description = "Success"),
        (status = 401, description = "Unauthorized", body = crate::handlers::ErrorResponse),
    ),
)]
pub async fn get_workflow(
    State(state): State<AppState>,
    AdminUser { .. }: AdminUser,
    Path(id): Path<Uuid>,
) -> Result<Json<WorkflowResponse>, AppError> {
    let row = WorkflowQueries::get(&state.db_pool, id)
        .await
        .map_err(workflow_error)?;

    Ok(Json(WorkflowResponse::from(row)))
}

#[utoipa::path(
    put,
    path = "/api/v1/admin/workflows/{id}",
    tag = "Admin",
    responses(
        (status = 200, description = "Success"),
        (status = 401, description = "Unauthorized", body = crate::handlers::ErrorResponse),
    ),
)]
pub async fn update_workflow(
    State(state): State<AppState>,
    AdminUser { user_id: actor_id }: AdminUser,
    Path(id): Path<Uuid>,
    Json(req): Json<UpdateWorkflowRequest>,
) -> Result<Json<WorkflowResponse>, AppError> {
    let row = WorkflowQueries::update(
        &state.db_pool,
        id,
        actor_id,
        WorkflowUpdate {
            subject: req.subject,
            body: req.body,
            terms_enabled: req.terms_enabled,
            terms_text: req.terms_text,
            status: req.status,
        },
    )
    .await
    .map_err(workflow_error)?;

    Ok(Json(WorkflowResponse::from(row)))
}

#[utoipa::path(
    post,
    path = "/api/v1/admin/workflows/{id}/enable",
    tag = "Admin",
    responses(
        (status = 200, description = "Success"),
        (status = 401, description = "Unauthorized", body = crate::handlers::ErrorResponse),
    ),
)]
pub async fn enable_workflow(
    State(state): State<AppState>,
    AdminUser { user_id: actor_id }: AdminUser,
    Path(id): Path<Uuid>,
) -> Result<Json<WorkflowResponse>, AppError> {
    let row = WorkflowQueries::enable(&state.db_pool, id, actor_id)
        .await
        .map_err(workflow_error)?;

    Ok(Json(WorkflowResponse::from(row)))
}

#[utoipa::path(
    post,
    path = "/api/v1/admin/workflows/{id}/disable",
    tag = "Admin",
    responses(
        (status = 200, description = "Success"),
        (status = 401, description = "Unauthorized", body = crate::handlers::ErrorResponse),
    ),
)]
pub async fn disable_workflow(
    State(state): State<AppState>,
    AdminUser { user_id: actor_id }: AdminUser,
    Path(id): Path<Uuid>,
) -> Result<Json<WorkflowResponse>, AppError> {
    let row = WorkflowQueries::disable(&state.db_pool, id, actor_id)
        .await
        .map_err(workflow_error)?;

    Ok(Json(WorkflowResponse::from(row)))
}

fn workflow_error(error: WorkflowError) -> AppError {
    match error {
        WorkflowError::Database(error) => AppError::internal(error.to_string()),
        WorkflowError::NotFound => AppError::not_found("Workflow not found"),
        WorkflowError::EnableRequiresInviteEmail => {
            AppError::bad_request("Only invite_email workflow can be enabled currently")
        }
        WorkflowError::SmtpNotConfigured => AppError::bad_request(
            "SMTP must be configured and enabled before this workflow can be activated",
        ),
    }
}

impl From<WorkflowRow> for WorkflowResponse {
    fn from(row: WorkflowRow) -> Self {
        WorkflowResponse {
            id: row.id.to_string(),
            key: row.key,
            name: row.name,
            trigger_type: row.trigger_type,
            status: row.status,
            subject: row.subject,
            body: row.body,
            terms_enabled: row.terms_enabled,
            terms_text: row.terms_text,
            created_at: row.created_at,
            updated_at: row.updated_at,
            updated_by: row.updated_by.map(|u| u.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_workflow_row() -> WorkflowRow {
        let timestamp = chrono::DateTime::from_timestamp(1_700_000_000, 0).unwrap();
        WorkflowRow {
            id: Uuid::new_v4(),
            key: "invite_email".to_string(),
            name: "Invite email".to_string(),
            trigger_type: "manual".to_string(),
            status: "draft".to_string(),
            subject: Some("Subject".to_string()),
            body: Some("Body".to_string()),
            terms_enabled: true,
            terms_text: Some("Terms".to_string()),
            created_at: timestamp,
            updated_at: timestamp,
            updated_by: Some(Uuid::new_v4()),
        }
    }

    #[test]
    fn workflow_response_conversion_preserves_fields() {
        let row = sample_workflow_row();
        let id = row.id;
        let updated_by = row.updated_by.unwrap();
        let created_at = row.created_at;

        let response = WorkflowResponse::from(row);

        assert_eq!(response.id, id.to_string());
        assert_eq!(response.key, "invite_email");
        assert_eq!(response.name, "Invite email");
        assert_eq!(response.trigger_type, "manual");
        assert_eq!(response.status, "draft");
        assert_eq!(response.subject.as_deref(), Some("Subject"));
        assert_eq!(response.body.as_deref(), Some("Body"));
        assert!(response.terms_enabled);
        assert_eq!(response.terms_text.as_deref(), Some("Terms"));
        assert_eq!(response.created_at, created_at);
        assert_eq!(response.updated_by, Some(updated_by.to_string()));
    }

    #[test]
    fn workflow_errors_map_to_expected_api_errors() {
        match workflow_error(WorkflowError::NotFound) {
            AppError::NotFound(message) => assert_eq!(message, "Workflow not found"),
            other => panic!("unexpected error mapping: {other:?}"),
        }
        match workflow_error(WorkflowError::EnableRequiresInviteEmail) {
            AppError::BadRequest(message) => assert_eq!(
                message,
                "Only invite_email workflow can be enabled currently"
            ),
            other => panic!("unexpected error mapping: {other:?}"),
        }
        match workflow_error(WorkflowError::SmtpNotConfigured) {
            AppError::BadRequest(message) => assert_eq!(
                message,
                "SMTP must be configured and enabled before this workflow can be activated"
            ),
            other => panic!("unexpected error mapping: {other:?}"),
        }
        match workflow_error(WorkflowError::Database(sqlx::Error::RowNotFound)) {
            AppError::Internal(_) => {}
            other => panic!("unexpected error mapping: {other:?}"),
        }
    }
}
