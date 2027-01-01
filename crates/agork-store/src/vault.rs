//! Cofre local criptografado do Agork (`~/.agork/vault.enc`).
//!
//! Armazena segredos (tokens, senhas de banco, chaves de API) em disco usando
//! Argon2id para derivação da chave mestra e AES-256-GCM para criptografia autenticada,
//! evitando prompts recorrentes do Keychain do sistema operacional.

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use argon2::{Algorithm, Argon2, Params, Version};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use zeroize::Zeroize;

const VAULT_VERSION: u32 = 1;
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 12;
const KEY_LEN: usize = 32;
const MIN_REDACT_LEN: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum VaultStatus {
    Uninitialized,
    Locked,
    Unlocked,
}

#[derive(Debug)]
pub enum VaultError {
    AlreadyInitialized,
    NotInitialized,
    Locked,
    InvalidPassword,
    EmptyPassword,
    InvalidKey(String),
    Io(std::io::Error),
    Crypto(String),
    Serialization(String),
}

impl fmt::Display for VaultError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            VaultError::AlreadyInitialized => f.write_str("o cofre local já foi inicializado"),
            VaultError::NotInitialized => f.write_str("o cofre local ainda não foi inicializado"),
            VaultError::Locked => f.write_str("o cofre local está trancado"),
            VaultError::InvalidPassword => f.write_str("senha mestra inválida"),
            VaultError::EmptyPassword => f.write_str("a senha mestra não pode ficar vazia"),
            VaultError::InvalidKey(msg) => write!(f, "chave de segredo inválida: {msg}"),
            VaultError::Io(err) => write!(f, "erro de leitura/escrita do cofre: {err}"),
            VaultError::Crypto(msg) => write!(f, "erro criptográfico no cofre: {msg}"),
            VaultError::Serialization(msg) => write!(f, "formato inválido no cofre: {msg}"),
        }
    }
}

impl std::error::Error for VaultError {}

