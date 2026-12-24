#!/usr/bin/env python3
"""Keep concrete transports/renderers and process config out of rustshare-core."""

import argparse
import re
import sys
import tomllib
from pathlib import Path


FORBIDDEN = ("mailparse", "reqwest", "lettre", "image", "sqlx")

SQLX_FREE_DOMAINS = (
    "backend/crates/core/src/domain/thumbnail.rs",
    "backend/crates/core/src/domain/device_token.rs",
    "backend/crates/core/src/domain/mail_account.rs",
    "backend/crates/core/src/domain/mail_link.rs",
    "backend/crates/core/src/domain/mail_message.rs",
    "backend/crates/core/src/domain/calendar.rs",
    "backend/crates/core/src/domain/vault.rs",
    "backend/crates/core/src/domain/notification.rs",
    "backend/crates/core/src/domain/share.rs",
    "backend/crates/core/src/domain/tenant_config.rs",
    "backend/crates/core/src/domain/user.rs",
)


def normalized_package_name(name: str) -> str:
    return name.strip().lower().replace("_", "-")


def package_name_matches(candidate: object, forbidden: str) -> bool:
    if not isinstance(candidate, str):
        return False
    normalized = normalized_package_name(candidate)
    forbidden_name = normalized_package_name(forbidden)
    if forbidden_name == "sqlx":
        return normalized == "sqlx" or normalized.startswith("sqlx-")
    return normalized == forbidden_name


def import_pattern(name: str) -> re.Pattern[str]:
    identifier = (
        r"sqlx(?:_[A-Za-z0-9_]+)?" if name == "sqlx" else re.escape(name)
    )
    return re.compile(
        rf"\b(?:{identifier})\s*::|\buse\b[^;]*\b(?:{identifier})\b|"
        rf"\bextern\s+crate\s+(?:r#)?(?:{identifier})\b",
    )


def has_dependency(value: object, workspace_dependencies: dict, package_name: str) -> bool:
    if not isinstance(value, dict):
        return False
    for key, dependency in value.items():
        if key in {"dependencies", "dev-dependencies", "build-dependencies"} and isinstance(
            dependency, dict
        ):
            for name, config in dependency.items():
                resolved = config
                if isinstance(config, dict) and config.get("workspace"):
                    resolved = workspace_dependencies.get(name, config)
                if package_name_matches(name, package_name):
                    return True
                if isinstance(resolved, dict) and package_name_matches(
                    resolved.get("package"), package_name
                ):
                    return True
        if has_dependency(dependency, workspace_dependencies, package_name):
            return True
    return False


def reads_process_configuration(source: str) -> bool:
    read = r"var(?:_os)?"
    if re.search(rf"\b(?:std\s*::\s*)?env\s*::\s*{read}\s*\(", source):
        return True

    env_aliases = re.findall(r"\buse\s+std\s*::\s*env\s+as\s+(\w+)\s*;", source)
    env_aliases.extend(
        alias or "env"
        for imports in re.findall(r"\buse\s+std\s*::\s*env\s*::\s*\{([^}]+)\}", source)
        for alias in re.findall(r"\bself(?:\s+as\s+(\w+))?\b", imports)
    )
    imported_functions = re.findall(
        rf"\buse\s+std\s*::\s*env\s*::\s*({read})(?:\s+as\s+(\w+))?\s*;",
        source,
    )
    imported_functions.extend(
        (name, alias)
        for imports in re.findall(r"\buse\s+std\s*::\s*env\s*::\s*\{([^}]+)\}", source)
        for name, alias in re.findall(rf"\b({read})(?:\s+as\s+(\w+))?\b", imports)
    )
    if any(re.search(rf"\b{alias}\s*::\s*{read}\s*\(", source) for alias in env_aliases):
        return True
    return any(
        re.search(rf"\b{alias or imported_name}\s*\(", source)
        for imported_name, alias in imported_functions
    )


