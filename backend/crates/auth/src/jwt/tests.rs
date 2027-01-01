use super::*;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use rustshare_core::{domain::SharePermissions, services::JwtOps};
use serde_json::{json, Value};

const ROOT: &str = "test_secret_key_at_least_32_chars_long_for_security";
const USER: TokenKind = TokenKind::UserAccess;
const SHARE: TokenKind = TokenKind::ShareSession;

fn manager() -> JwtManager {
    JwtManager::new(ROOT, "rustshare", "api", 24).unwrap()
}

fn fixture(manager: &JwtManager, kind: TokenKind) -> Value {
    let registered = manager.registered(kind);
    match kind {
        USER => json!(Claims {
            sub: Uuid::new_v4().to_string(),
            email: "test@example.com".into(),
            tenant_id: Uuid::new_v4(),
            credential_version: 12,
            registered,
        }),
        SHARE => json!(ShareSessionClaims::new(
            Uuid::new_v4(),
            Some(Uuid::new_v4()),
            None,
            SharePermissions::View,
            Uuid::new_v4(),
            registered,
        )),
    }
}

fn issue(manager: &JwtManager, kind: TokenKind) -> String {
    let value = fixture(manager, kind);
    match kind {
        USER => manager.issue(&serde_json::from_value::<Claims>(value).unwrap()),
        SHARE => manager.issue(&serde_json::from_value::<ShareSessionClaims>(value).unwrap()),
    }
    .unwrap()
}

fn accepts(manager: &JwtManager, kind: TokenKind, token: &str) -> bool {
    match kind {
        USER => manager.verify::<Claims>(token).is_ok(),
        SHARE => manager.verify::<ShareSessionClaims>(token).is_ok(),
    }
}

fn header(kind: TokenKind) -> Header {
    Header {
        typ: Some(kind.typ().into()),
        kid: Some("k1".into()),
        ..Header::new(Algorithm::HS256)
    }
}

fn sign(header: &Header, value: &Value, secret: &[u8]) -> String {
    encode(header, value, &EncodingKey::from_secret(secret).unwrap()).unwrap()
}

fn signed(kind: TokenKind, header: &Header, value: &Value) -> String {
    sign(header, value, manager().key(kind, "k1").unwrap())
}

#[test]
fn user_access_token_rejected_by_share_validator() {
    let manager = manager();
    assert!(!accepts(&manager, SHARE, &issue(&manager, USER)));
}

#[test]
fn share_token_rejected_by_user_validator() {
    let manager = manager();
    assert!(!accepts(&manager, USER, &issue(&manager, SHARE)));
}

#[test]
fn all_kinds_have_distinct_keys_headers_audiences_and_validators() {
    let manager = manager();
    for &source in TokenKind::ALL {
        let token = issue(&manager, source);
        let header = decode_header(&token).unwrap();
        assert_eq!(header.alg, Algorithm::HS256);
        assert_eq!(header.typ.as_deref(), Some(source.typ()));
        assert_eq!(header.kid.as_deref(), Some("k1"));
        for &target in TokenKind::ALL {
            assert_eq!(accepts(&manager, target, &token), source == target);
            if source != target {
                assert_ne!(source.typ(), target.typ());
                assert_ne!(
                    manager.registered(source).aud,
                    manager.registered(target).aud
                );
                assert!(manager.key(source, "k1").unwrap() != manager.key(target, "k1").unwrap());
                let wrong_key = signed(source, &self::header(target), &fixture(&manager, target));
                assert!(!accepts(&manager, target, &wrong_key));
            }
        }
    }
}

#[test]
fn generated_user_claims_preserve_identity_and_credential_version() {
    let manager = manager();
    let user = Uuid::new_v4();
    let tenant = Uuid::new_v4();
    let token = manager
        .generate_with_credential_version(user, "test@example.com", tenant, 7)
        .unwrap();
    let claims = manager.verify::<Claims>(&token).unwrap();
    assert_eq!(claims.sub, user.to_string());
    assert_eq!(claims.email, "test@example.com");
    assert_eq!(claims.tenant_id, tenant);
    assert_eq!(claims.credential_version, 7);
    assert_eq!(claims.registered.iss, "rustshare");
    assert_eq!(claims.registered.aud, "api");
    assert_eq!(claims.registered.exp - claims.registered.iat, 86400);
}

