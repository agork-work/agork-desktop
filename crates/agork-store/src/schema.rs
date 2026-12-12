//! Esquema do banco e migrações versionadas.
//!
//! A versão do esquema fica em `PRAGMA user_version`. A migração de índice `i` em `MIGRACOES`
//! leva o banco da versão `i` para `i + 1`. Cada uma roda numa transação própria, então uma
//! migração que falha não deixa o banco pela metade.

use rusqlite::Connection;

use crate::{StoreError, StoreResult};

/// Migrações em ordem. Nunca altere uma migração já publicada; acrescente uma nova no fim.
const MIGRACOES: &[&str] = &[
    // Versão 1: agentes e workflows.
    //
    // `skills` é um array JSON de nomes. `tool` é nulo enquanto o agente está incompleto.
    // Nós e arestas de `workflows` são JSON (ver `workflows.rs` para o motivo).
    "
    CREATE TABLE agents (
        id         TEXT PRIMARY KEY NOT NULL,
        name       TEXT NOT NULL,
        role       TEXT NOT NULL,
        tool       TEXT,
        model      TEXT NOT NULL,
        skills     TEXT NOT NULL,
        permission TEXT NOT NULL
    );

    CREATE TABLE workflows (
        id         TEXT PRIMARY KEY NOT NULL,
        name       TEXT NOT NULL,
        nodes      TEXT NOT NULL,
        edges      TEXT NOT NULL,
        updated_at INTEGER NOT NULL DEFAULT (CAST(strftime('%s', 'now') AS INTEGER))
    );
    ",
    // Versão 2: configurações do aplicativo em chave e valor (ex.: limite de agentes).
    "
    CREATE TABLE settings (
        key   TEXT PRIMARY KEY NOT NULL,
        value TEXT NOT NULL
    );
    ",
    // Versão 3: nível de raciocínio por agente.
    "ALTER TABLE agents ADD COLUMN effort TEXT NOT NULL DEFAULT 'medium';",
    // Versão 4: histórico e estado de execuções de workflows.
    "
    CREATE TABLE runs (
        id            TEXT PRIMARY KEY NOT NULL,
        workflow_id   TEXT NOT NULL,
        workflow_name TEXT NOT NULL,
        project_root  TEXT NOT NULL,
        request_text  TEXT NOT NULL,
        status        TEXT NOT NULL,
        steps         INTEGER NOT NULL DEFAULT 0,
        sessions      TEXT NOT NULL DEFAULT '{}',
        warnings      TEXT NOT NULL DEFAULT '[]',
        error         TEXT,
        started_at    INTEGER NOT NULL DEFAULT (CAST(strftime('%s', 'now') AS INTEGER)),
        finished_at   INTEGER
    );
    CREATE INDEX idx_runs_project_started ON runs(project_root, started_at DESC);
    ",
];

/// Aplica as migrações que ainda não foram aplicadas neste banco.
pub(crate) fn migrar(conexao: &mut Connection) -> StoreResult<()> {
    let versao: i64 = conexao.pragma_query_value(None, "user_version", |linha| linha.get(0))?;
    let atual = usize::try_from(versao).unwrap_or(0);
    let suportada = MIGRACOES.len();

    if atual > suportada {
        return Err(StoreError::VersaoFutura {
            encontrada: atual,
            suportada,
        });
    }

    for (indice, sql) in MIGRACOES.iter().enumerate().skip(atual) {
        let nova_versao = i64::try_from(indice + 1).unwrap_or(i64::MAX);
        let transacao = conexao.transaction()?;
        transacao.execute_batch(sql)?;
        transacao.pragma_update(None, "user_version", nova_versao)?;
        transacao.commit()?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn banco_novo_fica_na_ultima_versao() {
        let mut conexao = Connection::open_in_memory().expect("abre o banco");
        migrar(&mut conexao).expect("migra");
        let versao: i64 = conexao
            .pragma_query_value(None, "user_version", |linha| linha.get(0))
            .expect("lê a versão");
        assert_eq!(usize::try_from(versao).ok(), Some(MIGRACOES.len()));
    }

    #[test]
    fn migrar_de_novo_nao_falha() {
        let mut conexao = Connection::open_in_memory().expect("abre o banco");
        migrar(&mut conexao).expect("primeira migração");
        migrar(&mut conexao).expect("segunda migração não deve falhar");
    }

    #[test]
    fn versao_futura_e_recusada() {
        let mut conexao = Connection::open_in_memory().expect("abre o banco");
        conexao
            .pragma_update(None, "user_version", 99)
            .expect("define a versão");
        let erro = migrar(&mut conexao).expect_err("deve recusar a versão futura");
        assert!(matches!(
            erro,
            StoreError::VersaoFutura { encontrada: 99, .. }
        ));
    }
}
