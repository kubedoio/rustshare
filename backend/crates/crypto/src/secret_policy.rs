//! Startup validation of machine-generated secrets. Diagnostics never retain input values.

use base64::{engine::general_purpose::STANDARD, Engine};
use zeroize::Zeroizing;

const PLACEHOLDERS: &[&str] = &[
    "change-me",
    "changeme",
    "change-this-secret",
    "dev-secret",
    "ci-pilot-secret",
    "rustfsadmin",
    "buzz_dev",
];

#[derive(Clone, Copy)]
pub enum SecretPolicy {
    Token,
    Key,
}

#[derive(Debug, PartialEq, Eq)]
pub enum SecretViolation {
    TooShort,
    InvalidKey,
    Placeholder,
    LowEntropy,
    Reused,
}

impl SecretPolicy {
    pub fn validate(self, value: &str) -> Result<(), SecretViolation> {
        let value = value.trim();
        if value.chars().count() < 32 {
            return Err(SecretViolation::TooShort);
        }
        if PLACEHOLDERS.iter().any(|prefix| {
            value
                .get(..prefix.len())
                .is_some_and(|s| s.eq_ignore_ascii_case(prefix))
        }) {
            return Err(SecretViolation::Placeholder);
        }
        if matches!(self, Self::Key) {
            let bytes = Zeroizing::new(
                STANDARD
                    .decode(value)
                    .map_err(|_| SecretViolation::InvalidKey)?,
            );
            if bytes.len() != 32 || bytes.iter().all(|b| *b == bytes[0]) {
                return Err(SecretViolation::InvalidKey);
            }
        }
        let mut counts = [0usize; 256];
        let mut classes = [false; 4];
        for byte in value.bytes() {
            counts[byte as usize] += 1;
            classes[match byte {
                b'a'..=b'z' => 0,
                b'A'..=b'Z' => 1,
                b'0'..=b'9' => 2,
                _ => 3,
            }] = true;
        }
        // This is a screening heuristic, not a guarantee of random generation.
        let bits: f64 = counts
            .into_iter()
            .filter(|&n| n > 0)
            .map(|n| {
                let n = n as f64;
                n * (value.len() as f64 / n).log2()
            })
            .sum();
        if classes.into_iter().filter(|present| *present).count() < 3 && bits < 128.0 {
            return Err(SecretViolation::LowEntropy);
        }
        Ok(())
    }
}

/// Report every affected variable, including the first use of a duplicated secret.
pub fn violations(
    inputs: &[(&'static str, SecretPolicy, &str)],
) -> Vec<(&'static str, SecretViolation)> {
    inputs
        .iter()
        .filter_map(|&(name, policy, value)| {
            if let Err(reason) = policy.validate(value) {
                return Some((name, reason));
            }
            inputs
                .iter()
                .any(|&(other, _, candidate)| name != other && candidate.trim() == value.trim())
                .then_some((name, SecretViolation::Reused))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{engine::general_purpose::STANDARD, Engine};

    #[test]
    fn enforces_token_floor_and_rejects_repetition() {
        let token = "0123456789abcdef0123456789abcdef";
        assert!(SecretPolicy::Token.validate(token).is_ok());
        assert_eq!(
            SecretPolicy::Token.validate(&token[1..]),
            Err(SecretViolation::TooShort)
        );
        for value in ["a".repeat(64), "ab".repeat(20), "   ".repeat(20)] {
            assert!(SecretPolicy::Token.validate(&value).is_err());
        }
        for prefix in PLACEHOLDERS {
            assert_eq!(
                SecretPolicy::Token.validate(&format!("{}{token}", prefix.to_uppercase())),
                Err(SecretViolation::Placeholder)
            );
        }
    }

    #[test]
    fn validates_decoded_keys() {
        for value in [
            "!".repeat(44),
            STANDARD.encode([1; 31]),
            STANDARD.encode([1; 33]),
            STANDARD.encode([5; 32]),
        ] {
            assert!(SecretPolicy::Key.validate(&value).is_err());
        }
        let bytes: Vec<u8> = (0..32).collect();
        assert!(SecretPolicy::Key.validate(&STANDARD.encode(bytes)).is_ok());
    }

    #[test]
    fn reports_both_reused_names_without_values() {
        let value = "0123456789abcdef0123456789abcdef";
        let errors = violations(&[
            ("JWT_SECRET", SecretPolicy::Token, value),
            ("METRICS_API_TOKEN", SecretPolicy::Token, value),
            ("THIRD", SecretPolicy::Token, ""),
        ]);
        assert_eq!(
            errors,
            [
                ("JWT_SECRET", SecretViolation::Reused),
                ("METRICS_API_TOKEN", SecretViolation::Reused),
                ("THIRD", SecretViolation::TooShort)
            ]
        );
        assert!(!format!("{errors:?}").contains(value));
    }
}
