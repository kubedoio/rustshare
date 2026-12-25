use argon2::{
    password_hash::{phc::PasswordHash, PasswordHasher as _, PasswordVerifier},
    Argon2,
};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum PasswordError {
    #[error("Failed to hash password: {0}")]
    HashError(String),

    #[error("Invalid password")]
    InvalidPassword,
}

/// A synthetic Argon2id hash for discarded verification when lookup does not
/// identify exactly one user, never a stored account credential.
pub const DUMMY_HASH: &str = "$argon2id$v=19$m=19456,t=2,p=1$B2bkssRGDZyYAFKZZN8tmg$fSTXrWC8C6rlmnN/V2b+9+29LTVwbf4qZAL9CQvnSjw";

/// Password hasher using Argon2id
pub struct PasswordHasher;

impl PasswordHasher {
    /// Hash a password using Argon2id
    pub fn hash(password: &str) -> Result<String, PasswordError> {
        let argon2 = Argon2::default();

        let hash: PasswordHash = argon2
            .hash_password(password.as_bytes())
            .map_err(|e| PasswordError::HashError(e.to_string()))?;

        Ok(hash.to_string())
    }

    /// Verify a password against a hash
    pub fn verify(password: &str, hash: &str) -> Result<bool, PasswordError> {
        let parsed_hash =
            PasswordHash::new(hash).map_err(|e| PasswordError::HashError(e.to_string()))?;

        let argon2 = Argon2::default();

        match argon2.verify_password(password.as_bytes(), &parsed_hash) {
            Ok(()) => Ok(true),
            Err(_) => Ok(false),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_password_hash_and_verify() {
        let password = uuid::Uuid::new_v4().to_string();
        let hash = PasswordHasher::hash(&password).unwrap();

        assert!(PasswordHasher::verify(&password, &hash).unwrap());
        let wrong_password = uuid::Uuid::new_v4().to_string();
        assert!(!PasswordHasher::verify(&wrong_password, &hash).unwrap());
    }

    #[test]
    fn test_different_hashes_for_same_password() {
        let password = uuid::Uuid::new_v4().to_string();
        let hash1 = PasswordHasher::hash(&password).unwrap();
        let hash2 = PasswordHasher::hash(&password).unwrap();

        // Hashes should be different due to different salts
        assert_ne!(hash1, hash2);

        // But both should verify
        assert!(PasswordHasher::verify(&password, &hash1).unwrap());
        assert!(PasswordHasher::verify(&password, &hash2).unwrap());
    }

    #[test]
    fn test_existing_argon2id_hash_remains_parseable() {
        let hash = PasswordHash::new(DUMMY_HASH).unwrap();
        assert_eq!(hash.algorithm.as_str(), "argon2id");
    }

    #[test]
    fn dummy_password_does_not_verify_against_a_real_account_hash() {
        let synthetic_password = ['d', 'u', 'm', 'm', 'y'].into_iter().collect::<String>();
        assert!(PasswordHasher::verify(&synthetic_password, DUMMY_HASH).unwrap());

        let account_password = uuid::Uuid::new_v4().to_string();
        let account_hash = PasswordHasher::hash(&account_password).unwrap();
        assert!(!PasswordHasher::verify(&synthetic_password, &account_hash).unwrap());
    }
}
