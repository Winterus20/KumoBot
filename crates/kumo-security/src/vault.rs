use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use argon2::Argon2;
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use chacha20poly1305::aead::{Aead, Generate, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Nonce};
use chrono::Utc;
use kumo_proto::{SetVaultKeyRequest, VaultKeyEntry};
use rand::rngs::SysRng;
use rand::TryRng;
use serde::{Deserialize, Serialize};

use super::{SecurityError, SecurityResult};

const VAULT_FILE_VERSION: u32 = 1;
const KUMO_MASTER_KEY_ENV: &str = "KUMO_MASTER_KEY";

#[derive(Debug, Clone, Serialize, Deserialize)]
struct VaultFile {
    version: u32,
    kdf_salt_b64: String,
    entries: BTreeMap<String, EncryptedSecretEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct EncryptedSecretEntry {
    nonce_b64: String,
    ciphertext_b64: String,
    provider_hint: Option<String>,
    masked_preview: String,
    updated_at: String,
}

#[derive(Serialize, Deserialize)]
struct SecretPlaintext {
    value: String,
}

struct VaultInner {
    path: PathBuf,
    master_key: [u8; 32],
    file: VaultFile,
}

/// Encrypted local secret vault backed by `ChaCha20Poly1305` and `Argon2`.
///
/// Plaintext secrets are never stored on disk, logged, or exposed via `Debug`.
#[derive(Clone)]
pub struct Vault {
    inner: Arc<Mutex<VaultInner>>,
}

impl fmt::Debug for Vault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.inner.lock() {
            Ok(guard) => f
                .debug_struct("Vault")
                .field("path", &guard.path)
                .field("keys_count", &guard.file.entries.len())
                .finish(),
            Err(_) => f.debug_struct("Vault").field("locked", &true).finish(),
        }
    }
}

impl Vault {
    /// Open or initialize an encrypted vault at `vault_path`.
    ///
    /// Master key resolution order:
    /// 1. `master_key_opt` (if `Some` and non-empty)
    /// 2. `KUMO_MASTER_KEY` environment variable (if set and non-empty)
    /// 3. Keyfile `<vault_path>.key` next to the vault
    /// 4. Auto-generated 32-byte key written to `<vault_path>.key` (`0600` on Unix)
    pub fn open(
        vault_path: impl AsRef<Path>,
        master_key_opt: Option<&str>,
    ) -> SecurityResult<Self> {
        let path = vault_path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }

        let raw_master = resolve_or_create_master_key(&path, master_key_opt)?;

        let file = if path.exists() {
            let raw_json = fs::read_to_string(&path)?;
            serde_json::from_str::<VaultFile>(&raw_json)?
        } else {
            let mut salt = [0u8; 16];
            fill_random_bytes(&mut salt)?;
            let new_file = VaultFile {
                version: VAULT_FILE_VERSION,
                kdf_salt_b64: B64.encode(salt),
                entries: BTreeMap::new(),
            };
            persist_vault_file(&path, &new_file)?;
            new_file
        };

        let salt = B64
            .decode(&file.kdf_salt_b64)
            .map_err(|_| SecurityError::InvalidVaultFormat("invalid kdf_salt_b64".into()))?;
        let master_key = derive_32_byte_key(&raw_master, &salt)?;