#[test]
fn share_service_issues_one_hour_session_with_all_resource_fields() {
    let manager = manager();
    let mut share = Share::new(
        Uuid::new_v4(),
        "test".into(),
        Uuid::new_v4(),
        SharePermissions::Edit,
        None,
        None,
        Uuid::new_v4(),
    );
    share.upload_only = true;
    let issued_at = Utc::now() - Duration::seconds(5);
    let token = manager.issue_share_session(&share, issued_at).unwrap();
    let claims = manager.verify::<ShareSessionClaims>(&token).unwrap();
    assert_eq!(claims.sub, format!("share:{}", share.id));
    assert_eq!(claims.share_id, share.id);
    assert_eq!(claims.file_id, share.file_id);
    assert_eq!(claims.folder_id, share.folder_id);
    assert_eq!(claims.permissions, share.permissions);
    assert!(claims.upload_only);
    assert!(!claims.session_id.is_nil());
    assert_eq!(claims.tenant_id, share.tenant_id);
    assert_eq!(claims.registered.iat, issued_at.timestamp());
    assert_eq!(claims.registered.exp, issued_at.timestamp() + 3600);
}

#[test]
fn missing_or_wrong_mandatory_claims_rejected_for_every_kind() {
    let manager = manager();
    for &kind in TokenKind::ALL {
        let valid = fixture(&manager, kind);
        let header = header(kind);
        assert!(accepts(&manager, kind, &signed(kind, &header, &valid)));
        for field in ["iss", "aud", "exp", "iat", "token_kind", "sub", "tenant_id"] {
            let mut value = valid.clone();
            value.as_object_mut().unwrap().remove(field);
            assert!(
                !accepts(&manager, kind, &signed(kind, &header, &value)),
                "{kind:?} missing {field}"
            );
            for wrong in [Value::Null, json!(["wrong"]), json!("")] {
                if field == "sub" && wrong == "" {
                    continue;
                }
                value[field] = wrong;
                assert!(
                    !accepts(&manager, kind, &signed(kind, &header, &value)),
                    "{kind:?} invalid {field}"
                );
            }
        }
        let mut wrong_kind = valid.clone();
        for wrong in [
            json!(if kind == USER { SHARE } else { USER }),
            json!({ (valid["token_kind"].as_str().unwrap()): null }),
        ] {
            wrong_kind["token_kind"] = wrong;
            assert!(!accepts(
                &manager,
                kind,
                &signed(kind, &header, &wrong_kind)
            ));
        }
        assert!(!accepts(&manager, kind, "invalid.token.here"));
    }
}

#[test]
fn missing_or_wrong_typ_kid_and_unknown_critical_headers_rejected_for_every_kind() {
    let manager = manager();
    for &kind in TokenKind::ALL {
        let valid = fixture(&manager, kind);
        for bad in [
            Header {
                typ: None,
                ..header(kind)
            },
            Header {
                typ: Some("JWT".into()),
                ..header(kind)
            },
            Header {
                kid: None,
                ..header(kind)
            },
            Header {
                kid: Some("unknown".into()),
                ..header(kind)
            },
            Header {
                crit: Some(vec!["unsupported".into()]),
                ..header(kind)
            },
        ] {
            assert!(!accepts(&manager, kind, &signed(kind, &bad, &valid)));
        }
    }
}

