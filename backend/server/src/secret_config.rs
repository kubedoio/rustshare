use rustshare_crypto::secret_policy::{violations, SecretPolicy, SecretViolation};
use std::collections::HashMap;
use std::ffi::OsString;

pub const SERVER_TOKENS: &[&str] = &[
    "JWT_SECRET",
    "RUSTSHARE_CHAT_WEBHOOK_SECRET",
    "RUSTSHARE_SCIM_BEARER_TOKEN",
    "METRICS_API_TOKEN",
    "RUSTSHARE_MEMORY_WORKER_SECRET",
    "RUSTSHARE_CHAT_BRIDGE_SECRET_KEY",
    "AWS_SECRET_ACCESS_KEY",
    "AWS_SESSION_TOKEN",
    "OIDC_CLIENT_SECRET",
    "OIDC_MOBILE_CLIENT_SECRET",
    "RUSTSHARE_CALENDAR_GOOGLE_CLIENT_SECRET",
    "RUSTSHARE_CALENDAR_MICROSOFT_CLIENT_SECRET",
    "ELEMBRA_LLM_API_KEY",
];

pub(crate) fn noncanonical_secret_name_errors(
    keys: impl IntoIterator<Item = OsString>,
    names: &[&str],
) -> Vec<String> {
    let mut errors = Vec::new();
    for key in keys.into_iter().filter_map(|key| key.into_string().ok()) {
        for &name in names {
            let file_name = format!("{name}_FILE");
            for canonical in [name, file_name.as_str()] {
                if key.eq_ignore_ascii_case(canonical) && key != canonical {
                    errors.push(format!(
                        "{canonical}: environment variable name must use uppercase spelling"
                    ));
                }
            }
        }
    }
    errors
}

/// Validate the external worker credential before its first database connection.
pub fn validate_memory_worker_secret() -> Result<zeroize::Zeroizing<String>, String> {
    let value = rustshare_crypto::read_secret("RUSTSHARE_MEMORY_WORKER_SECRET")
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "RUSTSHARE_MEMORY_WORKER_SECRET: missing".to_string())?;
    let mut inputs: Vec<(&'static str, SecretPolicy, zeroize::Zeroizing<String>)> = vec![(
        "RUSTSHARE_MEMORY_WORKER_SECRET",
        SecretPolicy::Token,
        zeroize::Zeroizing::new(value.trim().to_owned()),
    )];
    for &name in SERVER_TOKENS {
        if name == "RUSTSHARE_MEMORY_WORKER_SECRET" {
            continue;
        }
        if let Some(configured) = rustshare_crypto::read_secret(name)
            .map_err(|error| error.to_string())?
            .filter(|value| !value.trim().is_empty())
        {
            inputs.push((
                name,
                SecretPolicy::Token,
                zeroize::Zeroizing::new(configured.trim().to_owned()),
            ));
        }
    }
    if let Some(key) = rustshare_crypto::read_secret("RUSTSHARE_SECRET_ENCRYPTION_KEY")
        .map_err(|error| error.to_string())?
        .filter(|key| !key.trim().is_empty())
    {
        inputs.push((
            "RUSTSHARE_SECRET_ENCRYPTION_KEY",
            SecretPolicy::Key,
            zeroize::Zeroizing::new(key.trim().to_owned()),
        ));
    }
    let refs: Vec<_> = inputs
        .iter()
        .map(|(name, policy, value)| (*name, *policy, value.as_str()))
        .collect();
    validate_worker_secret(&value, &refs).map_err(str::to_owned)?;
    Ok(value)
}

