//! Chaves de API guardadas no cofre do sistema (Keychain no macOS, Secret Service no Linux).
//!
//! As chaves nunca são gravadas no banco nem em arquivos do projeto. Este módulo só guarda e
//! devolve o valor; quem chama decide quando usá-lo.

use std::fmt;

const SERVICO: &str = "agork";

#[derive(Debug)]
pub enum SecretError {
    /// Nenhuma chave cadastrada para esta conta.
    NotFound,
    /// Falha do cofre do sistema (ex.: Secret Service indisponível no Linux).
    Backend(String),
}

impl fmt::Display for SecretError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SecretError::NotFound => f.write_str("chave não cadastrada"),
            SecretError::Backend(detalhe) => write!(f, "cofre do sistema indisponível: {detalhe}"),
        }
    }
}

impl std::error::Error for SecretError {}

fn entrada(conta: &str) -> Result<keyring::Entry, SecretError> {
    keyring::Entry::new(SERVICO, conta).map_err(|erro| SecretError::Backend(erro.to_string()))
}

/// Grava (ou substitui) a chave de API de um provedor. Ex.: `conta = "deepseek"`.
pub fn set_api_key(conta: &str, chave: &str) -> Result<(), SecretError> {
    entrada(conta)?
        .set_password(chave)
        .map_err(|erro| SecretError::Backend(erro.to_string()))
}

/// Lê a chave de API de um provedor.
pub fn get_api_key(conta: &str) -> Result<String, SecretError> {
    match entrada(conta)?.get_password() {
        Ok(chave) => Ok(chave),
        Err(keyring::Error::NoEntry) => Err(SecretError::NotFound),
        Err(erro) => Err(SecretError::Backend(erro.to_string())),
    }
}

/// Remove a chave de API de um provedor. Remover algo inexistente não é erro.
pub fn delete_api_key(conta: &str) -> Result<(), SecretError> {
    match entrada(conta)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(erro) => Err(SecretError::Backend(erro.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Once;

    /// Usa o armazenamento simulado do keyring, para que os testes não toquem no chaveiro real.
    fn usar_armazenamento_simulado() {
        static INICIO: Once = Once::new();
        INICIO.call_once(|| {
            keyring::set_default_credential_builder(keyring::mock::default_credential_builder())
        });
    }

    /// Ida e volta no cofre real. Ignorado por padrão: o armazenamento simulado não persiste
    /// entre objetos `Entry`, e o chaveiro real pede permissão ao usuário. Rode com
    /// `cargo test -p agork-store -- --ignored` para validar no Keychain (macOS) ou Secret Service (Linux).
    #[test]
    #[ignore = "usa o cofre real do sistema"]
    fn chave_gravada_volta_igual_no_cofre_real() {
        set_api_key("teste-ida-volta", "sk-123").expect("grava");
        assert_eq!(get_api_key("teste-ida-volta").expect("lê"), "sk-123");
        delete_api_key("teste-ida-volta").expect("limpa");
    }

    #[test]
    fn chave_inexistente_e_not_found() {
        usar_armazenamento_simulado();
        assert!(matches!(
            get_api_key("teste-inexistente"),
            Err(SecretError::NotFound)
        ));
    }

    #[test]
    fn remover_chave_e_idempotente() {
        usar_armazenamento_simulado();
        set_api_key("teste-remover", "sk-456").expect("grava");
        delete_api_key("teste-remover").expect("remove");
        delete_api_key("teste-remover").expect("remover de novo não falha");
        assert!(matches!(
            get_api_key("teste-remover"),
            Err(SecretError::NotFound)
        ));
    }
}
