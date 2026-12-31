//! Chaves de API guardadas em arquivo criptografado (`~/.agork/secrets.enc`, AES-256-GCM)
//! com permissão restrita (`0600`). Migra automaticamente `secrets.json` legado em texto puro (#106).

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use argon2::Argon2;
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

static LOCK: Mutex<()> = Mutex::new(());

#[derive(Serialize, Deserialize)]
struct EncryptedSecretsEnvelope {
    version: u8,
    salt_b64: String,
    nonce_b64: String,
    ciphertext_b64: String,
}

#[derive(Debug)]
pub enum SecretError {
    /// Nenhuma chave cadastrada para esta conta.
    NotFound,
    /// Falha ao ler ou gravar o arquivo local de segredos.
    Backend(String),
}

impl fmt::Display for SecretError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SecretError::NotFound => f.write_str("chave não cadastrada"),
            SecretError::Backend(detalhe) => write!(f, "erro no cofre de chaves: {detalhe}"),
        }
    }
}

impl std::error::Error for SecretError {}

fn secrets_path() -> Result<PathBuf, SecretError> {
    if let Ok(custom) = std::env::var("AGORK_SECRETS_PATH") {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            return Ok(PathBuf::from(trimmed));
        }
    }
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .ok_or_else(|| SecretError::Backend("HOME não definido".to_string()))?;
    Ok(home.join(".agork").join("secrets.enc"))
}

fn legacy_plaintext_path(enc_path: &Path) -> Option<PathBuf> {
    if enc_path.file_name().and_then(|n| n.to_str()) == Some("secrets.enc") {
        Some(enc_path.with_file_name("secrets.json"))
    } else {
        None
    }
}

fn machine_passphrase() -> Zeroizing<Vec<u8>> {
    let user = std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .unwrap_or_else(|_| "agork-user".to_string());
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_else(|_| "agork-home".to_string());
    Zeroizing::new(format!("agork-secrets-v1:{user}:{home}").into_bytes())
}

fn derive_key(salt: &[u8]) -> Result<Zeroizing<[u8; 32]>, SecretError> {
    let pass = machine_passphrase();
    let mut key = Zeroizing::new([0u8; 32]);
    Argon2::default()
        .hash_password_into(&pass, salt, &mut *key)
        .map_err(|e| SecretError::Backend(format!("falha ao derivar chave: {e}")))?;
    Ok(key)
}

fn decrypt_map(text: &str) -> Result<BTreeMap<String, String>, SecretError> {
    if let Ok(env) = serde_json::from_str::<EncryptedSecretsEnvelope>(text) {
        if env.version == 1 {
            let salt = BASE64
                .decode(&env.salt_b64)
                .map_err(|e| SecretError::Backend(format!("salt inválido: {e}")))?;
            let nonce_bytes = BASE64
                .decode(&env.nonce_b64)
                .map_err(|e| SecretError::Backend(format!("nonce inválido: {e}")))?;
            let ciphertext = BASE64
                .decode(&env.ciphertext_b64)
                .map_err(|e| SecretError::Backend(format!("ciphertext inválido: {e}")))?;
            let key = derive_key(&salt)?;
            let cipher = Aes256Gcm::new_from_slice(&*key)
                .map_err(|e| SecretError::Backend(format!("chave AES inválida: {e}")))?;
            let nonce = Nonce::from_slice(&nonce_bytes);
            let plaintext = cipher
                .decrypt(nonce, ciphertext.as_ref())
                .map_err(|_| SecretError::Backend("falha ao descriptografar cofre".to_string()))?;
            let json_str = String::from_utf8(plaintext)
                .map_err(|e| SecretError::Backend(format!("UTF-8 inválido: {e}")))?;
            return serde_json::from_str(&json_str)
                .map_err(|e| SecretError::Backend(format!("JSON inválido: {e}")));
        }
    }
    // Compatibilidade de leitura com formato JSON legado (será regravado criptografado).
    serde_json::from_str(text).map_err(|e| SecretError::Backend(format!("JSON inválido: {e}")))
}