def violations(
    manifest: str, sources: dict[str, str], workspace_manifest: str = ""
) -> list[str]:
    errors = []
    sqlx_handled: set[str] = set()
    workspace = tomllib.loads(workspace_manifest).get("workspace", {})
    workspace_dependencies = workspace.get("dependencies", {})
    parsed_manifest = tomllib.loads(manifest)
    for package_name in FORBIDDEN:
        if has_dependency(parsed_manifest, workspace_dependencies, package_name):
            errors.append(f"rustshare-core/Cargo.toml declares {package_name}")
        if package_name == "sqlx":
            # SQLx imports are reported below after the more specific checks so
            # existing policy errors are not duplicated.
            continue
        pattern = import_pattern(package_name)
        errors.extend(
            f"{name} imports {package_name}"
            for name, source in sources.items()
            if pattern.search(source)
        )
    errors.extend(
        f"{name} reads process configuration"
        for name, source in sources.items()
        if reads_process_configuration(source)
    )
    folder_service = next(
        (
            source
            for name, source in sources.items()
            if name.replace("\\", "/").endswith("backend/crates/core/src/services/folder_service.rs")
        ),
        "",
    )
    folder_service_name = next(
        (
            name
            for name in sources
            if name.replace("\\", "/").endswith(
                "backend/crates/core/src/services/folder_service.rs"
            )
        ),
        None,
    )
    if re.search(r"\bsqlx\s*::\s*Error\b|\bidx_folders_unique_name\b", folder_service):
        errors.append("FolderService contains SQLx-specific duplicate-name handling")
        if folder_service_name is not None:
            sqlx_handled.add(folder_service_name)
    share_service = next(
        (
            source
            for name, source in sources.items()
            if name.replace("\\", "/").endswith(
                "backend/crates/core/src/services/share_service.rs"
            )
        ),
        "",
    )
    share_service_name = next(
        (
            name
            for name in sources
            if name.replace("\\", "/").endswith(
                "backend/crates/core/src/services/share_service.rs"
            )
        ),
        None,
    )
    notification_repo = re.search(
        r"\bpub trait ShareNotificationRepo\b[\s\S]*?}", share_service
    )
    if notification_repo and re.search(r"\bsqlx\s*::\s*Error\b", notification_repo.group()):
        errors.append("ShareNotificationRepo exposes a SQLx-specific error")
        if share_service_name is not None:
            sqlx_handled.add(share_service_name)
    scim_v2_service = next(
        (
            source
            for name, source in sources.items()
            if name.replace("\\", "/").endswith(
                "backend/crates/core/src/services/scim_v2_service.rs"
            )
        ),
        "",
    )
    scim_v2_service_name = next(
        (
            name
            for name in sources
            if name.replace("\\", "/").endswith(
                "backend/crates/core/src/services/scim_v2_service.rs"
            )
        ),
        None,
    )
    for record_name in ("ScimV2GroupRecord", "ScimV2UserRecord"):
        record = re.search(
            rf"#\[derive\(([^]]*)\)\]\s*pub struct {record_name}\b",
            scim_v2_service,
        )
        if record and re.search(r"\bsqlx\s*::\s*FromRow\b", record.group(1)):
            errors.append(f"{record_name} derives the SQLx row decoder in Core")
            if scim_v2_service_name is not None:
                sqlx_handled.add(scim_v2_service_name)
    thumbnail_service = next(
        (
            source
            for name, source in sources.items()
            if name.replace("\\", "/").endswith(
                "backend/crates/core/src/services/thumbnail_service.rs"
            )
        ),
        "",
    )
    thumbnail_service_name = next(
        (
            name
            for name in sources
            if name.replace("\\", "/").endswith(
                "backend/crates/core/src/services/thumbnail_service.rs"
            )
        ),
        None,
    )
    if re.search(r"\bsqlx\s*::|\bPgPool\b", thumbnail_service):
        errors.append("ThumbnailService contains SQLx persistence")
        if thumbnail_service_name is not None:
            sqlx_handled.add(thumbnail_service_name)
    for name, source in sources.items():
        path = name.replace("\\", "/")
        if path.endswith(SQLX_FREE_DOMAINS) and import_pattern("sqlx").search(source):
            errors.append(f"{path} depends on SQLx")
            sqlx_handled.add(name)
    if re.search(
        r"\buse\b[^;]*\bsqlx\b|\bextern\s+crate\s+(?:r#)?sqlx\b|"
        r"\bsqlx\s*::\s*Error\b|\b23505\b",
        scim_v2_service,
    ):
        errors.append("ScimV2 Core contract exposes SQLx errors")
        if scim_v2_service_name is not None:
            sqlx_handled.add(scim_v2_service_name)
    scim_service = next(
        (
            source
            for name, source in sources.items()
            if name.replace("\\", "/").endswith(
                "backend/crates/core/src/services/scim_service.rs"
            )
        ),
        "",
    )
    if re.search(
        r"\buse\b[^;]*\bsqlx\b|\bextern\s+crate\s+(?:r#)?sqlx\b|"
        r"\bsqlx\s*::\s*Error\b|\b23505\b",
        scim_service,
    ):
        errors.append("SCIM Core contract exposes SQLx errors")
        scim_service_name = next(
            (
                name
                for name in sources
                if name.replace("\\", "/").endswith(
                    "backend/crates/core/src/services/scim_service.rs"
                )
            ),
            None,
        )
        if scim_service_name is not None:
            sqlx_handled.add(scim_service_name)
    sqlx_import = import_pattern("sqlx")
    errors.extend(
        f"{name} imports sqlx"
        for name, source in sources.items()
        if name not in sqlx_handled and sqlx_import.search(source)
    )
    return errors


