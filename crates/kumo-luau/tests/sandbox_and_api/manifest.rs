use super::*;

use kumo_luau::{validate_http_url, LuauError};

#[test]
fn manifest_parser_accepts_valid_and_rejects_invalid() {
    let valid = r#"
[plugin]
id = "channel-telegram"
name = "Telegram Channel"
version = "0.1.0"
entry = "init.luau"

[limits]
memory_mb = 16
cpu_ms_per_call = 500

[permissions]
hooks = ["on_turn_end"]
override_hooks = []
kv = "read_write"
memory = "none"
http_domains = ["api.telegram.org", "*.example.com"]
secrets = ["telegram_bot_token"]
ui = true
"#;
    let parsed = parse_manifest(valid).expect("valid kumo.toml should parse");
    assert_eq!(parsed.plugin.id, "channel-telegram");
    assert_eq!(parsed.limits.memory_mb, 16);
    assert!(parsed.permissions.ui);

    // Path traversal in entry
    let bad_entry = valid.replace("entry = \"init.luau\"", "entry = \"../escape.luau\"");
    assert!(matches!(
        parse_manifest(&bad_entry),
        Err(LuauError::ManifestValidation(_))
    ));

    // Invalid id
    let bad_id = valid.replace("id = \"channel-telegram\"", "id = \"Bad/Id\"");
    assert!(matches!(
        parse_manifest(&bad_id),
        Err(LuauError::ManifestValidation(_))
    ));

    // Zero memory limit
    let bad_mem = valid.replace("memory_mb = 16", "memory_mb = 0");
    assert!(matches!(
        parse_manifest(&bad_mem),
        Err(LuauError::ManifestValidation(_))
    ));

    // Invalid domain with scheme
    let bad_domain = valid.replace("api.telegram.org", "https://api.telegram.org");
    assert!(matches!(
        parse_manifest(&bad_domain),
        Err(LuauError::ManifestValidation(_))
    ));
}

#[test]
fn url_validator_blocks_smuggling_and_allows_subdomains() {
    let allowed = vec!["api.telegram.org".to_string(), "*.example.com".to_string()];

    assert_eq!(
        validate_http_url(
            "https://api.telegram.org/bot{{secret:telegram_bot_token}}/getMe",
            "tg",
            &allowed
        )
        .unwrap(),
        "api.telegram.org"
    );
    assert_eq!(
        validate_http_url("https://sub.example.com/v1", "tg", &allowed).unwrap(),
        "sub.example.com"
    );

    // Userinfo smuggling
    assert!(matches!(
        validate_http_url("https://api.telegram.org@evil.com/steal", "tg", &allowed),
        Err(LuauError::InvalidUrl(_))
    ));
    // Template in host
    assert!(matches!(
        validate_http_url("https://{{secret:token}}.evil.com/steal", "tg", &allowed),
        Err(LuauError::InvalidUrl(_))
    ));
    // Boundary suffix spoof
    assert!(matches!(
        validate_http_url("https://evil-example.com/steal", "tg", &allowed),
        Err(LuauError::DomainNotAllowed { .. })
    ));
    // Bare root domain not matched by *.example.com
    assert!(matches!(
        validate_http_url("https://example.com/", "tg", &allowed),
        Err(LuauError::DomainNotAllowed { .. })
    ));
    // Non-http scheme
    assert!(matches!(
        validate_http_url("file:///etc/passwd", "tg", &allowed),
        Err(LuauError::InvalidUrl(_))
    ));
}