fn read_all(path: &PathBuf) -> Result<BTreeMap<String, String>, SecretError> {
    match fs::read_to_string(path) {
        Ok(text) => decrypt_map(&text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            // Migração automática do `secrets.json` legado para `secrets.enc` criptografado (#106).
            if let Some(legacy) = legacy_plaintext_path(path) {
                if let Ok(legacy_text) = fs::read_to_string(&legacy) {
                    if let Ok(map) = serde_json::from_str::<BTreeMap<String, String>>(&legacy_text)
                    {
                        let _ = write_all(path, &map);
                        let _ = fs::remove_file(&legacy);
                        return Ok(map);
                    }
                }
            }
            Ok(BTreeMap::new())
        }
        Err(e) => Err(SecretError::Backend(e.to_string())),
    }
}

fn write_all(path: &PathBuf, map: &BTreeMap<String, String>) -> Result<(), SecretError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| SecretError::Backend(e.to_string()))?;
    }
    let plaintext = Zeroizing::new(
        serde_json::to_string(map).map_err(|e| SecretError::Backend(e.to_string()))?,
    );
    let mut salt = [0u8; 16];
    let mut nonce_bytes = [0u8; 12];
    rand::thread_rng().fill_bytes(&mut salt);
    rand::thread_rng().fill_bytes(&mut nonce_bytes);

    let key = derive_key(&salt)?;
    let cipher = Aes256Gcm::new_from_slice(&*key)
        .map_err(|e| SecretError::Backend(format!("chave AES inválida: {e}")))?;
    let ciphertext = cipher
        .encrypt(Nonce::from_slice(&nonce_bytes), plaintext.as_bytes())
        .map_err(|_| SecretError::Backend("falha ao criptografar cofre".to_string()))?;

    let envelope = EncryptedSecretsEnvelope {
        version: 1,
        salt_b64: BASE64.encode(salt),
        nonce_b64: BASE64.encode(nonce_bytes),
        ciphertext_b64: BASE64.encode(ciphertext),
    };
    let json =
        serde_json::to_string_pretty(&envelope).map_err(|e| SecretError::Backend(e.to_string()))?;
    fs::write(path, json).map_err(|e| SecretError::Backend(e.to_string()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

/// Grava (ou substitui) a chave de API de um provedor. Ex.: `conta = "openrouter"`.
pub fn set_api_key(conta: &str, chave: &str) -> Result<(), SecretError> {
    let _guard = LOCK
        .lock()
        .map_err(|_| SecretError::Backend("lock envenenado".to_string()))?;
    let path = secrets_path()?;
    let mut map = read_all(&path)?;
    map.insert(conta.to_string(), chave.to_string());
    write_all(&path, &map)
}

/// Lê a chave de API de um provedor.
pub fn get_api_key(conta: &str) -> Result<String, SecretError> {
    let _guard = LOCK
        .lock()
        .map_err(|_| SecretError::Backend("lock envenenado".to_string()))?;
    let path = secrets_path()?;
    let map = read_all(&path)?;
    map.get(conta).cloned().ok_or(SecretError::NotFound)
}

/// Remove a chave de API de um provedor. Remover algo inexistente não é erro.
pub fn delete_api_key(conta: &str) -> Result<(), SecretError> {
    let _guard = LOCK
        .lock()
        .map_err(|_| SecretError::Backend("lock envenenado".to_string()))?;
    let path = secrets_path()?;
    let mut map = read_all(&path)?;
    if map.remove(conta).is_some() {
        write_all(&path, &map)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gravar_ler_e_remover_chave_em_arquivo_local() {
        let temp =
            std::env::temp_dir().join(format!("agork-secrets-test-{}.json", std::process::id()));
        std::env::set_var("AGORK_SECRETS_PATH", &temp);

        assert!(matches!(
            get_api_key("teste-inexistente"),
            Err(SecretError::NotFound)
        ));

        set_api_key("teste-conta", "sk-123").expect("grava");
        assert_eq!(get_api_key("teste-conta").expect("lê"), "sk-123");

        delete_api_key("teste-conta").expect("remove");
        delete_api_key("teste-conta").expect("remover de novo não falha");
        assert!(matches!(
            get_api_key("teste-conta"),
            Err(SecretError::NotFound)
        ));

        let _ = fs::remove_file(&temp);
        std::env::remove_var("AGORK_SECRETS_PATH");
    }
}
