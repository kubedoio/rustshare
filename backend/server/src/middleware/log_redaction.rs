use std::borrow::Cow;

const SENSITIVE_PATH_PREFIXES: &[&str] = &[
    "/api/v1/public/share/",
    "/api/v1/public/notes/",
    "/api/v1/invites/",
    "/share/",
];

pub(crate) fn sanitize_log_path(path: &str) -> Cow<'_, str> {
    for prefix in SENSITIVE_PATH_PREFIXES {
        let Some(rest) = path.strip_prefix(prefix) else {
            continue;
        };
        let token_len = rest.find('/').unwrap_or(rest.len());
        if token_len == 0 {
            return Cow::Borrowed(path);
        }
        let mut out = String::with_capacity(prefix.len() + 8 + rest.len() - token_len);
        out.push_str(prefix);
        out.push_str("REDACTED");
        out.push_str(&rest[token_len..]);
        return Cow::Owned(out);
    }
    Cow::Borrowed(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_public_share_token_and_preserves_suffix() {
        let token = "abc.DEF-123_456%2Fxyz";
        let path = format!("/api/v1/public/share/{token}/folder/files/file-1");

        let got = sanitize_log_path(&path);

        assert_eq!(got, "/api/v1/public/share/REDACTED/folder/files/file-1");
        assert!(!got.contains(token));
    }

    #[test]
    fn redacts_public_note_token() {
        let got = sanitize_log_path("/api/v1/public/notes/abc.DEF-123_456%2Fxyz");

        assert_eq!(got, "/api/v1/public/notes/REDACTED");
    }

    #[test]
    fn redacts_invite_token_and_preserves_accept_suffix() {
        let got = sanitize_log_path("/api/v1/invites/abc.DEF-123_456%2Fxyz/accept");

        assert_eq!(got, "/api/v1/invites/REDACTED/accept");
    }

    #[test]
    fn redacts_frontend_share_token() {
        let got = sanitize_log_path("/share/abc.DEF-123_456%2Fxyz");

        assert_eq!(got, "/share/REDACTED");
    }

    #[test]
    fn borrows_paths_without_sensitive_tokens() {
        for path in [
            "/api/v1/files/file-1",
            "/api/v1/public/share",
            "/api/v1/public/share/",
            "/",
        ] {
            let got = sanitize_log_path(path);

            assert_eq!(got, path);
            assert!(matches!(got, Cow::Borrowed(_)));
        }
    }
}
