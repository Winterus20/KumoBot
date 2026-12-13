//! Encrypted secret vault and idempotent approval gate.

mod approval;
pub mod computer_control;
mod vault;

pub use approval::{
    pattern_matches, policy_candidate, ApprovalDecisionOutcome, ApprovalGate, PolicyEvidence,
    ToolPolicyIdentity,
};
pub use computer_control::{
    classify_form_target, Clearance, ComputerControl, ElementMeta, Observation, Sensitivity,
    TakeoverChange,
};
use thiserror::Error;
pub use vault::Vault;

use kumo_store::StoreError;

/// Errors returned by the security subsystem (`Vault` and `ApprovalGate`).
#[derive(Debug, Error)]
pub enum SecurityError {
    #[error("store error: {0}")]
    Store(#[from] StoreError),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("vault lock poisoned")]
    LockPoisoned,
    #[error("invalid vault format: {0}")]
    InvalidVaultFormat(String),
    #[error("invalid secret key name: {0}")]
    InvalidKeyName(String),
    #[error("cryptographic error: {0}")]
    Crypto(String),
    #[error("secret '{0}' is not in plugin allowed_secrets")]
    SecretNotAllowed(String),
    #[error("secret '{0}' not found in vault")]
    SecretNotFound(String),
    #[error("approval '{0}' not found")]
    ApprovalNotFound(String),
}

pub type SecurityResult<T> = Result<T, SecurityError>;

#[cfg(test)]
mod tests {
    use super::*;
    use kumo_proto::{
        ApprovalDecision, ApprovalKind, ApprovalStatus, DecideApprovalRequest, EventKind,
        SetVaultKeyRequest,
    };
    use uuid::Uuid;

    use kumo_store::Db;

    fn temp_vault_path(label: &str) -> (std::path::PathBuf, std::path::PathBuf) {
        let dir =
            std::env::temp_dir().join(format!("kumo_vault_{label}_{}", Uuid::new_v4().simple()));
        let path = dir.join("vault.json");
        (dir, path)
    }

