use crate::session::ShareSessionClaims;
use chrono::{DateTime, Duration, Utc};
use hkdf::Hkdf;
use jsonwebtoken::{
    decode, decode_header, encode, Algorithm, DecodingKey, EncodingKey, Header, Validation,
};
use rustshare_core::{
    domain::Share,
    services::{JwtOps, SHARE_SESSION_TTL},
};
use serde::{
    de::{DeserializeOwned, IntoDeserializer},
    Deserialize, Deserializer, Serialize,
};
use sha2::Sha256;
use std::collections::HashMap;
use thiserror::Error;
use uuid::Uuid;
use zeroize::Zeroizing;

const ALGORITHM: Algorithm = Algorithm::HS256;
const LEEWAY: i64 = 30;

#[derive(Debug, Error)]
pub enum JwtError {
    #[error("JWT_SECRET must be at least 32 bytes")]
    ShortSecret,
    #[error("invalid JWT configuration")]
    InvalidConfig,
    #[error("invalid JWT key identifier")]
    InvalidKeyId,
    #[error("legacy JWT cutoff exceeds the configured access token lifetime")]
    InvalidCutoff,
    #[error("invalid_token")]
    InvalidToken,
    #[error("failed to issue token")]
    Issue,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct RegisteredClaims {
    pub iss: String,
    pub aud: String,
    pub exp: i64,
    pub iat: i64,
    #[serde(
        default,
        deserialize_with = "present_timestamp",
        skip_serializing_if = "Option::is_none"
    )]
    pub nbf: Option<i64>,
    // Only the old user format omits this field. Explicit null is never valid.
    #[serde(
        default,
        deserialize_with = "present_kind",
        skip_serializing_if = "Option::is_none"
    )]
    pub token_kind: Option<TokenKind>,
}

fn present_kind<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<TokenKind>, D::Error> {
    let kind = String::deserialize(deserializer)?;
    TokenKind::deserialize(kind.into_deserializer()).map(Some)
}

fn present_timestamp<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<i64>, D::Error> {
    i64::deserialize(deserializer).map(Some)
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Claims {
    pub sub: String,
    pub email: String,
    pub tenant_id: Uuid,
    #[serde(default)]
    pub credential_version: i64,
    #[serde(flatten)]
    pub registered: RegisteredClaims,
}

mod sealed {
    pub trait Sealed {}
}

/// Only the claim types registered here may issue or verify tokens.
pub trait TokenKindClaims: sealed::Sealed + Serialize + DeserializeOwned {
    const KIND: TokenKind;
    fn registered(&self) -> &RegisteredClaims;
}

// Keep the verification matrix and key ring exhaustive whenever a kind is added.
macro_rules! token_kinds {
    ($($kind:ident => $claims:ty),+ $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum TokenKind { $($kind),+ }

        impl TokenKind {
            const ALL: &'static [Self] = &[$(Self::$kind),+];
        }

        $(
            impl sealed::Sealed for $claims {}
            impl TokenKindClaims for $claims {
                const KIND: TokenKind = TokenKind::$kind;
                fn registered(&self) -> &RegisteredClaims { &self.registered }
            }
        )+
    };
}

token_kinds! {
    UserAccess => Claims,
    ShareSession => ShareSessionClaims,
}

impl TokenKind {
    pub fn typ(self) -> &'static str {
        match self {
            Self::UserAccess => "rustshare-access+jwt",
            Self::ShareSession => "rustshare-share+jwt",
        }
    }

    fn audience(self, base: &str) -> String {
        match self {
            Self::UserAccess => base.to_owned(),
            Self::ShareSession => format!("{base}:share"),
        }
    }

    fn max_lifetime(self, access_ttl: Duration) -> Duration {
        match self {
            Self::UserAccess => access_ttl,
            Self::ShareSession => SHARE_SESSION_TTL,
        }
    }

    fn hkdf_info(self) -> &'static [u8] {
        match self {
            Self::UserAccess => b"user_access:",
            Self::ShareSession => b"share_session:",
        }
    }
}

pub struct JwtManager {
    keys: HashMap<TokenKind, HashMap<String, Zeroizing<Vec<u8>>>>,
    active_kid: String,
    legacy: Option<(DateTime<Utc>, Zeroizing<String>)>,
    issuer: String,
    audience: String,
    access_ttl: Duration,
}