impl From<std::io::Error> for VaultError {
    fn from(value: std::io::Error) -> Self {
        VaultError::Io(value)
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct VaultFile {
    version: u32,
    salt_b64: String,
    nonce_b64: String,
    ciphertext_b64: String,
}

struct UnlockedState {
    key: [u8; KEY_LEN],
    salt: [u8; SALT_LEN],
    secrets: BTreeMap<String, String>,
}

impl Drop for UnlockedState {
    fn drop(&mut self) {
        self.key.zeroize();
        self.salt.zeroize();
        for value in self.secrets.values_mut() {
            value.zeroize();
        }
        self.secrets.clear();
    }
}

pub struct LocalVault {
    path: PathBuf,
    unlocked: Option<UnlockedState>,
}

impl LocalVault {
    pub fn open(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            unlocked: None,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn status(&self) -> VaultStatus {
        if self.unlocked.is_some() {
            VaultStatus::Unlocked
        } else if self.path.exists() {
            VaultStatus::Locked
        } else {
            VaultStatus::Uninitialized
        }
    }

    pub fn init(&mut self, master_password: &str) -> Result<(), VaultError> {
        if self.path.exists() {
            return Err(VaultError::AlreadyInitialized);
        }
        if master_password.is_empty() {
            return Err(VaultError::EmptyPassword);
        }

        let mut salt = [0u8; SALT_LEN];
        rand::thread_rng().fill_bytes(&mut salt);
        let key = derive_key(master_password, &salt)?;

        let state = UnlockedState {
            key,
            salt,
            secrets: BTreeMap::new(),
        };
        write_vault_file(&self.path, &state)?;
        self.unlocked = Some(state);
        Ok(())
    }

    pub fn unlock(&mut self, master_password: &str) -> Result<(), VaultError> {
        if !self.path.exists() {
            return Err(VaultError::NotInitialized);
        }
        if master_password.is_empty() {
            return Err(VaultError::InvalidPassword);
        }

        let raw = fs::read_to_string(&self.path)?;
        let file: VaultFile =
            serde_json::from_str(&raw).map_err(|e| VaultError::Serialization(e.to_string()))?;
        if file.version != VAULT_VERSION {
            return Err(VaultError::Serialization(format!(
                "versão de cofre não suportada: {}",
                file.version
            )));
        }

        let salt_vec = B64
            .decode(&file.salt_b64)
            .map_err(|e| VaultError::Serialization(e.to_string()))?;
        let salt: [u8; SALT_LEN] = salt_vec
            .try_into()
            .map_err(|_| VaultError::Serialization("salt com tamanho inválido".to_string()))?;

        let nonce_vec = B64
            .decode(&file.nonce_b64)
            .map_err(|e| VaultError::Serialization(e.to_string()))?;
        let nonce_bytes: [u8; NONCE_LEN] = nonce_vec
            .try_into()
            .map_err(|_| VaultError::Serialization("nonce com tamanho inválido".to_string()))?;

        let ciphertext = B64
            .decode(&file.ciphertext_b64)
            .map_err(|e| VaultError::Serialization(e.to_string()))?;

        let key = derive_key(master_password, &salt)?;
        let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&key));
        let mut plaintext = cipher
            .decrypt(Nonce::from_slice(&nonce_bytes), ciphertext.as_ref())
            .map_err(|_| VaultError::InvalidPassword)?;

        let secrets: BTreeMap<String, String> = serde_json::from_slice(&plaintext)
            .map_err(|e| VaultError::Serialization(e.to_string()))?;
        plaintext.zeroize();

        self.unlocked = Some(UnlockedState { key, salt, secrets });
        Ok(())
    }

    pub fn lock(&mut self) {
        self.unlocked = None;
    }

    pub fn list_keys(&self) -> Result<Vec<String>, VaultError> {
        let state = self.unlocked.as_ref().ok_or(VaultError::Locked)?;
        Ok(state.secrets.keys().cloned().collect())
    }

    pub fn get_secret(&self, key: &str) -> Result<Option<String>, VaultError> {
        let state = self.unlocked.as_ref().ok_or(VaultError::Locked)?;
        Ok(state.secrets.get(key.trim()).cloned())
    }

    pub fn set_secret(&mut self, key: &str, value: &str) -> Result<(), VaultError> {
        let normalized = normalize_key(key)?;
        let state = self.unlocked.as_mut().ok_or(VaultError::Locked)?;
        state.secrets.insert(normalized, value.to_string());
        write_vault_file(&self.path, state)
    }

    pub fn delete_secret(&mut self, key: &str) -> Result<bool, VaultError> {
        let state = self.unlocked.as_mut().ok_or(VaultError::Locked)?;
        let removed = state.secrets.remove(key.trim()).is_some();
        if removed {
            write_vault_file(&self.path, state)?;
        }
        Ok(removed)
    }

    /// Resolve um mapa `ENV_VAR_NAME -> vault_key` para `ENV_VAR_NAME -> secret_value`.
    pub fn resolve_env_map(
        &self,
        bindings: &BTreeMap<String, String>,
    ) -> Result<BTreeMap<String, String>, VaultError> {
        if bindings.is_empty() {
            return Ok(BTreeMap::new());
        }
        let state = self.unlocked.as_ref().ok_or(VaultError::Locked)?;
        let mut resolved = BTreeMap::new();
        for (env_name, vault_key) in bindings {
            if let Some(value) = state.secrets.get(vault_key.trim()) {
                resolved.insert(env_name.clone(), value.clone());
            }
        }
        Ok(resolved)
    }

    /// Mascara qualquer valor salvo no cofre que apareça em `text`.
    pub fn redact(&self, text: &str) -> String {
        let Some(state) = self.unlocked.as_ref() else {
            return text.to_string();
        };
        if text.is_empty() || state.secrets.is_empty() {
            return text.to_string();
        }
        let mut output = text.to_string();
        for value in state.secrets.values() {
            if value.len() >= MIN_REDACT_LEN && output.contains(value.as_str()) {
                output = output.replace(value.as_str(), "***");
            }
        }
        output
    }
}

fn normalize_key(key: &str) -> Result<String, VaultError> {
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return Err(VaultError::InvalidKey(
            "o nome da chave não pode ficar vazio".to_string(),
        ));
    }
    if trimmed.len() > 128 {
        return Err(VaultError::InvalidKey(
            "o nome da chave excede 128 caracteres".to_string(),
        ));
    }
    Ok(trimmed.to_string())
}

