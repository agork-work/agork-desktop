//! Erros da camada de persistência.

use std::fmt;

/// Erro ao abrir, migrar, ler ou gravar o banco.
#[derive(Debug)]
pub enum StoreError {
    /// Falha vinda do SQLite.
    Sqlite(rusqlite::Error),
    /// Falha ao converter campos JSON (skills, nós, arestas).
    Json(serde_json::Error),
    /// O banco foi criado por uma versão mais nova do agork.
    VersaoFutura { encontrada: usize, suportada: usize },
    /// Valor gravado no banco que o domínio não reconhece.
    ValorInvalido { campo: &'static str, valor: String },
    /// Outra instância alterou a mesma mensagem desde a última leitura.
    HistoryConflict,
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StoreError::Sqlite(erro) => write!(f, "erro do SQLite: {erro}"),
            StoreError::Json(erro) => write!(f, "erro de JSON: {erro}"),
            StoreError::VersaoFutura {
                encontrada,
                suportada,
            } => write!(
                f,
                "o banco está na versão {encontrada}, mas este agork conhece até a versão {suportada}"
            ),
            StoreError::ValorInvalido { campo, valor } => {
                write!(f, "valor inválido em `{campo}`: {valor:?}")
            }
            StoreError::HistoryConflict => write!(f, "o histórico foi alterado por outra instância"),
        }
    }
}

impl std::error::Error for StoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            StoreError::Sqlite(erro) => Some(erro),
            StoreError::Json(erro) => Some(erro),
            StoreError::VersaoFutura { .. }
            | StoreError::ValorInvalido { .. }
            | StoreError::HistoryConflict => None,
        }
    }
}

impl From<rusqlite::Error> for StoreError {
    fn from(erro: rusqlite::Error) -> Self {
        StoreError::Sqlite(erro)
    }
}

impl From<serde_json::Error> for StoreError {
    fn from(erro: serde_json::Error) -> Self {
        StoreError::Json(erro)
    }
}

/// Resultado das operações de persistência.
pub type StoreResult<T> = Result<T, StoreError>;