#[test]
fn none_hs512_and_rs256_rejected_for_every_kind() {
    let manager = manager();
    for &kind in TokenKind::ALL {
        let value = fixture(&manager, kind);
        let hs512 = Header {
            alg: Algorithm::HS512,
            ..header(kind)
        };
        assert!(!accepts(&manager, kind, &signed(kind, &hs512, &value)));
        let token = issue(&manager, kind);
        let (_, body) = token.split_once('.').unwrap();
        for alg in ["none", "RS256"] {
            let mut header = json!(header(kind));
            header["alg"] = json!(alg);
            let encoded = URL_SAFE_NO_PAD.encode(header.to_string());
            assert!(!accepts(&manager, kind, &format!("{encoded}.{body}")));
        }
    }
}

fn invalid_times(now: i64, ttl: i64) -> [Value; 9] {
    [
        json!({"iat":now, "exp":now + ttl + 1}),
        json!({"iat":now + 90, "exp":now + 120}),
        json!({"iat":now - 120, "exp":now - 90}),
        json!({"iat":now, "exp":now}),
        json!({"iat":now, "exp":now - 1}),
        json!({"iat":i64::MIN, "exp":i64::MAX}),
        json!({"nbf":now + 90}),
        json!({"nbf":"wrong"}),
        json!({"nbf":null}),
    ]
}

#[test]
fn lifetime_iat_exp_and_nbf_enforced_for_every_kind() {
    let manager = manager();
    for &kind in TokenKind::ALL {
        let valid = fixture(&manager, kind);
        let now = valid["iat"].as_i64().unwrap();
        for times in invalid_times(now, valid["exp"].as_i64().unwrap() - now) {
            let mut value = valid.clone();
            value
                .as_object_mut()
                .unwrap()
                .extend(times.as_object().unwrap().clone());
            assert!(
                !accepts(&manager, kind, &signed(kind, &header(kind), &value)),
                "{kind:?} {times}"
            );
        }
    }
}

#[test]
fn issuance_rejects_mismatched_kind_or_excessive_lifetime() {
    let manager = manager();
    let mut claims: Claims = serde_json::from_value(fixture(&manager, USER)).unwrap();
    claims.registered.exp += 1;
    assert!(manager.issue(&claims).is_err());
    claims.registered = manager.registered(SHARE);
    assert!(manager.issue(&claims).is_err());
}

#[test]
fn rotation_accepts_configured_keys_and_signs_with_active_key_only() {
    let old = manager();
    let rotated =
        JwtManager::with_key_ring(ROOT, "rustshare", "api", 24, "k2", &["k1".into()], None)
            .unwrap();
    let current = JwtManager::with_key_ring(ROOT, "rustshare", "api", 24, "k2", &[], None).unwrap();
    for &kind in TokenKind::ALL {
        let previous = issue(&old, kind);
        assert!(accepts(&rotated, kind, &previous));
        assert!(!accepts(&current, kind, &previous));
        let next = issue(&rotated, kind);
        assert_eq!(decode_header(&next).unwrap().kid.as_deref(), Some("k2"));
        assert!(accepts(&current, kind, &next));
        let old_key = signed(
            kind,
            &decode_header(&next).unwrap(),
            &fixture(&rotated, kind),
        );
        assert!(!accepts(&rotated, kind, &old_key));
    }
}

#[test]
fn short_root_secret_rejected_at_construction() {
    assert!(JwtManager::new("x".repeat(31), "issuer", "api", 24).is_err());
    assert!(JwtManager::new("x".repeat(32), "issuer", "api", 24).is_ok());
}

#[test]
fn invalid_key_ids_and_lifetimes_fail_at_construction() {
    for id in ["", " ", "a,b", "a\nb"] {
        assert!(JwtManager::with_key_ring(ROOT, "issuer", "api", 24, id, &[], None).is_err());
        assert!(
            JwtManager::with_key_ring(ROOT, "issuer", "api", 24, "k1", &[id.into()], None).is_err()
        );
    }
    for hours in [0, -1, i64::MAX] {
        assert!(JwtManager::new(ROOT, "issuer", "api", hours).is_err());
    }
}