fn derive_key(password: &str, salt: &[u8; SALT_LEN]) -> Result<[u8; KEY_LEN], VaultError> {
    let params =
        Params::new(19_456, 2, 1, Some(KEY_LEN)).map_err(|e| VaultError::Crypto(e.to_string()))?;
    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut key = [0u8; KEY_LEN];
    argon2
        .hash_password_into(password.as_bytes(), salt, &mut key)
        .map_err(|e| VaultError::Crypto(e.to_string()))?;
    Ok(key)
}

fn write_vault_file(path: &Path, state: &UnlockedState) -> Result<(), VaultError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }

    let mut plaintext =
        serde_json::to_vec(&state.secrets).map_err(|e| VaultError::Serialization(e.to_string()))?;
    let mut nonce_bytes = [0u8; NONCE_LEN];
    rand::thread_rng().fill_bytes(&mut nonce_bytes);

    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&state.key));
    let ciphertext = cipher
        .encrypt(Nonce::from_slice(&nonce_bytes), plaintext.as_ref())
        .map_err(|e| VaultError::Crypto(e.to_string()))?;
    plaintext.zeroize();

    let file = VaultFile {
        version: VAULT_VERSION,
        salt_b64: B64.encode(state.salt),
        nonce_b64: B64.encode(nonce_bytes),
        ciphertext_b64: B64.encode(ciphertext),
    };
    let serialized = serde_json::to_string_pretty(&file)
        .map_err(|e| VaultError::Serialization(e.to_string()))?;

    let tmp_path = path.with_extension("enc.tmp");
    fs::write(&tmp_path, serialized)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&tmp_path, fs::Permissions::from_mode(0o600))?;
    }
    fs::rename(&tmp_path, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ciclo_completo_criar_salvar_trancar_destrancar_e_redigir() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("vault.enc");

        let mut vault = LocalVault::open(&path);
        assert_eq!(vault.status(), VaultStatus::Uninitialized);

        vault.init("senha-mestra-forte").expect("init");
        assert_eq!(vault.status(), VaultStatus::Unlocked);
        assert!(path.exists());

        vault
            .set_secret("CLOUDFLARE_TOKEN", "cf-secret-12345")
            .expect("set secret");
        assert_eq!(vault.list_keys().expect("keys"), vec!["CLOUDFLARE_TOKEN"]);
        assert_eq!(
            vault.get_secret("CLOUDFLARE_TOKEN").expect("get"),
            Some("cf-secret-12345".to_string())
        );

        let redacted = vault.redact("Authorization: Bearer cf-secret-12345 ok");
        assert_eq!(redacted, "Authorization: Bearer *** ok");

        // Conteúdo em disco não pode conter o segredo em texto puro.
        let disk = fs::read_to_string(&path).expect("read disk");
        assert!(!disk.contains("cf-secret-12345"));

        vault.lock();
        assert_eq!(vault.status(), VaultStatus::Locked);
        assert!(matches!(vault.list_keys(), Err(VaultError::Locked)));

        // Senha errada falha.
        assert!(matches!(
            vault.unlock("senha-errada"),
            Err(VaultError::InvalidPassword)
        ));

        // Nova instância abre e destranca com a senha correta.
        let mut reopened = LocalVault::open(&path);
        assert_eq!(reopened.status(), VaultStatus::Locked);
        reopened.unlock("senha-mestra-forte").expect("unlock");
        assert_eq!(
            reopened.get_secret("CLOUDFLARE_TOKEN").expect("get"),
            Some("cf-secret-12345".to_string())
        );

        let mut bindings = BTreeMap::new();
        bindings.insert("CF_API_TOKEN".to_string(), "CLOUDFLARE_TOKEN".to_string());
        let resolved = reopened.resolve_env_map(&bindings).expect("resolve");
        assert_eq!(
            resolved.get("CF_API_TOKEN").map(String::as_str),
            Some("cf-secret-12345")
        );

        assert!(reopened.delete_secret("CLOUDFLARE_TOKEN").expect("delete"));
        assert!(reopened.list_keys().expect("keys").is_empty());
    }
}

