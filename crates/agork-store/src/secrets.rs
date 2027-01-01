//! Chaves de API guardadas em arquivo criptografado (`~/.agork/secrets.enc`, AES-256-GCM)
//! com permissão restrita (`0600`). Migra automaticamente `secrets.json` legado em texto puro (#106).

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::io::Write;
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
            if nonce_bytes.len() != 12 {
                return Err(SecretError::Backend("tamanho de nonce inválido".into()));
            }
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
        Ok(text) => {
            let map = decrypt_map(&text)?;
            // Arquivos legados com nome .enc também podem conter JSON em texto puro.
            if serde_json::from_str::<BTreeMap<String, String>>(&text).is_ok() {
                write_all(path, &map)?;
                let verified =
                    fs::read_to_string(path).map_err(|e| SecretError::Backend(e.to_string()))?;
                if decrypt_map(&verified)? != map {
                    return Err(SecretError::Backend(
                        "falha ao verificar a migração do cofre".into(),
                    ));
                }
            }
            if let Some(legacy) = legacy_plaintext_path(path) {
                remover_legado_verificado(&legacy, &map)?;
            }
            Ok(map)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if let Some(legacy) = legacy_plaintext_path(path) {
                match fs::read_to_string(&legacy) {
                    Ok(text) => {
                        let map = serde_json::from_str::<BTreeMap<String, String>>(&text).map_err(
                            |e| SecretError::Backend(format!("cofre legado inválido: {e}")),
                        )?;
                        write_all(path, &map)?;
                        let encrypted = fs::read_to_string(path)
                            .map_err(|e| SecretError::Backend(e.to_string()))?;
                        let verified = decrypt_map(&encrypted)?;
                        if verified != map {
                            return Err(SecretError::Backend(
                                "falha ao verificar a migração do cofre".into(),
                            ));
                        }
                        remover_legado_verificado(&legacy, &verified)?;
                        return Ok(verified);
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => return Err(SecretError::Backend(error.to_string())),
                }
            }
            Ok(BTreeMap::new())
        }
        Err(e) => Err(SecretError::Backend(e.to_string())),
    }
}

fn remover_legado_verificado(
    path: &Path,
    encrypted: &BTreeMap<String, String>,
) -> Result<(), SecretError> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(SecretError::Backend(error.to_string())),
    };
    let legacy: BTreeMap<String, String> = serde_json::from_str(&text)
        .map_err(|e| SecretError::Backend(format!("cofre legado inválido: {e}")))?;
    if legacy
        .iter()
        .any(|(key, value)| encrypted.get(key) != Some(value))
    {
        return Err(SecretError::Backend(
            "o cofre legado contém dados não verificados; o arquivo foi preservado".into(),
        ));
    }
    fs::remove_file(path)
        .map_err(|e| SecretError::Backend(format!("não foi possível remover o cofre legado: {e}")))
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
    let mut random = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut random);
    let tmp = path.with_extension(format!(
        "{}.tmp",
        BASE64.encode(random).replace(['/', '+', '='], "_")
    ));
    let mut criado = false;
    let result = (|| -> Result<(), SecretError> {
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options
            .open(&tmp)
            .map_err(|e| SecretError::Backend(e.to_string()))?;
        criado = true;
        file.write_all(json.as_bytes())
            .and_then(|_| file.sync_all())
            .map_err(|e| SecretError::Backend(e.to_string()))?;
        drop(file);
        fs::rename(&tmp, path).map_err(|e| SecretError::Backend(e.to_string()))
    })();
    if result.is_err() && criado {
        let _ = fs::remove_file(&tmp);
    }
    result?;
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

/// Atualiza credenciais relacionadas em uma única gravação criptografada.
pub fn set_api_keys(
    chaves: &BTreeMap<String, String>,
    remover: &[String],
) -> Result<(), SecretError> {
    let _guard = LOCK
        .lock()
        .map_err(|_| SecretError::Backend("lock envenenado".into()))?;
    let path = secrets_path()?;
    let mut map = read_all(&path)?;
    for chave in remover {
        map.remove(chave);
    }
    map.extend(chaves.clone());
    write_all(&path, &map)
}

/// Importa somente chaves ainda ausentes, em uma única gravação criptografada.
pub fn importar_chaves_ausentes(
    chaves: &BTreeMap<String, String>,
) -> Result<Vec<String>, SecretError> {
    let _guard = LOCK
        .lock()
        .map_err(|_| SecretError::Backend("lock envenenado".into()))?;
    importar_chaves_em(&secrets_path()?, chaves)
}

