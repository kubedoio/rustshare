use chrono::{Duration, Utc};
use jsonwebtoken::{decode, encode, DecodingKey, EncodingKey, Header, Validation};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Error)]
pub enum JwtError {
    #[error("Failed to encode token: {0}")]
    EncodeError(String),

    #[error("Failed to decode token: {0}")]
    DecodeError(String),

    #[error("Token expired")]
    TokenExpired,
}

/// JWT claims
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Claims {
    pub sub: String, // Subject (user ID)
    pub email: String,
    pub tenant_id: Uuid,
    pub exp: i64, // Expiration time
    pub iat: i64, // Issued at
    #[serde(default)]
    pub credential_version: i64,
    pub iss: String, // Issuer
    pub aud: String, // Audience
}

/// JWT token manager
pub struct JwtManager {
    secret: String,
    issuer: String,
    audience: String,
    expiry_hours: i64,
}

impl JwtManager {
    /// Create a new JWT manager with the given secret, issuer, audience, and expiry.
    ///
    /// The parameters can be any type that converts into a String,
    /// such as `&str` or `String`.
    pub fn new(
        secret: impl Into<String>,
        issuer: impl Into<String>,
        audience: impl Into<String>,
        expiry_hours: i64,
    ) -> Self {
        Self {
            secret: secret.into(),
            issuer: issuer.into(),
            audience: audience.into(),
            expiry_hours,
        }
    }

    /// Generate a JWT token for a user.
    ///
    /// The email parameter accepts any string type (`&str` or `String`)
    /// to avoid unnecessary allocations.
    pub fn generate(
        &self,
        user_id: Uuid,
        email: impl AsRef<str>,
        tenant_id: Uuid,
    ) -> Result<String, JwtError> {
        self.generate_with_credential_version(user_id, email, tenant_id, 0)
    }

    /// Generate a user JWT tied to the account's current credential generation.
    pub fn generate_with_credential_version(
        &self,
        user_id: Uuid,
        email: impl AsRef<str>,
        tenant_id: Uuid,
        credential_version: i64,
    ) -> Result<String, JwtError> {
        let now = Utc::now();
        let expiration = now + Duration::hours(self.expiry_hours);
        let email = email.as_ref();

        let claims = Claims {
            sub: user_id.to_string(),
            email: email.to_string(),
            tenant_id,
            exp: expiration.timestamp(),
            iat: now.timestamp(),
            credential_version,
            iss: self.issuer.clone(),
            aud: self.audience.clone(),
        };

        let key = EncodingKey::from_secret(self.secret.as_bytes())
            .map_err(|e| JwtError::EncodeError(e.to_string()))?;
        encode(&Header::default(), &claims, &key).map_err(|e| JwtError::EncodeError(e.to_string()))
    }

    /// Validate and decode a JWT token
    pub fn validate(&self, token: &str) -> Result<Claims, JwtError> {
        let mut validation = Validation::default();
        validation.set_issuer(&[&self.issuer]);
        validation.set_audience(&[&self.audience]);

        let key = DecodingKey::from_secret(self.secret.as_bytes())
            .map_err(|e| JwtError::DecodeError(e.to_string()))?;
        let token_data = decode::<Claims>(token, &key, &validation)
            .map_err(|e| JwtError::DecodeError(e.to_string()))?;

        Ok(token_data.claims)
    }

    /// Encode custom claims to JWT
    pub fn encode_custom_claims<T: Serialize>(&self, claims: &T) -> Result<String, JwtError> {
        let key = EncodingKey::from_secret(self.secret.as_bytes())
            .map_err(|e| JwtError::EncodeError(e.to_string()))?;
        encode(&Header::default(), claims, &key).map_err(|e| JwtError::EncodeError(e.to_string()))
    }

    /// Decode custom claims from JWT
    pub fn decode_custom<T: for<'de> Deserialize<'de>>(&self, token: &str) -> Result<T, JwtError> {
        let key = DecodingKey::from_secret(self.secret.as_bytes())
            .map_err(|e| JwtError::DecodeError(e.to_string()))?;
        let token_data = decode::<T>(token, &key, &Validation::default())
            .map_err(|e| JwtError::DecodeError(e.to_string()))?;

        Ok(token_data.claims)
    }
}

