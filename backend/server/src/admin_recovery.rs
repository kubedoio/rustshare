use anyhow::{Context, Result};
use rustshare_auth::PasswordHasher;
use rustshare_server::config::transport::TransportPolicy;
use rustshare_storage::MetadataStore;
use sqlx::postgres::PgPoolOptions;
use std::io::{IsTerminal, Read};

const MAX_PASSWORD_BYTES: usize = 1024;

pub async fn run() -> Result<()> {
    let mut args = std::env::args().skip(2);
    if args.next().is_some() {
        anyhow::bail!("usage: rustshare-server admin-recover-sole-enabled < password-file");
    }
    if std::io::stdin().is_terminal() {
        anyhow::bail!("password must be supplied through stdin, not typed into a terminal");
    }

    let mut password = Vec::new();
    std::io::stdin()
        .take((MAX_PASSWORD_BYTES + 2) as u64)
        .read_to_end(&mut password)
        .context("read password from stdin")?;
    let password = parse_password(password)?;

    tokio_rustls::rustls::crypto::aws_lc_rs::default_provider()
        .install_default()
        .ok();
    let database_url = std::env::var("DATABASE_URL").context("DATABASE_URL is required")?;
    let mut policy = TransportPolicy::from_env();
    let options = policy.database_options("DATABASE_URL", &database_url)?;
    policy.warn_if_opted_out();
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
        .context("connect to RustShare database")?;
    let password_hash = PasswordHasher::hash(&password).context("hash administrator password")?;
    MetadataStore::new(pool.clone())
        .recover_sole_enabled_admin_password_hash(&password_hash)
        .await?;
    pool.close().await;
    println!("Administrator password changed; existing JWTs, sessions, and device tokens were invalidated.");
    Ok(())
}

fn parse_password(mut password: Vec<u8>) -> Result<String> {
    while matches!(password.last(), Some(b'\n' | b'\r')) {
        password.pop();
    }
    if password.is_empty()
        || password.len() > MAX_PASSWORD_BYTES
        || password.contains(&0)
        || password.contains(&b'\n')
        || password.contains(&b'\r')
    {
        anyhow::bail!("password input must contain 1 to 1024 bytes on one line");
    }
    String::from_utf8(password).context("password input must be UTF-8")
}

#[cfg(test)]
mod tests {
    use super::parse_password;

    #[test]
    fn password_parser_accepts_one_line_and_rejects_empty_or_multiline_input() {
        let password = std::process::id().to_string();
        assert_eq!(
            parse_password(format!("{password}\r\n").into_bytes()).unwrap(),
            password
        );
        assert!(parse_password(Vec::new()).is_err());
        assert!(parse_password(format!("{password}\n{password}\n").into_bytes()).is_err());
        assert!(
            parse_password(std::iter::repeat_n(password.as_bytes()[0], 1025).collect()).is_err()
        );
    }
}
