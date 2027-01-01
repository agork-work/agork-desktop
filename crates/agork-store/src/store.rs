//! Abertura do banco e conexão compartilhada pelos repositórios de agentes e workflows.

use std::path::Path;

use rusqlite::Connection;

use crate::schema;
use crate::StoreResult;

/// Banco SQLite do agork. Guarda agentes e workflows.
pub struct Store {
    conexao: Connection,
}

impl Store {
    /// Abre o arquivo do banco (criando-o se não existir), ativa WAL e chaves estrangeiras
    /// e aplica as migrações pendentes.
    pub fn open(caminho: impl AsRef<Path>) -> StoreResult<Store> {
        let mut conexao = Connection::open(caminho)?;
        conexao.pragma_update(None, "journal_mode", "WAL")?;
        conexao.pragma_update(None, "foreign_keys", true)?;
        schema::migrar(&mut conexao)?;
        Ok(Store { conexao })
    }

    /// Abre um banco em memória, descartado ao fim do uso. Útil em testes.
    pub fn open_in_memory() -> StoreResult<Store> {
        let mut conexao = Connection::open_in_memory()?;
        conexao.pragma_update(None, "foreign_keys", true)?;
        schema::migrar(&mut conexao)?;
        Ok(Store { conexao })
    }

    /// Executa uma operação inteira em uma transação. Erros descartam todas as gravações.
    pub fn transacao<T, E: From<crate::StoreError>>(
        &self,
        operacao: impl FnOnce(&Self) -> Result<T, E>,
    ) -> Result<T, E> {
        let tx = self
            .conexao
            .unchecked_transaction()
            .map_err(crate::StoreError::from)?;
        let resultado = operacao(self)?;
        tx.commit().map_err(crate::StoreError::from)?;
        Ok(resultado)
    }

    pub(crate) fn conexao(&self) -> &Connection {
        &self.conexao
    }

    pub(crate) fn conexao_mut(&mut self) -> &mut Connection {
        &mut self.conexao
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chaves_estrangeiras_ficam_ativas() {
        let store = Store::open_in_memory().expect("abre o banco em memória");
        let ativo: i64 = store
            .conexao()
            .query_row("PRAGMA foreign_keys", [], |linha| linha.get(0))
            .expect("consulta o pragma");
        assert_eq!(ativo, 1);
    }

    #[test]
    fn arquivo_em_disco_usa_wal() {
        let dir = tempfile::tempdir().expect("cria diretório temporário");
        let store = Store::open(dir.path().join("agork.db")).expect("abre o arquivo");
        let modo: String = store
            .conexao()
            .query_row("PRAGMA journal_mode", [], |linha| linha.get(0))
            .expect("consulta o pragma");
        assert_eq!(modo, "wal");
    }

    #[test]
    fn reabrir_o_mesmo_arquivo_nao_falha_e_mantem_os_dados() {
        use agork_core::Agent;

        let dir = tempfile::tempdir().expect("cria diretório temporário");
        let caminho = dir.path().join("agork.db");
        let agente = Agent::new("Persistente");

        let store = Store::open(&caminho).expect("primeira abertura");
        store.save_agent(&agente).expect("salva");
        drop(store);

        let reaberto = Store::open(&caminho).expect("segunda abertura não deve falhar");
        assert_eq!(reaberto.get_agent(&agente.id).expect("lê"), Some(agente));
    }
}