#[derive(Clone, Copy, Debug)]
pub struct JwtLegacyPolicy {
    pub accepted_until: Option<DateTime<Utc>>,
    pub deployed_at: DateTime<Utc>,
}

impl JwtManager {
    /// Use one active key and reject all legacy tokens.
    pub fn new(
        secret: impl Into<String>,
        issuer: impl Into<String>,
        audience: impl Into<String>,
        expiry_hours: i64,
    ) -> Result<Self, JwtError> {
        Self::with_key_ring(secret, issuer, audience, expiry_hours, "k1", &[], None)
    }

    /// The active key is always accepted. Additional keys are verification-only.
    pub fn with_key_ring(
        secret: impl Into<String>,
        issuer: impl Into<String>,
        audience: impl Into<String>,
        expiry_hours: i64,
        active_kid: &str,
        accepted_kids: &[String],
        legacy_until: Option<DateTime<Utc>>,
    ) -> Result<Self, JwtError> {
        Self::with_key_ring_at(
            secret,
            issuer,
            audience,
            expiry_hours,
            active_kid,
            accepted_kids,
            JwtLegacyPolicy {
                accepted_until: legacy_until,
                deployed_at: Utc::now(),
            },
        )
    }

    /// Validate a persisted cutoff against its database-stored deployment time.
    pub fn with_key_ring_at(
        secret: impl Into<String>,
        issuer: impl Into<String>,
        audience: impl Into<String>,
        expiry_hours: i64,
        active_kid: &str,
        accepted_kids: &[String],
        legacy_policy: JwtLegacyPolicy,
    ) -> Result<Self, JwtError> {
        let secret = Zeroizing::new(secret.into());
        if secret.len() < 32 {
            return Err(JwtError::ShortSecret);
        }
        let issuer = issuer.into();
        let audience = audience.into();
        let access_ttl = Duration::try_hours(expiry_hours).ok_or(JwtError::InvalidConfig)?;
        if expiry_hours <= 0 || issuer.trim().is_empty() || audience.trim().is_empty() {
            return Err(JwtError::InvalidConfig);
        }
        if legacy_policy
            .accepted_until
            .is_some_and(|until| until - legacy_policy.deployed_at > access_ttl)
        {
            return Err(JwtError::InvalidCutoff);
        }

        let hkdf = Hkdf::<Sha256>::new(Some(b"rustshare-jwt-v1"), secret.as_bytes());
        let mut keys = HashMap::new();
        for kid in std::iter::once(active_kid).chain(accepted_kids.iter().map(String::as_str)) {
            if !(1..=64).contains(&kid.len())
                || !kid
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-._".contains(&b))
            {
                return Err(JwtError::InvalidKeyId);
            }
            for &kind in TokenKind::ALL {
                let mut key = Zeroizing::new(vec![0; 32]);
                hkdf.expand_multi_info(&[kind.hkdf_info(), kid.as_bytes()], &mut key)
                    .map_err(|_| JwtError::InvalidConfig)?;
                keys.entry(kind)
                    .or_insert_with(HashMap::new)
                    .insert(kid.to_owned(), key);
            }
        }
        Ok(Self {
            keys,
            active_kid: active_kid.to_owned(),
            legacy: legacy_policy
                .accepted_until
                .filter(|until| *until > Utc::now())
                .map(|until| (until, secret)),
            issuer,
            audience,
            access_ttl,
        })
    }

    fn key(&self, kind: TokenKind, kid: &str) -> Result<&[u8], JwtError> {
        self.keys
            .get(&kind)
            .and_then(|ring| ring.get(kid))
            .map(|key| key.as_slice())
            .ok_or(JwtError::InvalidToken)
    }

    pub fn registered(&self, kind: TokenKind) -> RegisteredClaims {
        self.registered_at(kind, Utc::now())
    }

    fn registered_at(&self, kind: TokenKind, issued_at: DateTime<Utc>) -> RegisteredClaims {
        RegisteredClaims {
            iss: self.issuer.clone(),
            aud: kind.audience(&self.audience),
            iat: issued_at.timestamp(),
            exp: issued_at.timestamp() + kind.max_lifetime(self.access_ttl).num_seconds(),
            nbf: None,
            token_kind: Some(kind),
        }
    }