fn validate_worker_secret(
    value: &str,
    refs: &[(&'static str, SecretPolicy, &str)],
) -> Result<(), &'static str> {
    if let Some((_, reason)) = violations(refs)
        .into_iter()
        .find(|(name, _)| *name == "RUSTSHARE_MEMORY_WORKER_SECRET")
    {
        return Err(match reason {
            SecretViolation::TooShort => "RUSTSHARE_MEMORY_WORKER_SECRET: too short",
            SecretViolation::InvalidKey => "RUSTSHARE_MEMORY_WORKER_SECRET: invalid key",
            SecretViolation::Placeholder => "RUSTSHARE_MEMORY_WORKER_SECRET: placeholder",
            SecretViolation::LowEntropy => "RUSTSHARE_MEMORY_WORKER_SECRET: low entropy",
            SecretViolation::Reused => "RUSTSHARE_MEMORY_WORKER_SECRET: reused",
        });
    }
    SecretPolicy::Token
        .validate(value)
        .map_err(|reason| match reason {
            SecretViolation::TooShort => "RUSTSHARE_MEMORY_WORKER_SECRET: too short",
            SecretViolation::InvalidKey => "RUSTSHARE_MEMORY_WORKER_SECRET: invalid key",
            SecretViolation::Placeholder => "RUSTSHARE_MEMORY_WORKER_SECRET: placeholder",
            SecretViolation::LowEntropy => "RUSTSHARE_MEMORY_WORKER_SECRET: low entropy",
            SecretViolation::Reused => "RUSTSHARE_MEMORY_WORKER_SECRET: reused",
        })
}

/// Validate configured machine credentials without including their contents in errors.
pub fn validate_machine_secrets() -> Vec<String> {
    let secret_names: Vec<_> = SERVER_TOKENS
        .iter()
        .copied()
        .chain(std::iter::once("RUSTSHARE_SECRET_ENCRYPTION_KEY"))
        .collect();
    let mut values = HashMap::new();
    let mut errors = Vec::new();
    for name in secret_names {
        match rustshare_crypto::read_secret(name) {
            Ok(Some(value)) => {
                values.insert(name, value);
            }
            Ok(None) => {}
            Err(error) => errors.push(error.to_string()),
        }
    }
    for name in [
        "RUSTSHARE_MEMORY_EXECUTION_MODE",
        "RUSTSHARE_CHAT_AUTHORITY",
    ] {
        if let Ok(value) = std::env::var(name) {
            values.insert(name, zeroize::Zeroizing::new(value));
        }
    }
    errors.extend(validate_machine_secrets_from(|name| {
        values.get(name).map(|value| value.as_str())
    }));
    errors
}

pub(super) fn validate_machine_secrets_from<'a>(
    mut get: impl FnMut(&str) -> Option<&'a str>,
) -> Vec<String> {
    let mut errors = Vec::new();
    let mut required_secrets = vec![
        "JWT_SECRET",
        "RUSTSHARE_SECRET_ENCRYPTION_KEY",
        "RUSTSHARE_CHAT_WEBHOOK_SECRET",
    ];
    if get("RUSTSHARE_MEMORY_EXECUTION_MODE") == Some("external") {
        required_secrets.push("RUSTSHARE_MEMORY_WORKER_SECRET");
    }
    for required in required_secrets {
        if get(required).is_none_or(|value| value.trim().is_empty()) {
            errors.push(format!("{required}: missing"));
        }
    }
    let tokens: Vec<_> = SERVER_TOKENS
        .iter()
        .map(|&name| (name, get(name)))
        .collect();
    let encryption_key = get("RUSTSHARE_SECRET_ENCRYPTION_KEY");
    let chat_authority = get("RUSTSHARE_CHAT_AUTHORITY");
    errors.extend(validate_machine_secret_values(
        &tokens,
        encryption_key,
        chat_authority,
    ));
    errors
}

pub(super) fn validate_object_store_credentials_from<'a>(
    mut get: impl FnMut(&str) -> Option<&'a str>,
) -> Vec<String> {
    let access_key_id = get("AWS_ACCESS_KEY_ID");
    let secret_access_key = get("AWS_SECRET_ACCESS_KEY");
    let session_token = get("AWS_SESSION_TOKEN");
    let mut errors = Vec::new();
    for (name, value) in [
        ("AWS_ACCESS_KEY_ID", access_key_id),
        ("AWS_SECRET_ACCESS_KEY", secret_access_key),
        ("AWS_SESSION_TOKEN", session_token),
    ] {
        if value.is_some_and(|value| value.trim().is_empty()) {
            errors.push(format!("{name}: must not be blank"));
        }
    }
    let has_access_key_id = access_key_id.is_some_and(|value| !value.trim().is_empty());
    let has_secret_access_key = secret_access_key.is_some_and(|value| !value.trim().is_empty());
    let has_session_token = session_token.is_some_and(|value| !value.trim().is_empty());
    if has_access_key_id && secret_access_key.is_none() {
        errors.push("AWS_SECRET_ACCESS_KEY: required with AWS_ACCESS_KEY_ID".to_owned());
    }
    if has_secret_access_key && access_key_id.is_none() {
        errors.push("AWS_ACCESS_KEY_ID: required with AWS_SECRET_ACCESS_KEY".to_owned());
    }
    if has_session_token && (!has_access_key_id || !has_secret_access_key) {
        errors.push(
            "AWS_SESSION_TOKEN: requires AWS_ACCESS_KEY_ID and AWS_SECRET_ACCESS_KEY".to_owned(),
        );
    }
    errors
}

