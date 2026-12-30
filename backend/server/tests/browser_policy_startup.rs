#[test]
fn browser_settings_from_dotenv_are_validated_before_database_startup() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join(".env"),
        "RUSTSHARE_CSP_REPORT_ONLY=invalid\nFRONTEND_DIST_DIR=.\n",
    )
    .unwrap();
    std::fs::write(dir.path().join("200.html"), "<main></main>").unwrap();
    let launch = || {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_rustshare-server"))
            .env_clear()
            .current_dir(dir.path())
            .output()
            .unwrap();
        assert!(!output.status.success());
        String::from_utf8(output.stderr).unwrap()
    };
    assert!(launch().contains("RUSTSHARE_CSP_REPORT_ONLY"));
    std::fs::write(dir.path().join(".env"), "FRONTEND_DIST_DIR=.\n").unwrap();
    assert!(launch().contains("missing frontend CSP meta"));
}