impl rustshare_core::services::JwtOps for JwtManager {
    fn encode_custom_claims<T: serde::Serialize>(&self, claims: &T) -> Result<String, String> {
        self.encode_custom_claims(claims).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_generate_and_validate_token() {
        let secret = "test_secret_key_at_least_32_chars_long_for_security";
        let manager = JwtManager::new(secret.to_string(), "rustshare", "rustshare-api", 24);

        let user_id = Uuid::new_v4();
        let tenant_id = Uuid::new_v4();
        let email = "test@example.com".to_string();

        let token = manager.generate(user_id, email.clone(), tenant_id).unwrap();
        let claims = manager.validate(&token).unwrap();

        assert_eq!(claims.sub, user_id.to_string());
        assert_eq!(claims.email, email);
        assert_eq!(claims.tenant_id, tenant_id);
        assert_eq!(claims.iss, "rustshare");
        assert_eq!(claims.aud, "rustshare-api");
    }

    #[test]
    fn test_invalid_token_fails_validation() {
        let secret = "test_secret_key_at_least_32_chars_long_for_security";
        let manager = JwtManager::new(secret.to_string(), "rustshare", "rustshare-api", 24);

        let result = manager.validate("invalid.token.here");
        assert!(result.is_err());
    }

    #[test]
    fn test_empty_hmac_secret_is_rejected() {
        let manager = JwtManager::new("", "rustshare", "rustshare-api", 24);

        assert!(matches!(
            manager.generate(Uuid::new_v4(), "test@example.com", Uuid::new_v4()),
            Err(JwtError::EncodeError(_))
        ));
    }

    #[test]
    fn test_claim_identity_fields_reject_non_string_types() {
        let secret = "test_secret_key_at_least_32_chars_long_for_security";
        let manager = JwtManager::new(secret, "rustshare", "rustshare-api", 24);
        for field in ["sub", "iss", "aud"] {
            let claims = serde_json::json!({
                "sub": "user-1",
                "iss": "rustshare",
                "aud": "rustshare-api",
                "exp": 4_102_444_800_i64,
                "iat": 1_700_000_000_i64,
                "email": "test@example.com",
                "tenant_id": Uuid::new_v4(),
                (field): ["wrong", "type"]
            });
            let token = encode(
                &Header::default(),
                &claims,
                &EncodingKey::from_secret(secret.as_bytes()).unwrap(),
            )
            .unwrap();
            assert!(
                manager.validate(&token).is_err(),
                "{field} must be a string"
            );
        }
    }

    #[test]
    fn test_unknown_critical_extension_is_rejected() {
        let secret = "test_secret_key_at_least_32_chars_long_for_security";
        let manager = JwtManager::new(secret, "rustshare", "rustshare-api", 24);
        let now = Utc::now();
        let claims = Claims {
            sub: Uuid::new_v4().to_string(),
            email: "test@example.com".to_string(),
            tenant_id: Uuid::new_v4(),
            exp: (now + Duration::hours(1)).timestamp(),
            iat: now.timestamp(),
            credential_version: 0,
            iss: "rustshare".to_string(),
            aud: "rustshare-api".to_string(),
        };
        let key = EncodingKey::from_secret(secret.as_bytes()).unwrap();
        let valid_token = encode(&Header::default(), &claims, &key).unwrap();
        assert!(manager.validate(&valid_token).is_ok());

        let header = Header {
            crit: Some(vec!["unsupported".to_string()]),
            ..Header::default()
        };
        let token = encode(&header, &claims, &key).unwrap();
        assert!(manager.validate(&token).is_err());
    }

    #[test]
    fn test_invalid_issuer_fails() {
        let secret = "test_secret_key_at_least_32_chars_long_for_security";
        let manager = JwtManager::new(secret.to_string(), "rustshare", "rustshare-api", 24);

        let user_id = Uuid::new_v4();
        let tenant_id = Uuid::new_v4();
        let email = "test@example.com";

        let token = manager.generate(user_id, email, tenant_id).unwrap();

        let wrong_manager =
            JwtManager::new(secret.to_string(), "wrong-issuer", "rustshare-api", 24);
        let result = wrong_manager.validate(&token);
        assert!(result.is_err());
    }

    #[test]
    fn test_invalid_audience_fails() {
        let secret = "test_secret_key_at_least_32_chars_long_for_security";
        let manager = JwtManager::new(secret.to_string(), "rustshare", "rustshare-api", 24);

        let user_id = Uuid::new_v4();
        let tenant_id = Uuid::new_v4();
        let email = "test@example.com";

        let token = manager.generate(user_id, email, tenant_id).unwrap();

        let wrong_manager = JwtManager::new(secret.to_string(), "rustshare", "wrong-audience", 24);
        let result = wrong_manager.validate(&token);
        assert!(result.is_err());
    }

    #[test]
    fn test_encode_decode_custom_claims() {
        use crate::session::ShareSessionClaims;
        use rustshare_core::domain::SharePermissions;

        let manager = JwtManager::new("test_secret".to_string(), "rustshare", "rustshare-api", 24);
        let share_id = uuid::Uuid::new_v4();
        let file_id = uuid::Uuid::new_v4();

        let tenant_id = uuid::Uuid::new_v4();
        let claims = ShareSessionClaims::new(
            share_id,
            Some(file_id),
            None,
            SharePermissions::View,
            tenant_id,
            3600,
        );

        let token = manager.encode_custom_claims(&claims).unwrap();
        let decoded: ShareSessionClaims = manager.decode_custom(&token).unwrap();

        assert_eq!(decoded.share_id, share_id);
        assert_eq!(decoded.file_id, Some(file_id));
    }
}
