use axum::{
    extract::{Path, State},
    Json,
};
use serde::{Deserialize, Serialize};

use crate::{
    handlers::{AppError, AuthenticatedUser},
    services::invite_service::{self, InviteError},
    AppState,
};

#[derive(Deserialize, utoipa::ToSchema)]
pub struct CreateInviteRequest {
    pub recipient_email: String,
    /// Kept for API compatibility; the server ignores it and always builds the
    /// emailed invite link from `RUSTSHARE_PUBLIC_URL` (see `create_invite`).
    pub origin: Option<String>,
}

#[derive(Serialize, utoipa::ToSchema)]
pub struct CreateInviteResponse {
    pub token: String,
    pub invite_link: String,
    pub expires_at: chrono::DateTime<chrono::Utc>,
}

#[utoipa::path(
    post,
    path = "/api/v1/invites",
    tag = "Invites",
    responses(
        (status = 200, description = "Success"),
        (status = 401, description = "Unauthorized", body = crate::handlers::ErrorResponse),
    ),
)]
pub async fn create_invite(
    State(state): State<AppState>,
    AuthenticatedUser { user_id, .. }: AuthenticatedUser,
    Json(req): Json<CreateInviteRequest>,
) -> Result<Json<CreateInviteResponse>, AppError> {
    let created = invite_service::create(
        &state.db_pool,
        &state.secret_key,
        &state.public_base_url,
        user_id,
        &req.recipient_email,
    )
    .await
    .map_err(map_invite_error)?;

    Ok(Json(CreateInviteResponse {
        token: created.token,
        invite_link: created.invite_link,
        expires_at: created.expires_at,
    }))
}

#[derive(Serialize, utoipa::ToSchema)]
pub struct InviteDetailResponse {
    pub sender_name: String,
    pub recipient_email: String,
    pub subject: String,
    pub body: String,
    pub terms_enabled: bool,
    pub terms_text: Option<String>,
    pub expires_at: chrono::DateTime<chrono::Utc>,
}

#[utoipa::path(
    get,
    path = "/api/v1/invites/{token}",
    tag = "Invites",
    params(("token" = String, Path, description = "Token")),
    responses(
        (status = 200, description = "Success", body = InviteDetailResponse),
        (status = 401, description = "Unauthorized", body = crate::handlers::ErrorResponse),
        (status = 404, description = "Not found", body = crate::handlers::ErrorResponse),
    ),
)]
pub async fn get_invite(
    State(state): State<AppState>,
    Path(token): Path<String>,
) -> Result<Json<InviteDetailResponse>, AppError> {
    let detail = invite_service::get(&state.db_pool, &token)
        .await
        .map_err(map_invite_error)?;

    Ok(Json(InviteDetailResponse {
        sender_name: detail.sender_name,
        recipient_email: detail.recipient_email,
        subject: detail.subject,
        body: detail.body,
        terms_enabled: detail.terms_enabled,
        terms_text: detail.terms_text,
        expires_at: detail.expires_at,
    }))
}

#[derive(Deserialize, utoipa::ToSchema)]
pub struct AcceptInviteRequest {
    pub display_name: String,
    pub email: String,
    pub password: String,
    pub terms_accepted: Option<bool>,
}

#[derive(Serialize, utoipa::ToSchema)]
pub struct AcceptInviteResponse {
    pub id: String,
    pub email: String,
    pub display_name: String,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

#[utoipa::path(
    post,
    path = "/api/v1/invites/{token}/accept",
    tag = "Invites",
    params(("token" = String, Path, description = "Token")),
    request_body = AcceptInviteRequest,
    responses(
        (status = 200, description = "Success", body = AcceptInviteResponse),
        (status = 401, description = "Unauthorized", body = crate::handlers::ErrorResponse),
        (status = 404, description = "Not found", body = crate::handlers::ErrorResponse),
    ),
)]
pub async fn accept_invite(
    State(state): State<AppState>,
    Path(token): Path<String>,
    Json(req): Json<AcceptInviteRequest>,
) -> Result<Json<AcceptInviteResponse>, AppError> {
    let accepted = invite_service::accept(
        &state.db_pool,
        invite_service::AcceptInviteInput {
            token: &token,
            display_name: &req.display_name,
            email: &req.email,
            password: &req.password,
            terms_accepted: req.terms_accepted,
        },
    )
    .await
    .map_err(map_invite_error)?;

    Ok(Json(AcceptInviteResponse {
        id: accepted.id.to_string(),
        email: accepted.email,
        display_name: accepted.display_name,
        created_at: accepted.created_at,
    }))
}

fn map_invite_error(error: InviteError) -> AppError {
    match error {
        InviteError::Database(error) => AppError::from(error),
        InviteError::PasswordHash(message) => AppError::internal(message),
        InviteError::WorkflowInactive => AppError::bad_request("Invite workflow is not active"),
        InviteError::IdentifierUnavailable => {
            AppError::conflict("Invitation identifier is unavailable")
        }
        InviteError::InviteUnavailable => {
            AppError::gone("Invite link has expired or already been used")
        }
        InviteError::EmailMismatch => {
            AppError::bad_request("Email does not match the invited address")
        }
        InviteError::PasswordTooShort => {
            AppError::bad_request("Password must be at least 8 characters")
        }
        InviteError::PasswordTooLong => {
            AppError::bad_request("Password must be at most 128 characters")
        }
        InviteError::TermsNotAccepted => {
            AppError::bad_request("You must accept the Terms & Conditions")
        }
        InviteError::GroupUnavailable => {
            AppError::conflict("This invitation is no longer available; request a new invitation")
        }
        InviteError::AccountExists => {
            AppError::conflict("An account with this email already exists")
        }
        InviteError::EmailDelivery(message) => {
            AppError::bad_gateway(format!("Failed to send invite email: {}", message))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::map_invite_error;
    use crate::{handlers::AppError, services::invite_service::InviteError};

    #[test]
    fn maps_invite_errors_to_existing_http_contract() {
        let cases = [
            (
                InviteError::WorkflowInactive,
                400,
                "Invite workflow is not active",
            ),
            (
                InviteError::IdentifierUnavailable,
                409,
                "Invitation identifier is unavailable",
            ),
            (
                InviteError::InviteUnavailable,
                410,
                "Invite link has expired or already been used",
            ),
            (
                InviteError::EmailMismatch,
                400,
                "Email does not match the invited address",
            ),
            (
                InviteError::PasswordTooShort,
                400,
                "Password must be at least 8 characters",
            ),
            (
                InviteError::PasswordTooLong,
                400,
                "Password must be at most 128 characters",
            ),
            (
                InviteError::TermsNotAccepted,
                400,
                "You must accept the Terms & Conditions",
            ),
            (
                InviteError::GroupUnavailable,
                409,
                "This invitation is no longer available; request a new invitation",
            ),
            (
                InviteError::AccountExists,
                409,
                "An account with this email already exists",
            ),
            (
                InviteError::EmailDelivery("smtp down".to_string()),
                502,
                "Failed to send invite email: smtp down",
            ),
        ];

        for (error, expected_status, expected_message) in cases {
            let (status, message) = match map_invite_error(error) {
                AppError::BadRequest(message) => (400, message),
                AppError::Conflict(message) => (409, message),
                AppError::Gone(message) => (410, message),
                AppError::BadGateway(message) => (502, message),
                other => panic!("unexpected error mapping: {other:?}"),
            };
            assert_eq!(status, expected_status);
            assert_eq!(message, expected_message);
        }
    }
}