        Ok(Self {
            inner: Arc::new(Mutex::new(VaultInner {
                path,
                master_key,
                file,
            })),
        })
    }

    /// Encrypt and persist a secret in the vault.
    pub fn set_secret(&self, req: SetVaultKeyRequest) -> SecurityResult<VaultKeyEntry> {
        let key_name = req.key_name.trim().to_string();
        if key_name.is_empty() {
            return Err(SecurityError::InvalidKeyName(
                "key_name must not be empty".into(),
            ));
        }
        if req.secret_value.is_empty() {
            return Err(SecurityError::InvalidKeyName(
                "secret_value must not be empty".into(),
            ));
        }

        let mut guard = self.inner.lock().map_err(|_| SecurityError::LockPoisoned)?;
        let cipher = ChaCha20Poly1305::new_from_slice(&guard.master_key)
            .map_err(|_| SecurityError::Crypto("invalid cipher key length".into()))?;
        let nonce = Nonce::generate();
        let plaintext = serde_json::to_vec(&SecretPlaintext {
            value: req.secret_value.clone(),
        })?;
        let ciphertext = cipher
            .encrypt(
                &nonce,
                Payload {
                    msg: &plaintext,
                    aad: key_name.as_bytes(),
                },
            )
            .map_err(|_| SecurityError::Crypto("encryption failed".into()))?;

        let updated_at = Utc::now().to_rfc3339();
        let masked_preview = mask_secret(&req.secret_value);
        let entry = EncryptedSecretEntry {
            nonce_b64: B64.encode(nonce.as_slice()),
            ciphertext_b64: B64.encode(&ciphertext),
            provider_hint: req.provider_hint.clone(),
            masked_preview: masked_preview.clone(),
            updated_at: updated_at.clone(),
        };

        guard.file.entries.insert(key_name.clone(), entry);
        persist_vault_file(&guard.path, &guard.file)?;

        Ok(VaultKeyEntry {
            key_name,
            provider_hint: req.provider_hint,
            masked_preview,
            updated_at,
        })
    }

    /// Decrypt and return the plaintext secret for `key_name`, if present.
    pub fn get_secret(&self, key_name: &str) -> SecurityResult<Option<String>> {
        let guard = self.inner.lock().map_err(|_| SecurityError::LockPoisoned)?;
        let Some(entry) = guard.file.entries.get(key_name) else {
            return Ok(None);
        };

        let nonce_bytes = B64
            .decode(&entry.nonce_b64)
            .map_err(|_| SecurityError::InvalidVaultFormat("invalid nonce_b64".into()))?;
        let nonce = Nonce::try_from(nonce_bytes.as_slice())
            .map_err(|_| SecurityError::InvalidVaultFormat("invalid nonce length".into()))?;
        let ciphertext = B64
            .decode(&entry.ciphertext_b64)
            .map_err(|_| SecurityError::InvalidVaultFormat("invalid ciphertext_b64".into()))?;

        let cipher = ChaCha20Poly1305::new_from_slice(&guard.master_key)
            .map_err(|_| SecurityError::Crypto("invalid cipher key length".into()))?;
        let plaintext = cipher
            .decrypt(
                &nonce,
                Payload {
                    msg: &ciphertext,
                    aad: key_name.as_bytes(),
                },
            )
            .map_err(|_| {
                SecurityError::Crypto(
                    "decryption failed (wrong master key or tampered vault)".into(),
                )
            })?;

        let parsed: SecretPlaintext = serde_json::from_slice(&plaintext)?;
        Ok(Some(parsed.value))
    }

    /// Remove a secret from the vault.
    pub fn delete_secret(&self, key_name: &str) -> SecurityResult<bool> {
        let mut guard = self.inner.lock().map_err(|_| SecurityError::LockPoisoned)?;
        let removed = guard.file.entries.remove(key_name).is_some();
        if removed {
            persist_vault_file(&guard.path, &guard.file)?;
        }
        Ok(removed)
    }

    /// Return masked metadata for all stored secrets without decrypting plaintext values.
    pub fn list_keys(&self) -> SecurityResult<Vec<VaultKeyEntry>> {
        let guard = self.inner.lock().map_err(|_| SecurityError::LockPoisoned)?;
        Ok(guard
            .file
            .entries
            .iter()
            .map(|(key_name, entry)| VaultKeyEntry {
                key_name: key_name.clone(),
                provider_hint: entry.provider_hint.clone(),
                masked_preview: entry.masked_preview.clone(),
                updated_at: entry.updated_at.clone(),
            })
            .collect())
    }

    /// Expand `{{secret:name}}` placeholders in `input` ONLY when `name` is in `allowed_secrets`.
    ///
    /// Single-pass expansion prevents recursive template injection from secret values.
    pub fn resolve_template(
        &self,
        input: &str,
        allowed_secrets: &[String],
    ) -> SecurityResult<String> {
        const PREFIX: &str = "{{secret:";
        const SUFFIX: &str = "}}";

        let mut output = String::with_capacity(input.len());
        let mut cursor = 0usize;

        while let Some(rel_start) = input[cursor..].find(PREFIX) {
            let start = cursor + rel_start;
            output.push_str(&input[cursor..start]);

            let after_prefix = start + PREFIX.len();
            let Some(rel_end) = input[after_prefix..].find(SUFFIX) else {
                // Unclosed placeholder: keep literal remainder and stop.
                output.push_str(&input[start..]);
                return Ok(output);
            };

            let name = input[after_prefix..after_prefix + rel_end].trim();
            if name.is_empty() || name.contains('{') || name.contains('}') {
                return Err(SecurityError::InvalidKeyName(format!(
                    "malformed secret placeholder near byte {start}"
                )));
            }

            if !allowed_secrets.iter().any(|allowed| allowed == name) {
                return Err(SecurityError::SecretNotAllowed(name.to_string()));
            }

            let secret = self
                .get_secret(name)?
                .ok_or_else(|| SecurityError::SecretNotFound(name.to_string()))?;
            output.push_str(&secret);

            cursor = after_prefix + rel_end + SUFFIX.len();
        }

        output.push_str(&input[cursor..]);
        Ok(output)
    }
}

