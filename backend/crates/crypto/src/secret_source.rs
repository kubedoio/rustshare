#[cfg(not(unix))]
use std::fs::File;
use std::{env, io::Read, path::PathBuf};

use thiserror::Error;
use zeroize::Zeroizing;

#[derive(Debug, Error)]
pub enum SecretSourceError {
    #[error("set either {name} or {name}_FILE, not both")]
    BothSet { name: String },
    #[error("{name} contains a non-Unicode value")]
    InvalidEnvironmentValue { name: String },
    #[error("{name}: environment variable name must use uppercase spelling")]
    NonCanonicalName { name: String },
    #[error("cannot access secret {name} from file {path}")]
    FileAccess { name: String, path: PathBuf },
    #[error("secret {name} file {path} is not a regular file")]
    NotRegularFile { name: String, path: PathBuf },
    #[error("secret {name} file {path} is empty")]
    EmptyFile { name: String, path: PathBuf },
}

/// Resolve `NAME` or `NAME_FILE`, returning the secret in zeroizing memory.
pub fn read_secret(name: &str) -> Result<Option<Zeroizing<String>>, SecretSourceError> {
    let file_name = format!("{name}_FILE");
    for (key, _) in env::vars_os() {
        if let Some(key) = key.to_str() {
            for canonical in [name, file_name.as_str()] {
                if key.eq_ignore_ascii_case(canonical) && key != canonical {
                    return Err(SecretSourceError::NonCanonicalName {
                        name: canonical.to_owned(),
                    });
                }
            }
        }
    }
    resolve_secret_sources(name, env::var_os(name), env::var_os(&file_name))
}

/// Resolve already-collected environment values without mutating process state.
pub fn resolve_secret_sources(
    name: &str,
    value: Option<std::ffi::OsString>,
    file_path: Option<std::ffi::OsString>,
) -> Result<Option<Zeroizing<String>>, SecretSourceError> {
    match (value, file_path) {
        (Some(_), Some(_)) => Err(SecretSourceError::BothSet {
            name: name.to_owned(),
        }),
        (Some(value), None) => value
            .into_string()
            .map(|value| Some(Zeroizing::new(value)))
            .map_err(|_| SecretSourceError::InvalidEnvironmentValue {
                name: name.to_owned(),
            }),
        (None, Some(path)) => read_secret_file(name, PathBuf::from(path)).map(Some),
        (None, None) => Ok(None),
    }
}

fn read_secret_file(name: &str, path: PathBuf) -> Result<Zeroizing<String>, SecretSourceError> {
    #[cfg(unix)]
    let mut file = {
        use std::os::unix::fs::OpenOptionsExt;
        std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(&path)
    }
    .map_err(|_| SecretSourceError::FileAccess {
        name: name.to_owned(),
        path: path.clone(),
    })?;
    #[cfg(not(unix))]
    let mut file = File::open(&path).map_err(|_| SecretSourceError::FileAccess {
        name: name.to_owned(),
        path: path.clone(),
    })?;
    let metadata = file.metadata().map_err(|_| SecretSourceError::FileAccess {
        name: name.to_owned(),
        path: path.clone(),
    })?;
    if !metadata.is_file() {
        return Err(SecretSourceError::NotRegularFile {
            name: name.to_owned(),
            path,
        });
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if has_unsafe_secret_permissions(metadata.mode()) {
            eprintln!(
                "warning: secret file {} is accessible to its group or other users",
                path.display()
            );
        }
    }

    let mut secret = Zeroizing::new(String::new());
    file.read_to_string(&mut secret)
        .map_err(|_| SecretSourceError::FileAccess {
            name: name.to_owned(),
            path: path.clone(),
        })?;
    let trim_len = if secret.ends_with("\r\n") {
        2
    } else if secret.ends_with('\n') {
        1
    } else {
        0
    };
    let length = secret.len() - trim_len;
    secret.truncate(length);
    if secret.trim().is_empty() {
        return Err(SecretSourceError::EmptyFile {
            name: name.to_owned(),
            path,
        });
    }
    Ok(secret)
}