/// Criptografa conteúdo portátil de backup com uma senha fornecida pelo usuário.
pub fn selar_backup(conteudo: &[u8], senha: &str) -> Result<Vec<u8>, VaultError> {
    if senha.is_empty() {
        return Err(VaultError::EmptyPassword);
    }
    let mut salt = [0u8; SALT_LEN];
    let mut nonce = [0u8; NONCE_LEN];
    rand::thread_rng().fill_bytes(&mut salt);
    rand::thread_rng().fill_bytes(&mut nonce);
    let mut key = derive_key(senha, &salt)?;
    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&key));
    let ciphertext = cipher
        .encrypt(Nonce::from_slice(&nonce), conteudo)
        .map_err(|e| VaultError::Crypto(e.to_string()));
    key.zeroize();
    let file = VaultFile {
        version: VAULT_VERSION,
        salt_b64: B64.encode(salt),
        nonce_b64: B64.encode(nonce),
        ciphertext_b64: B64.encode(ciphertext?),
    };
    serde_json::to_vec(&file).map_err(|e| VaultError::Serialization(e.to_string()))
}

/// Abre conteúdo portátil autenticado. A memória decifrada é apagada ao ser liberada.
pub fn abrir_backup(
    conteudo: &[u8],
    senha: &str,
) -> Result<zeroize::Zeroizing<Vec<u8>>, VaultError> {
    let file: VaultFile =
        serde_json::from_slice(conteudo).map_err(|e| VaultError::Serialization(e.to_string()))?;
    if file.version != VAULT_VERSION {
        return Err(VaultError::Serialization(
            "versão de backup não suportada".into(),
        ));
    }
    let salt: [u8; SALT_LEN] = B64
        .decode(file.salt_b64)
        .map_err(|_| VaultError::InvalidPassword)?
        .try_into()
        .map_err(|_| VaultError::InvalidPassword)?;
    let nonce: [u8; NONCE_LEN] = B64
        .decode(file.nonce_b64)
        .map_err(|_| VaultError::InvalidPassword)?
        .try_into()
        .map_err(|_| VaultError::InvalidPassword)?;
    let ciphertext = B64
        .decode(file.ciphertext_b64)
        .map_err(|_| VaultError::InvalidPassword)?;
    let mut key = derive_key(senha, &salt)?;
    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&key));
    let plaintext = cipher
        .decrypt(Nonce::from_slice(&nonce), ciphertext.as_ref())
        .map_err(|_| VaultError::InvalidPassword);
    key.zeroize();
    plaintext.map(zeroize::Zeroizing::new)
}

#[cfg(test)]
mod backup_tests {
    use super::*;

    #[test]
    fn backup_portatil_exige_senha_e_autentica_conteudo() {
        let encrypted = selar_backup(b"credenciais de teste", "senha forte").unwrap();
        assert!(!encrypted.windows(20).any(|w| w == b"credenciais de teste"));
        assert!(abrir_backup(&encrypted, "senha errada").is_err());
        assert_eq!(
            &*abrir_backup(&encrypted, "senha forte").unwrap(),
            b"credenciais de teste"
        );
        assert!(selar_backup(b"teste", "").is_err());
    }
}
