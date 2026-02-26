use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;

use super::crypto;

const MAGIC: &[u8; 8] = b"RLMVAULT";
const VERSION: u8 = 1;

/// In-memory representation of a vault.
#[derive(Debug, Clone)]
pub struct Vault {
    pub entries: BTreeMap<String, String>,
}

impl Vault {
    /// Create a new empty vault.
    pub fn new() -> Self {
        Self {
            entries: BTreeMap::new(),
        }
    }

    /// Create a new vault and write it to file.
    pub fn create(path: &Path, password: &str) -> anyhow::Result<Self> {
        let vault = Self::new();
        vault.save(path, password)?;
        Ok(vault)
    }

    /// Load a vault from file.
    pub fn load(path: &Path, password: &str) -> anyhow::Result<Self> {
        let data = std::fs::read(path).map_err(|e| {
            anyhow::anyhow!("Failed to read vault file '{}': {}", path.display(), e)
        })?;

        if data.len() < 41 {
            anyhow::bail!("Vault file too small to be valid");
        }

        // Verify magic
        if &data[0..8] != MAGIC {
            anyhow::bail!("Not a valid vault file (bad magic header)");
        }

        // Check version
        let version = data[8];
        if version != VERSION {
            anyhow::bail!("Unsupported vault version: {}", version);
        }

        // Parse fields
        let mut salt = [0u8; 16];
        salt.copy_from_slice(&data[9..25]);

        let mut nonce = [0u8; 12];
        nonce.copy_from_slice(&data[25..37]);

        let ct_len = u32::from_le_bytes([data[37], data[38], data[39], data[40]]) as usize;
        if data.len() < 41 + ct_len {
            anyhow::bail!("Vault file truncated");
        }
        let ciphertext = &data[41..41 + ct_len];

        // Decrypt
        let key = crypto::derive_key(password.as_bytes(), &salt)?;
        let plaintext = crypto::decrypt(&key, &nonce, ciphertext)?;

        // Parse JSON
        let payload: VaultPayload = serde_json::from_slice(&plaintext)
            .map_err(|e| anyhow::anyhow!("Vault payload corrupted: {}", e))?;

        Ok(Self {
            entries: payload.entries,
        })
    }

    /// Save the vault to file.
    pub fn save(&self, path: &Path, password: &str) -> anyhow::Result<()> {
        let payload = VaultPayload {
            entries: self.entries.clone(),
        };
        let plaintext = serde_json::to_vec(&payload)?;

        let salt = crypto::generate_salt();
        let key = crypto::derive_key(password.as_bytes(), &salt)?;
        let (ciphertext, nonce) = crypto::encrypt(&key, &plaintext)?;

        let ct_len = ciphertext.len() as u32;

        let mut file = std::fs::File::create(path).map_err(|e| {
            anyhow::anyhow!("Failed to create vault file '{}': {}", path.display(), e)
        })?;

        file.write_all(MAGIC)?;
        file.write_all(&[VERSION])?;
        file.write_all(&salt)?;
        file.write_all(&nonce)?;
        file.write_all(&ct_len.to_le_bytes())?;
        file.write_all(&ciphertext)?;
        file.flush()?;

        Ok(())
    }

    /// Add or update a secret.
    pub fn set(&mut self, key: String, value: String) {
        self.entries.insert(key, value);
    }

    /// Get a secret by key.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.entries.get(key).map(|s| s.as_str())
    }

    /// Remove a secret by key. Returns true if the key existed.
    pub fn remove(&mut self, key: &str) -> bool {
        self.entries.remove(key).is_some()
    }

    /// List all key names.
    pub fn keys(&self) -> Vec<&str> {
        self.entries.keys().map(|s| s.as_str()).collect()
    }
}

impl Default for Vault {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct VaultPayload {
    entries: BTreeMap<String, String>,
}

/// Resolve `@vault:key` references in a string. Returns the resolved value or the original.
pub fn resolve_vault_ref(value: &str, vault: Option<&Vault>) -> anyhow::Result<String> {
    if let Some(key) = value.strip_prefix("@vault:") {
        let vault = vault.ok_or_else(|| {
            anyhow::anyhow!("Config references @vault:{} but no vault is loaded", key)
        })?;
        vault
            .get(key)
            .map(|v| v.to_string())
            .ok_or_else(|| anyhow::anyhow!("Vault key '{}' not found", key))
    } else {
        Ok(value.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::NamedTempFile;

    #[test]
    fn test_vault_create_load_roundtrip() {
        let file = NamedTempFile::new().unwrap();
        let path = file.path();
        let password = "test-password";

        let mut vault = Vault::create(path, password).unwrap();
        vault.set("api_key".to_string(), "secret123".to_string());
        vault.set("db_pass".to_string(), "p@ssw0rd".to_string());
        vault.save(path, password).unwrap();

        let loaded = Vault::load(path, password).unwrap();
        assert_eq!(loaded.get("api_key"), Some("secret123"));
        assert_eq!(loaded.get("db_pass"), Some("p@ssw0rd"));
    }

    #[test]
    fn test_vault_wrong_password() {
        let file = NamedTempFile::new().unwrap();
        let path = file.path();

        Vault::create(path, "correct").unwrap();
        let result = Vault::load(path, "wrong");
        assert!(result.is_err());
    }

    #[test]
    fn test_vault_keys() {
        let mut vault = Vault::new();
        vault.set("b".into(), "2".into());
        vault.set("a".into(), "1".into());
        vault.set("c".into(), "3".into());
        let keys = vault.keys();
        assert_eq!(keys, vec!["a", "b", "c"]); // BTreeMap sorts
    }

    #[test]
    fn test_vault_remove() {
        let mut vault = Vault::new();
        vault.set("key".into(), "val".into());
        assert!(vault.remove("key"));
        assert!(!vault.remove("key"));
        assert_eq!(vault.get("key"), None);
    }

    #[test]
    fn test_resolve_vault_ref() {
        let mut vault = Vault::new();
        vault.set("secret".into(), "value123".into());

        assert_eq!(
            resolve_vault_ref("@vault:secret", Some(&vault)).unwrap(),
            "value123"
        );
        assert_eq!(
            resolve_vault_ref("plain_value", Some(&vault)).unwrap(),
            "plain_value"
        );
        assert!(resolve_vault_ref("@vault:missing", Some(&vault)).is_err());
        assert!(resolve_vault_ref("@vault:secret", None).is_err());
    }
}