fn importar_chaves_em(
    path: &PathBuf,
    chaves: &BTreeMap<String, String>,
) -> Result<Vec<String>, SecretError> {
    let mut map = read_all(path)?;
    let mut inseridas = Vec::new();
    for (nome, valor) in chaves {
        if !map.contains_key(nome) {
            map.insert(nome.clone(), valor.clone());
            inseridas.push(nome.clone());
        }
    }
    if !inseridas.is_empty() {
        write_all(path, &map)?;
    }
    Ok(inseridas)
}

/// Desfaz somente valores importados que não foram alterados desde então.
pub fn desfazer_chaves_importadas(
    chaves: &BTreeMap<String, String>,
    inseridas: &[String],
) -> Result<(), SecretError> {
    let _guard = LOCK
        .lock()
        .map_err(|_| SecretError::Backend("lock envenenado".into()))?;
    let path = secrets_path()?;
    let mut map = read_all(&path)?;
    for nome in inseridas {
        if map.get(nome) == chaves.get(nome) {
            map.remove(nome);
        }
    }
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

#[cfg(test)]
mod backup_tests {
    use super::*;

    #[test]
    fn migra_legado_apenas_apos_verificar_cofre() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("secrets.enc");
        let legacy = temp.path().join("secrets.json");
        let original = BTreeMap::from([("provedor".into(), "segredo-de-teste".into())]);
        fs::write(&legacy, serde_json::to_string(&original).unwrap()).unwrap();
        assert_eq!(read_all(&path).unwrap(), original);
        assert!(!legacy.exists());
        let encrypted = fs::read_to_string(&path).unwrap();
        assert!(!encrypted.contains("segredo-de-teste"));
        assert!(serde_json::from_str::<EncryptedSecretsEnvelope>(&encrypted).is_ok());
        assert_eq!(read_all(&path).unwrap(), original);
    }

    #[test]
    fn preserva_legado_invalido_ou_conflitante() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("secrets.enc");
        let legacy = temp.path().join("secrets.json");
        fs::write(&legacy, "{inválido").unwrap();
        assert!(read_all(&path).is_err());
        assert_eq!(fs::read_to_string(&legacy).unwrap(), "{inválido");
        assert!(!path.exists());
        let original = BTreeMap::from([("provedor".into(), "atual".into())]);
        write_all(&path, &original).unwrap();
        fs::write(&legacy, r#"{"provedor":"legado"}"#).unwrap();
        assert!(read_all(&path).is_err());
        assert_eq!(
            fs::read_to_string(&legacy).unwrap(),
            r#"{"provedor":"legado"}"#
        );
        assert_eq!(
            decrypt_map(&fs::read_to_string(&path).unwrap()).unwrap(),
            original
        );
    }

    #[test]
    fn nonce_corrompido_retorna_erro() {
        let envelope =
            r#"{"version":1,"salt_b64":"YWJjZA==","nonce_b64":"YQ==","ciphertext_b64":"YQ=="}"#;
        assert!(decrypt_map(envelope).is_err());
    }

    #[test]
    fn cofre_corrompido_preserva_legado_para_recuperacao() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("secrets.enc");
        let legacy = temp.path().join("secrets.json");
        fs::write(&path, "cofre corrompido").unwrap();
        fs::write(&legacy, r#"{"provedor":"legado"}"#).unwrap();
        assert!(read_all(&path).is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), "cofre corrompido");
        assert_eq!(
            fs::read_to_string(legacy).unwrap(),
            r#"{"provedor":"legado"}"#
        );
    }

    #[test]
    fn importa_sem_sobrescrever_credenciais_existentes() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("secrets.enc");
        let original = BTreeMap::from([("existente".into(), "original".into())]);
        write_all(&path, &original).unwrap();
        let incoming = BTreeMap::from([
            ("existente".into(), "backup".into()),
            ("nova".into(), "nova-chave".into()),
        ]);
        assert_eq!(importar_chaves_em(&path, &incoming).unwrap(), ["nova"]);
        let atual = read_all(&path).unwrap();
        assert_eq!(atual["existente"], "original");
        assert_eq!(atual["nova"], "nova-chave");
    }
}