fn keyfile_path_for(vault_path: &Path) -> PathBuf {
    let mut os: OsString = vault_path.as_os_str().to_os_string();
    os.push(".key");
    PathBuf::from(os)
}

fn resolve_or_create_master_key(
    vault_path: &Path,
    master_key_opt: Option<&str>,
) -> SecurityResult<String> {
    if let Some(explicit) = master_key_opt {
        let trimmed = explicit.trim();
        if !trimmed.is_empty() {
            return Ok(trimmed.to_string());
        }
    }

    if let Ok(env_val) = std::env::var(KUMO_MASTER_KEY_ENV) {
        let trimmed = env_val.trim();
        if !trimmed.is_empty() {
            return Ok(trimmed.to_string());
        }
    }

    let keyfile = keyfile_path_for(vault_path);
    if keyfile.exists() {
        let content = fs::read_to_string(&keyfile)?;
        let trimmed = content.trim();
        if trimmed.is_empty() {
            return Err(SecurityError::InvalidVaultFormat(
                "local master keyfile is empty".into(),
            ));
        }
        return Ok(trimmed.to_string());
    }

    let mut random_key = [0u8; 32];
    fill_random_bytes(&mut random_key)?;
    let encoded = B64.encode(random_key);
    write_restricted_file(&keyfile, encoded.as_bytes())?;
    Ok(encoded)
}

fn fill_random_bytes(buf: &mut [u8]) -> SecurityResult<()> {
    SysRng
        .try_fill_bytes(buf)
        .map_err(|_| SecurityError::Crypto("OS CSPRNG failed".into()))
}

fn derive_32_byte_key(raw_master: &str, salt: &[u8]) -> SecurityResult<[u8; 32]> {
    let trimmed = raw_master.trim();

    if let Ok(decoded) = B64.decode(trimmed) {
        if decoded.len() == 32 {
            let mut key = [0u8; 32];
            key.copy_from_slice(&decoded);
            return Ok(key);
        }
    }

    if let Some(hex_bytes) = decode_hex_32(trimmed) {
        return Ok(hex_bytes);
    }

    let mut key = [0u8; 32];
    Argon2::default()
        .hash_password_into(trimmed.as_bytes(), salt, &mut key)
        .map_err(|e| SecurityError::Crypto(format!("argon2 key derivation failed: {e}")))?;
    Ok(key)
}

fn decode_hex_32(s: &str) -> Option<[u8; 32]> {
    if s.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    let bytes = s.as_bytes();
    for i in 0..32 {
        let hi = hex_nibble(bytes[i * 2])?;
        let lo = hex_nibble(bytes[i * 2 + 1])?;
        out[i] = (hi << 4) | lo;
    }
    Some(out)
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn mask_secret(secret: &str) -> String {
    let chars: Vec<char> = secret.chars().collect();
    if chars.len() <= 10 {
        return "****".to_string();
    }
    let prefix: String = chars[..3].iter().collect();
    let suffix: String = chars[chars.len() - 3..].iter().collect();
    format!("{prefix}...{suffix}")
}

fn persist_vault_file(path: &Path, file: &VaultFile) -> SecurityResult<()> {
    let json = serde_json::to_string_pretty(file)?;
    write_restricted_file(path, json.as_bytes())
}

fn write_restricted_file(path: &Path, contents: &[u8]) -> SecurityResult<()> {
    let tmp_path = {
        let mut os: OsString = path.as_os_str().to_os_string();
        os.push(".tmp");
        PathBuf::from(os)
    };
    fs::write(&tmp_path, contents)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let perms = fs::Permissions::from_mode(0o600);
        fs::set_permissions(&tmp_path, perms)?;
    }
    if path.exists() {
        let _ = fs::remove_file(path);
    }
    fs::rename(&tmp_path, path)?;
    Ok(())
}
