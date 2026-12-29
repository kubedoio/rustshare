use crate::jwt::RegisteredClaims;
use chrono::Utc;
use rand::{distr::Alphanumeric, RngExt};
use rustshare_core::domain::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const WEB_SESSION_COOKIE_NAME: &str = "rustshare_session";

/// Share session claims for JWT
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShareSessionClaims {
    pub sub: String, // Format: "share:{share_id}"
    pub session_id: uuid::Uuid,
    pub share_id: ShareId,
    pub file_id: Option<FileId>,
    pub folder_id: Option<FolderId>,
    pub permissions: SharePermissions,
    /// Tenant that owns the shared resource. Used to enforce tenant isolation
    /// on public-share session routes.
    pub tenant_id: uuid::Uuid,
    pub upload_only: bool,
    #[serde(flatten)]
    pub registered: RegisteredClaims,
}

impl ShareSessionClaims {
    /// Create new share session claims
    pub fn new(
        share_id: ShareId,
        file_id: Option<FileId>,
        folder_id: Option<FolderId>,
        permissions: SharePermissions,
        tenant_id: uuid::Uuid,
        registered: RegisteredClaims,
    ) -> Self {
        Self {
            sub: format!("share:{}", share_id),
            session_id: uuid::Uuid::new_v4(),
            share_id,
            file_id,
            folder_id,
            permissions,
            tenant_id,
            upload_only: false,
            registered,
        }
    }

    /// Check if claims are expired
    pub fn is_expired(&self) -> bool {
        Utc::now().timestamp() > self.registered.exp
    }
}

pub fn generate_web_session_token() -> String {
    rand::rng()
        .sample_iter(&Alphanumeric)
        .take(48)
        .map(char::from)
        .collect()
}

pub fn hash_web_session_token(token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(token.as_bytes());

    hex::encode(hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{JwtManager, TokenKind};

    #[test]
    fn share_session_expiration_uses_the_signed_timestamp() {
        let manager = JwtManager::new("x".repeat(32), "issuer", "api", 24).unwrap();
        let mut claims = ShareSessionClaims::new(
            uuid::Uuid::new_v4(),
            None,
            Some(uuid::Uuid::new_v4()),
            SharePermissions::View,
            uuid::Uuid::new_v4(),
            manager.registered(TokenKind::ShareSession),
        );
        assert!(!claims.is_expired());
        claims.registered.exp = Utc::now().timestamp() - 1;
        assert!(claims.is_expired());
    }
}