    pub fn generate(
        &self,
        user_id: Uuid,
        email: impl AsRef<str>,
        tenant_id: Uuid,
    ) -> Result<String, JwtError> {
        self.generate_with_credential_version(user_id, email, tenant_id, 0)
    }

    pub fn generate_with_credential_version(
        &self,
        user_id: Uuid,
        email: impl AsRef<str>,
        tenant_id: Uuid,
        credential_version: i64,
    ) -> Result<String, JwtError> {
        self.issue(&Claims {
            sub: user_id.to_string(),
            email: email.as_ref().to_owned(),
            tenant_id,
            credential_version,
            registered: self.registered(TokenKind::UserAccess),
        })
    }

    fn check_claims<C: TokenKindClaims>(&self, claims: &C, legacy: bool) -> Result<(), JwtError> {
        let claims = claims.registered();
        let now = Utc::now().timestamp();
        let max = C::KIND.max_lifetime(self.access_ttl).num_seconds();
        if claims.token_kind != (!legacy).then_some(C::KIND)
            || claims.iss != self.issuer
            || claims.aud != C::KIND.audience(&self.audience)
            || claims.iat > now + LEEWAY
            || claims.exp < now - LEEWAY
            || claims
                .nbf
                .is_some_and(|nbf| nbf > now + LEEWAY || nbf >= claims.exp)
            || !claims
                .exp
                .checked_sub(claims.iat)
                .is_some_and(|ttl| (1..=max).contains(&ttl))
        {
            return Err(JwtError::InvalidToken);
        }
        Ok(())
    }

    pub fn issue<C: TokenKindClaims>(&self, claims: &C) -> Result<String, JwtError> {
        self.check_claims(claims, false)?;
        let header = Header {
            typ: Some(C::KIND.typ().into()),
            kid: Some(self.active_kid.clone()),
            ..Header::new(ALGORITHM)
        };
        let key = EncodingKey::from_secret(self.key(C::KIND, &self.active_kid)?)
            .map_err(|_| JwtError::Issue)?;
        encode(&header, claims, &key).map_err(|_| JwtError::Issue)
    }

    pub fn verify<C: TokenKindClaims>(&self, token: &str) -> Result<C, JwtError> {
        let header = decode_header(token).map_err(|_| JwtError::InvalidToken)?;
        if header.alg != ALGORITHM {
            return Err(JwtError::InvalidToken);
        }
        // Select exactly one local key before verification. Never retry a failed signature.
        let secret = match (header.kid.as_deref(), header.typ.as_deref()) {
            (Some(kid), Some(typ)) if typ == C::KIND.typ() => self.key(C::KIND, kid)?,
            (None, Some("JWT")) if C::KIND == TokenKind::UserAccess => {
                let (until, secret) = self.legacy.as_ref().ok_or(JwtError::InvalidToken)?;
                if Utc::now() >= *until {
                    return Err(JwtError::InvalidToken);
                }
                secret.as_bytes()
            }
            _ => return Err(JwtError::InvalidToken),
        };
        let key = DecodingKey::from_secret(secret).map_err(|_| JwtError::InvalidToken)?;
        let mut validation = Validation::new(ALGORITHM);
        validation.validate_exp = true;
        validation.validate_nbf = true;
        validation.leeway = LEEWAY as u64;
        validation.set_issuer(&[&self.issuer]);
        validation.set_audience(&[C::KIND.audience(&self.audience)]);
        validation.set_required_spec_claims(&["exp", "iat", "iss", "aud"]);
        let claims = decode::<C>(token, &key, &validation)
            .map_err(|_| JwtError::InvalidToken)?
            .claims;
        let legacy = header.kid.is_none();
        self.check_claims(&claims, legacy)?;
        if legacy {
            metrics::counter!("jwt_legacy_user_acceptances_total").increment(1);
        }
        Ok(claims)
    }
}

impl JwtOps for JwtManager {
    fn issue_share_session(
        &self,
        share: &Share,
        issued_at: DateTime<Utc>,
    ) -> Result<String, String> {
        let mut claims = ShareSessionClaims::new(
            share.id,
            share.file_id,
            share.folder_id,
            share.permissions,
            share.tenant_id,
            self.registered_at(TokenKind::ShareSession, issued_at),
        );
        claims.upload_only = share.upload_only;
        self.issue(&claims).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests;