fn validate_machine_secret_values(
    tokens: &[(&'static str, Option<&str>)],
    encryption_key: Option<&str>,
    chat_authority: Option<&str>,
) -> Vec<String> {
    let mut inputs: Vec<(&'static str, SecretPolicy, &str)> = SERVER_TOKENS
        .iter()
        .filter_map(|&name| {
            let value = tokens.iter().find(|entry| entry.0 == name)?.1?.trim();
            if value.is_empty()
                || (name == "RUSTSHARE_CHAT_BRIDGE_SECRET_KEY" && chat_authority != Some("buzz"))
            {
                return None;
            }
            Some((name, SecretPolicy::Token, value))
        })
        .collect();
    if let Some(key) = encryption_key.map(str::trim).filter(|key| !key.is_empty()) {
        inputs.push(("RUSTSHARE_SECRET_ENCRYPTION_KEY", SecretPolicy::Key, key));
    }
    validate_configured_secrets(&inputs)
}

fn validate_configured_secrets(inputs: &[(&'static str, SecretPolicy, &str)]) -> Vec<String> {
    violations(inputs)
        .into_iter()
        .map(|(name, reason)| format!("{name}: {}", describe(reason)))
        .collect()
}

fn describe(reason: SecretViolation) -> &'static str {
    match reason {
        SecretViolation::TooShort => "must contain at least 32 characters",
        SecretViolation::InvalidKey => "must be a nonuniform base64-encoded 32-byte key",
        SecretViolation::Placeholder => "uses a reserved placeholder",
        SecretViolation::LowEntropy => "does not meet the entropy screen",
        SecretViolation::Reused => "duplicates another configured machine secret",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_case_variant_worker_secret_aliases() {
        let names = ["RUSTSHARE_MEMORY_WORKER_SECRET"];
        let errors = noncanonical_secret_name_errors(
            [
                OsString::from("RUSTSHARE_MEMORY_WORKER_SECRET"),
                OsString::from("rustshare_memory_worker_secret_file"),
            ],
            &names,
        );
        assert_eq!(
            errors,
            ["RUSTSHARE_MEMORY_WORKER_SECRET_FILE: environment variable name must use uppercase spelling"]
        );
    }

    #[test]
    fn configured_validation_does_not_render_values() {
        let name = "SECRET_CONFIG_TEST_RANDOM_VALUE";
        std::env::set_var(name, "sensitive-test-value");
        let value = std::env::var(name).unwrap();
        let error = vec![(name, SecretPolicy::Token, value.as_str())]
            .into_iter()
            .flat_map(|x| violations(&[x]))
            .map(|(n, r)| format!("{n}: {}", describe(r)))
            .collect::<Vec<_>>()
            .join(" ");
        std::env::remove_var(name);
        assert!(error.contains(name));
        assert!(!error.contains(&value));
    }

    #[test]
    fn object_store_credentials_require_a_complete_nonblank_pair() {
        use std::collections::HashMap;

        let validate = |values: &HashMap<&str, &str>| {
            validate_object_store_credentials_from(|name| values.get(name).copied())
        };
        assert!(validate(&HashMap::new()).is_empty());
        assert_eq!(
            validate(&HashMap::from([("AWS_ACCESS_KEY_ID", "access")])),
            vec!["AWS_SECRET_ACCESS_KEY: required with AWS_ACCESS_KEY_ID".to_owned()]
        );
        assert_eq!(
            validate(&HashMap::from([("AWS_ACCESS_KEY_ID", " ")])),
            vec!["AWS_ACCESS_KEY_ID: must not be blank".to_owned()]
        );
        assert_eq!(
            validate(&HashMap::from([("AWS_SECRET_ACCESS_KEY", "secret")])),
            vec!["AWS_ACCESS_KEY_ID: required with AWS_SECRET_ACCESS_KEY".to_owned()]
        );
        assert_eq!(
            validate(&HashMap::from([
                ("AWS_ACCESS_KEY_ID", "access"),
                ("AWS_SECRET_ACCESS_KEY", "\t"),
            ])),
            vec!["AWS_SECRET_ACCESS_KEY: must not be blank".to_owned()]
        );
        assert_eq!(
            validate(&HashMap::from([("AWS_SESSION_TOKEN", "session")])),
            vec![
                "AWS_SESSION_TOKEN: requires AWS_ACCESS_KEY_ID and AWS_SECRET_ACCESS_KEY"
                    .to_owned()
            ]
        );
        assert_eq!(
            validate(&HashMap::from([
                ("AWS_ACCESS_KEY_ID", "access"),
                ("AWS_SESSION_TOKEN", "session"),
            ])),
            vec![
                "AWS_SECRET_ACCESS_KEY: required with AWS_ACCESS_KEY_ID".to_owned(),
                "AWS_SESSION_TOKEN: requires AWS_ACCESS_KEY_ID and AWS_SECRET_ACCESS_KEY"
                    .to_owned(),
            ]
        );
        assert_eq!(
            validate(&HashMap::from([
                ("AWS_SECRET_ACCESS_KEY", "secret"),
                ("AWS_SESSION_TOKEN", "session"),
            ])),
            vec![
                "AWS_ACCESS_KEY_ID: required with AWS_SECRET_ACCESS_KEY".to_owned(),
                "AWS_SESSION_TOKEN: requires AWS_ACCESS_KEY_ID and AWS_SECRET_ACCESS_KEY"
                    .to_owned(),
            ]
        );
        assert!(validate(&HashMap::from([
            ("AWS_ACCESS_KEY_ID", "access"),
            ("AWS_SECRET_ACCESS_KEY", "secret"),
            ("AWS_SESSION_TOKEN", "session"),
        ]))
        .is_empty());
    }

    #[test]
    fn external_worker_rejects_reused_server_token() {
        let token = "0123456789abcdef0123456789abcdef";
        let inputs = [
            ("JWT_SECRET", SecretPolicy::Token, token),
            ("RUSTSHARE_MEMORY_WORKER_SECRET", SecretPolicy::Token, token),
        ];
        let result = validate_worker_secret(token, &inputs);
        assert_eq!(result, Err("RUSTSHARE_MEMORY_WORKER_SECRET: reused"));
    }

    #[test]
    fn rustfs_alias_does_not_hide_aws_reuse_with_server_tokens() {
        use base64::Engine as _;
        use std::collections::HashMap;

        let token = "0123456789abcdef0123456789abcdef";
        let mut key_bytes = [1u8; 32];
        key_bytes[31] = 2;
        let key = base64::engine::general_purpose::STANDARD.encode(key_bytes);
        let values = HashMap::from([
            ("JWT_SECRET", token.to_owned()),
            ("AWS_SECRET_ACCESS_KEY", token.to_owned()),
            ("RUSTFS_ROOT_PASSWORD", token.to_owned()),
            ("RUSTSHARE_SECRET_ENCRYPTION_KEY", key),
            (
                "RUSTSHARE_CHAT_WEBHOOK_SECRET",
                "fedcba9876543210fedcba9876543210".to_owned(),
            ),
        ]);
        let errors = validate_machine_secrets_from(|name| values.get(name).map(String::as_str));
        assert!(
            errors.contains(&"JWT_SECRET: duplicates another configured machine secret".to_owned())
        );
        assert!(errors.contains(
            &"AWS_SECRET_ACCESS_KEY: duplicates another configured machine secret".to_owned()
        ));
    }
}