def check(root: Path) -> list[str]:
    core = root / "backend/crates/core"
    manifest = (core / "Cargo.toml").read_text()
    sources = {
        str(path.relative_to(root)): path.read_text()
        for path in core.rglob("*.rs")
        if "target" not in path.parts
    }
    return violations(manifest, sources, (root / "Cargo.toml").read_text())


def self_test() -> None:
    assert violations('[dependencies]\nchrono = "1"\n', {"src/lib.rs": "use chrono::Utc;"}) == []
    for package_name in FORBIDDEN:
        assert violations(
            f'[dependencies]\n{package_name} = "1"\n',
            {"src/lib.rs": "use chrono::Utc;"},
        ) == [f"rustshare-core/Cargo.toml declares {package_name}"]
        for source in (
            f"use {package_name}::parse;",
            f"pub(crate) use {package_name} as parser;",
            f"use {{{package_name} as parser}};",
            f"use{{{package_name} as parser}};",
            f"pub extern crate {package_name} as parser;",
        ):
            assert violations(
                '[dependencies]\nchrono = "1"\n', {"src/lib.rs": source}
            ) == [f"src/lib.rs imports {package_name}"], source
    for table in (
        "dependencies",
        "dev-dependencies",
        "build-dependencies",
        "target.'cfg(unix)'.dependencies",
    ):
        assert violations(
            f"[{table}]\nparser.workspace = true\n",
            {"src/lib.rs": "use parser::parse_mail;"},
            '[workspace.dependencies]\nparser = { package = "mailparse", version = "0.17" }\n',
        ) == ["rustshare-core/Cargo.toml declares mailparse"], table
    assert violations(
        "[dependencies]\nclock.workspace = true\n",
        {"src/lib.rs": "use clock::Utc;"},
        '[workspace.dependencies]\nclock = { package = "chrono", version = "0.4" }\n'
        'parser = { package = "mailparse", version = "0.17" }\n',
    ) == []
    for dependency in (
        'sqlx = "0.8"',
        'sqlx-core = "0.8"',
        'sqlx_core = "0.8"',
        'sqlx-postgres = "0.8"',
        'db = { package = "sqlx", version = "0.8" }',
        'db = { package = "sqlx-core", version = "0.8" }',
        'db = { package = "sqlx_postgres", version = "0.8" }',
    ):
        assert violations(
            f"[dependencies]\n{dependency}\n",
            {"src/lib.rs": "use chrono::Utc;"},
        ) == ["rustshare-core/Cargo.toml declares sqlx"], dependency
    assert violations(
        "[dependencies]\ndb.workspace = true\n",
        {"src/lib.rs": "use chrono::Utc;"},
        '[workspace.dependencies]\ndb = { package = "sqlx_postgres", version = "0.8" }\n',
    ) == ["rustshare-core/Cargo.toml declares sqlx"]
    for source in (
        "let _ = sqlx::query!(\"SELECT 1\");",
        "use sqlx::PgPool;",
        "let _ = sqlx_core::query!(\"SELECT 1\");",
        "use sqlx_core::FromRow;",
        "use ::sqlx_postgres::PgPool;",
        "pub extern crate sqlx_macros as parser;",
        "use {sqlx_core as parser};",
    ):
        assert violations(
            '[dependencies]\nchrono = "1"\n', {"src/lib.rs": source}
        ) == ["src/lib.rs imports sqlx"], source
    folder_service = "backend/crates/core/src/services/folder_service.rs"
    assert violations(
        '[dependencies]\nchrono = "1"\n',
        {folder_service: "FolderMetadataError::DuplicateName"},
    ) == []
    for source in (
        "sqlx::Error::Database(error)",
        'database_error.constraint() == Some("idx_folders_unique_name")',
    ):
        assert violations('[dependencies]\nchrono = "1"\n', {folder_service: source}) == [
            "FolderService contains SQLx-specific duplicate-name handling"
        ], source
    notification_repo = "backend/crates/core/src/services/share_service.rs"
    assert violations(
        '[dependencies]\nchrono = "1"\n',
        {
            notification_repo: (
                "pub trait ShareNotificationRepo { "
                "async fn was_notified(&self) -> anyhow::Result<bool>; }"
            )
        },
    ) == []
    assert violations(
        '[dependencies]\nchrono = "1"\n',
        {
            notification_repo: (
                "pub trait ShareNotificationRepo { "
                "async fn was_notified(&self) -> Result<bool, sqlx::Error>; }"
            )
        },
    ) == ["ShareNotificationRepo exposes a SQLx-specific error"]
    scim_v2_service = "backend/crates/core/src/services/scim_v2_service.rs"
    for record_name in ("ScimV2GroupRecord", "ScimV2UserRecord"):
        assert violations(
            '[dependencies]\nchrono = "1"\n',
            {
                scim_v2_service: (
                    f"#[derive(Debug, Clone)] pub struct {record_name} {{ field: String }}"
                )
            },
        ) == []
        assert violations(
            '[dependencies]\nchrono = "1"\n',
            {
                scim_v2_service: (
                    "#[derive(Debug, Clone, sqlx::FromRow)] "
                    f"pub struct {record_name} {{ field: String }}"
                )
            },
        ) == [f"{record_name} derives the SQLx row decoder in Core"]
    thumbnail_service = "backend/crates/core/src/services/thumbnail_service.rs"
    assert violations(
        '[dependencies]\nchrono = "1"\n',
        {thumbnail_service: "pub struct ThumbnailService { repository: Arc<dyn ThumbnailRepository> }"},
    ) == []
    assert violations(
        '[dependencies]\nchrono = "1"\n',
        {thumbnail_service: "pub struct ThumbnailService { db: sqlx::PgPool }"},
    ) == ["ThumbnailService contains SQLx persistence"]
    for domain in (
        "thumbnail",
        "device_token",
        "mail_account",
        "mail_link",
        "mail_message",
        "calendar",
        "vault",
        "notification",
        "share",
        "tenant_config",
        "user",
    ):
        path = f"backend/crates/core/src/domain/{domain}.rs"
        assert violations("", {path: "#[derive(Debug, Clone)] pub struct Record;"}) == []
        for source in (
            "#[derive(Debug, sqlx::FromRow)] pub struct Record;",
            "use sqlx::FromRow; #[derive(FromRow)] pub struct Record;",
            "use sqlx as db; #[derive(db::FromRow)] pub struct Record;",
            "#[derive(Debug, sqlx_core::FromRow)] pub struct Record;",
            "use sqlx_postgres::FromRow; #[derive(FromRow)] pub struct Record;",
        ):
            assert violations("", {path: source}) == [f"{path} depends on SQLx"], source
    scim_v2_service = "backend/crates/core/src/services/scim_v2_service.rs"
    assert violations(
        '[dependencies]\nchrono = "1"\n',
        {
            scim_v2_service: (
                "pub trait ScimV2Repository { async fn list_users() "
                "-> Result<Vec<User>, ScimV2RepositoryError>; }"
            )
        },
    ) == []
    assert violations(
        '[dependencies]\nchrono = "1"\n',
        {
            scim_v2_service: (
                "pub trait ScimV2Repository { async fn list_users() "
                "-> Result<Vec<User>, sqlx::Error>; }"
            )
        },
    ) == ["ScimV2 Core contract exposes SQLx errors"]
    assert violations(
        '[dependencies]\nchrono = "1"\n',
        {scim_v2_service: "use sqlx as db; type DatabaseError = db::Error;"},
    ) == ["ScimV2 Core contract exposes SQLx errors"]
    scim_service = "backend/crates/core/src/services/scim_service.rs"
    assert violations(
        '[dependencies]\nchrono = "1"\n',
        {scim_service: "pub trait ScimRepository { async fn find() -> Result<User, ScimRepositoryError>; }"},
    ) == []
    for source in (
        "pub trait ScimRepository { async fn find() -> Result<User, sqlx::Error>; }",
        "use sqlx as db; type DatabaseError = db::Error;",
        'let unique_violation = error.code() == Some("23505");',
    ):
        assert violations(
            '[dependencies]\nchrono = "1"\n', {scim_service: source}
        ) == ["SCIM Core contract exposes SQLx errors"], source
    for source in (
        'std::env::var("RUSTSHARE_SETTING")',
        'use std::env; env::var_os("RUSTSHARE_SETTING")',
        'use std::env as process_env; process_env::var("RUSTSHARE_SETTING")',
        'use std::env::{self as process_env}; process_env::var("RUSTSHARE_SETTING")',
        'use std::env::var as read_setting; read_setting("RUSTSHARE_SETTING")',
        'use std::env::var_os; var_os("RUSTSHARE_SETTING")',
        'use std::env::{var as read_setting, var_os}; read_setting("RUSTSHARE_SETTING")',
    ):
        assert violations(
            '[dependencies]\nchrono = "1"\n', {"src/lib.rs": source}
        ) == ["src/lib.rs reads process configuration"], source


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()

    if args.self_test:
        self_test()
        print("Core boundary positive and negative fixtures passed")

    errors = check(args.root)
    if errors:
        print("\n".join(errors), file=sys.stderr)
        return 1
    print("rustshare-core boundary checks passed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