#[test]
fn legacy_user_tokens_require_an_open_window_and_full_validation() {
    let now = Utc::now();
    let legacy = |cutoff| {
        JwtManager::with_key_ring(ROOT, "rustshare", "api", 24, "k1", &[], Some(cutoff)).unwrap()
    };
    let mut open = legacy(now + Duration::hours(1));
    let closed = legacy(now - Duration::seconds(1));
    let sign_old = |v: &Value| sign(&Header::default(), v, ROOT.as_bytes());
    let mut valid = fixture(&open, USER);
    valid.as_object_mut().unwrap().remove("token_kind");
    valid.as_object_mut().unwrap().remove("credential_version");
    let token = sign_old(&valid);
    assert_eq!(open.verify::<Claims>(&token).unwrap().credential_version, 0);
    assert!(!accepts(&closed, USER, &token));
    assert!(!accepts(&manager(), USER, &token));
    assert!(!accepts(&open, SHARE, &token));
    assert!(!accepts(&open, USER, &sign_old(&fixture(&open, USER))));
    assert!(!accepts(
        &open,
        USER,
        &sign(&header(USER), &valid, ROOT.as_bytes())
    ));
    assert!(!accepts(
        &open,
        USER,
        &sign(
            &Header::default(),
            &valid,
            b"wrong secret for legacy test key!"
        )
    ));
    for field in ["iss", "aud", "exp", "iat"] {
        let mut value = valid.clone();
        value.as_object_mut().unwrap().remove(field);
        assert!(!accepts(&open, USER, &sign_old(&value)));
        value[field] = json!("wrong");
        assert!(!accepts(&open, USER, &sign_old(&value)));
    }
    for times in invalid_times(now.timestamp(), 86400) {
        let mut value = valid.clone();
        value
            .as_object_mut()
            .unwrap()
            .extend(times.as_object().unwrap().clone());
        assert!(!accepts(&open, USER, &sign_old(&value)));
    }
    let mut old_share = fixture(&open, SHARE);
    for field in ["token_kind", "iss", "aud"] {
        old_share.as_object_mut().unwrap().remove(field);
    }
    for &kind in TokenKind::ALL {
        assert!(!accepts(&open, kind, &sign_old(&old_share)));
    }
    open.legacy.as_mut().unwrap().0 = now;
    assert!(!accepts(&open, USER, &token));
}

#[test]
fn legacy_window_cannot_outlive_the_maximum_token_lifetime() {
    assert!(JwtManager::with_key_ring(
        ROOT,
        "rustshare",
        "api",
        24,
        "k1",
        &[],
        Some(Utc::now() + Duration::hours(25))
    )
    .is_err());
}

#[test]
fn legacy_deadline_uses_the_persisted_deployment_clock() {
    let database_time = Utc::now() + Duration::seconds(2);
    let cutoff = database_time + Duration::hours(24);
    assert!(JwtManager::with_key_ring_at(
        ROOT,
        "rustshare",
        "api",
        24,
        "k1",
        &[],
        crate::JwtLegacyPolicy {
            accepted_until: Some(cutoff),
            deployed_at: database_time,
        },
    )
    .is_ok());
}

#[test]
fn legacy_path_only_accepts_the_previous_user_header_and_claim_shape() {
    let open = JwtManager::with_key_ring(
        ROOT,
        "rustshare",
        "api",
        24,
        "k1",
        &[],
        Some(Utc::now() + Duration::hours(1)),
    )
    .unwrap();
    let mut valid = fixture(&open, USER);
    valid.as_object_mut().unwrap().remove("token_kind");
    for header in [
        Header {
            typ: None,
            ..Header::default()
        },
        Header {
            typ: Some(USER.typ().into()),
            ..Header::default()
        },
        Header {
            kid: Some("unknown".into()),
            ..Header::default()
        },
        Header::new(Algorithm::HS512),
    ] {
        assert!(!accepts(
            &open,
            USER,
            &sign(&header, &valid, ROOT.as_bytes())
        ));
    }
    valid["token_kind"] = Value::Null;
    assert!(!accepts(
        &open,
        USER,
        &sign(&Header::default(), &valid, ROOT.as_bytes())
    ));
}
