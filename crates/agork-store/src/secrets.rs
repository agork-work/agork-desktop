//! Chaves de API guardadas em arquivo local (`~/.agork/secrets.json`) com permissão restrita (`0600`).
//!
//! Evita prompts repetitivos do Keychain do macOS em builds locais não assinados.

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

static LOCK: Mutex<()> = Mutex::new(());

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
            SecretError::Backend(detalhe) => write!(f, "erro no arquivo de chaves: {detalhe}"),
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
    Ok(home.join(".agork").join("secrets.json"))
}

fn read_all(path: &PathBuf) -> Result<BTreeMap<String, String>, SecretError> {
    match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text)
            .map_err(|e| SecretError::Backend(format!("JSON inválido: {e}"))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(e) => Err(SecretError::Backend(e.to_string())),
    }
}

fn write_all(path: &PathBuf, map: &BTreeMap<String, String>) -> Result<(), SecretError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| SecretError::Backend(e.to_string()))?;
    }
    let json =
        serde_json::to_string_pretty(map).map_err(|e| SecretError::Backend(e.to_string()))?;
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
        let temp = std::env::temp_dir().join(format!(
            "agork-secrets-test-{}.json",
            std::process::id()
        ));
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