    #[test]
    fn vault_auto_generates_keyfile_encrypts_masks_and_resolves_templates() {
        let (dir, vault_path) = temp_vault_path("auto");
        let vault = Vault::open(&vault_path, None).unwrap();

        let entry = vault
            .set_secret(SetVaultKeyRequest {
                key_name: "telegram_bot_token".into(),
                secret_value: "123456:ABC-DEF1234ghIkl-zyx57W2v1u123ew11".into(),
                provider_hint: Some("telegram".into()),
            })
            .unwrap();
        assert_eq!(entry.key_name, "telegram_bot_token");
        assert!(!entry.masked_preview.contains("ABC-DEF1234"));
        assert_eq!(entry.masked_preview, "123...w11");

        // Reopen without passing explicit key — reads auto-generated keyfile
        let reopened = Vault::open(&vault_path, None).unwrap();
        assert_eq!(
            reopened
                .get_secret("telegram_bot_token")
                .unwrap()
                .as_deref(),
            Some("123456:ABC-DEF1234ghIkl-zyx57W2v1u123ew11")
        );

        // Debug representation must never leak secret values
        let dbg = format!("{reopened:?}");
        assert!(!dbg.contains("123456:ABC"));

        // Template resolution checks allowed_secrets strictly
        let allowed = vec!["telegram_bot_token".to_string()];
        let resolved = reopened
            .resolve_template(
                "https://api.telegram.org/bot{{secret:telegram_bot_token}}/getUpdates",
                &allowed,
            )
            .unwrap();
        assert_eq!(
            resolved,
            "https://api.telegram.org/bot123456:ABC-DEF1234ghIkl-zyx57W2v1u123ew11/getUpdates"
        );

        let denied = reopened.resolve_template(
            "Bearer {{secret:telegram_bot_token}}",
            &["other_secret".to_string()],
        );
        assert!(matches!(denied, Err(SecurityError::SecretNotAllowed(_))));

        // Short secrets mask completely
        let short = reopened
            .set_secret(SetVaultKeyRequest {
                key_name: "short_pin".into(),
                secret_value: "1234".into(),
                provider_hint: None,
            })
            .unwrap();
        assert_eq!(short.masked_preview, "****");
        assert_eq!(reopened.list_keys().unwrap().len(), 2);

        assert!(reopened.delete_secret("short_pin").unwrap());
        assert_eq!(reopened.get_secret("short_pin").unwrap(), None);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn vault_supports_passphrase_argon2_and_rejects_wrong_key() {
        let (dir, vault_path) = temp_vault_path("argon2");
        let v1 = Vault::open(&vault_path, Some("correct-horse-battery-staple")).unwrap();
        v1.set_secret(SetVaultKeyRequest {
            key_name: "openai_api_key".into(),
            secret_value: "sk-proj-supersecret-987654321".into(),
            provider_hint: Some("openai".into()),
        })
        .unwrap();

        let v2 = Vault::open(&vault_path, Some("correct-horse-battery-staple")).unwrap();
        assert_eq!(
            v2.get_secret("openai_api_key").unwrap().as_deref(),
            Some("sk-proj-supersecret-987654321")
        );

        let wrong = Vault::open(&vault_path, Some("wrong-passphrase")).unwrap();
        assert!(matches!(
            wrong.get_secret("openai_api_key"),
            Err(SecurityError::Crypto(_))
        ));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn vault_prevents_recursive_template_expansion() {
        let (dir, vault_path) = temp_vault_path("norecurse");
        let vault = Vault::open(
            &vault_path,
            Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"),
        )
        .unwrap();
        vault
            .set_secret(SetVaultKeyRequest {
                key_name: "outer".into(),
                secret_value: "val-{{secret:inner}}".into(),
                provider_hint: None,
            })
            .unwrap();
        vault
            .set_secret(SetVaultKeyRequest {
                key_name: "inner".into(),
                secret_value: "TOPSECRET".into(),
                provider_hint: None,
            })
            .unwrap();

        let out = vault
            .resolve_template("x={{secret:outer}}", &["outer".into(), "inner".into()])
            .unwrap();
        assert_eq!(out, "x=val-{{secret:inner}}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn approval_gate_is_idempotent_and_emits_single_resolved_event() {
        let db = Db::open_in_memory().unwrap();
        let (tx, mut rx) = tokio::sync::broadcast::channel(16);
        let gate = ApprovalGate::with_broadcaster(db.clone(), tx);

        let apr = gate
            .request_approval(
                Some("bot_1".into()),
                ApprovalKind::ShellExec,
                "Run cargo test".into(),
                serde_json::json!({ "command": "cargo test" }),
            )
            .await
            .unwrap();
        assert_eq!(apr.status, ApprovalStatus::Pending);

        let ev1 = rx.recv().await.unwrap();
        assert!(matches!(ev1.kind, EventKind::ApprovalRequested { .. }));

        // First decision transitions Pending -> Approved
        let first = gate
            .decide(
                &apr.id,
                DecideApprovalRequest {
                    decision: ApprovalDecision::Approve,
                    decided_by: "web_ui".into(),
                    reason: None,
                    always: false,
                },
            )
            .await
            .unwrap();
        assert!(!first.idempotent_replay);
        assert_eq!(first.approval.status, ApprovalStatus::Approved);
        assert_eq!(first.approval.decided_by.as_deref(), Some("web_ui"));

        // Second decision (even a conflicting Deny from Telegram!) must return the existing Approved decision
        let second = gate
            .decide(
                &apr.id,
                DecideApprovalRequest {
                    decision: ApprovalDecision::Deny,
                    decided_by: "telegram".into(),
                    reason: Some("late click".into()),
                    always: false,
                },
            )
            .await
            .unwrap();
        assert!(second.idempotent_replay);
        assert_eq!(second.approval.status, ApprovalStatus::Approved);
        assert_eq!(second.approval.decided_by.as_deref(), Some("web_ui"));

        // Exactly 2 events in DB: 1 ApprovalRequested + 1 ApprovalResolved
        let events = db.events_since(0, None).await.unwrap();
        assert_eq!(events.len(), 2);
        assert!(matches!(
            events[0].kind,
            EventKind::ApprovalRequested { .. }
        ));
        assert!(matches!(events[1].kind, EventKind::ApprovalResolved { .. }));
    }
}