#[cfg(unix)]
fn has_unsafe_secret_permissions(mode: u32) -> bool {
    mode & 0o066 != 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static ENV_LOCK: Mutex<()> = Mutex::new(());

    struct RestoreEnv {
        name: String,
        file_name: String,
        value: Option<std::ffi::OsString>,
        file: Option<std::ffi::OsString>,
    }

    impl Drop for RestoreEnv {
        fn drop(&mut self) {
            match self.value.take() {
                Some(value) => env::set_var(&self.name, value),
                None => env::remove_var(&self.name),
            }
            match self.file.take() {
                Some(file) => env::set_var(&self.file_name, file),
                None => env::remove_var(&self.file_name),
            }
        }
    }

    fn with_env<T>(
        name: &str,
        value: Option<&str>,
        file: Option<&str>,
        f: impl FnOnce() -> T,
    ) -> T {
        let _guard = ENV_LOCK.lock().unwrap();
        let file_name = format!("{name}_FILE");
        let _restore = RestoreEnv {
            name: name.to_owned(),
            file_name: file_name.clone(),
            value: env::var_os(name),
            file: env::var_os(&file_name),
        };
        match value {
            Some(v) => env::set_var(name, v),
            None => env::remove_var(name),
        }
        match file {
            Some(v) => env::set_var(&file_name, v),
            None => env::remove_var(&file_name),
        }
        f()
    }

    #[test]
    fn resolves_environment_file_both_and_neither() {
        with_env(
            "RUSTSHARE_SECRET_SOURCE_TEST",
            Some("env secret"),
            None,
            || {
                assert_eq!(
                    read_secret("RUSTSHARE_SECRET_SOURCE_TEST")
                        .unwrap()
                        .as_deref()
                        .map(String::as_str),
                    Some("env secret")
                );
            },
        );
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), "file secret").unwrap();
        with_env(
            "RUSTSHARE_SECRET_SOURCE_TEST",
            None,
            Some(file.path().to_str().unwrap()),
            || {
                assert_eq!(
                    read_secret("RUSTSHARE_SECRET_SOURCE_TEST")
                        .unwrap()
                        .as_deref()
                        .map(String::as_str),
                    Some("file secret")
                );
            },
        );
        with_env(
            "RUSTSHARE_SECRET_SOURCE_TEST",
            Some("do not disclose"),
            Some("/ignored"),
            || {
                let error = read_secret("RUSTSHARE_SECRET_SOURCE_TEST")
                    .unwrap_err()
                    .to_string();
                assert!(error.contains("RUSTSHARE_SECRET_SOURCE_TEST"));
                assert!(!error.contains("do not disclose"));
            },
        );
        with_env("RUSTSHARE_SECRET_SOURCE_TEST", None, None, || {
            assert!(read_secret("RUSTSHARE_SECRET_SOURCE_TEST")
                .unwrap()
                .is_none());
        });
    }

    #[test]
    fn empty_environment_value_conflicts_with_file_source() {
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), "from-file").unwrap();
        assert_eq!(
            resolve_secret_sources("TEST", Some("".into()), Some(file.path().into()))
                .unwrap_err()
                .to_string(),
            "set either TEST or TEST_FILE, not both"
        );
    }

    #[test]
    fn rejects_case_variant_file_variable_names() {
        let _guard = ENV_LOCK.lock().unwrap();
        let name = "RUSTSHARE_SECRET_SOURCE_TEST";
        let alias = "rustshare_secret_source_test_file";
        let previous = env::var_os(alias);
        env::set_var(alias, "/ignored");
        let error = read_secret(name).unwrap_err().to_string();
        match previous {
            Some(value) => env::set_var(alias, value),
            None => env::remove_var(alias),
        }
        assert!(error.contains("RUSTSHARE_SECRET_SOURCE_TEST_FILE"));
        assert!(!error.contains("/ignored"));
    }

    #[cfg(unix)]
    #[test]
    fn warns_for_group_or_world_writable_secret_permissions() {
        assert!(!has_unsafe_secret_permissions(0o600));
        assert!(has_unsafe_secret_permissions(0o620));
        assert!(has_unsafe_secret_permissions(0o606));
    }

    #[test]
    fn removes_at_most_one_terminal_newline_and_preserves_other_whitespace() {
        for (contents, expected) in [
            (" x \n", " x "),
            ("x\r\n", "x"),
            ("x\n\n", "x\n"),
            ("x\r", "x\r"),
        ] {
            let file = tempfile::NamedTempFile::new().unwrap();
            std::fs::write(file.path(), contents).unwrap();
            assert_eq!(
                &*read_secret_file("TEST", file.path().into()).unwrap(),
                expected
            );
        }
    }

    #[test]
    fn rejects_directories_and_redacts_file_contents_from_errors() {
        let directory = tempfile::tempdir().unwrap();
        assert!(matches!(
            read_secret_file("TEST", directory.path().into()),
            Err(SecretSourceError::NotRegularFile { .. })
        ));
        let path = directory.path().join("secret");
        std::fs::write(&path, [0xff]).unwrap();
        let error = read_secret_file("TEST", path.clone())
            .unwrap_err()
            .to_string();
        assert!(error.contains("TEST"));
        assert!(error.contains(path.to_str().unwrap()));
        assert!(!error.contains("255"));
        assert!(matches!(
            read_secret_file("TEST", directory.path().join("missing")),
            Err(SecretSourceError::FileAccess { .. })
        ));
    }

    #[test]
    fn rejects_empty_files_and_fifos_without_blocking() {
        let directory = tempfile::tempdir().unwrap();
        let empty = directory.path().join("empty");
        std::fs::write(&empty, " \r\n").unwrap();
        assert!(matches!(
            read_secret_file("TEST", empty),
            Err(SecretSourceError::EmptyFile { .. })
        ));

        #[cfg(unix)]
        {
            use std::{ffi::CString, os::unix::ffi::OsStrExt};
            let fifo = directory.path().join("fifo");
            let path = CString::new(fifo.as_os_str().as_bytes()).unwrap();
            assert_eq!(unsafe { libc::mkfifo(path.as_ptr(), 0o600) }, 0);
            assert!(matches!(
                read_secret_file("TEST", fifo),
                Err(SecretSourceError::NotRegularFile { .. })
            ));
        }
    }
}
