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
    // Versão 5: conversas, mensagens individuais paginadas e diffs deduplicados por hash (#99, #100).
    "
    CREATE TABLE conversations (
        id           TEXT PRIMARY KEY NOT NULL,
        kind         TEXT NOT NULL,
        title        TEXT NOT NULL DEFAULT '',
        project_root TEXT,
        updated_at   INTEGER NOT NULL DEFAULT (CAST(strftime('%s', 'now') AS INTEGER))
    );
    CREATE INDEX idx_conversations_kind_updated ON conversations(kind, updated_at DESC);

    CREATE TABLE messages (
        id              TEXT PRIMARY KEY NOT NULL,
        conversation_id TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
        seq             INTEGER NOT NULL,
        role            TEXT NOT NULL,
        payload         TEXT NOT NULL,
        created_at      INTEGER NOT NULL DEFAULT (CAST(strftime('%s', 'now') AS INTEGER))
    );
    CREATE INDEX idx_messages_conv_seq ON messages(conversation_id, seq DESC);

    CREATE TABLE content_blobs (
        hash    TEXT PRIMARY KEY NOT NULL,
        content TEXT NOT NULL
    );

    CREATE TABLE message_diffs (
        message_id    TEXT NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
        file_path     TEXT NOT NULL,
        added_lines   INTEGER NOT NULL DEFAULT 0,
        removed_lines INTEGER NOT NULL DEFAULT 0,
        before_hash   TEXT REFERENCES content_blobs(hash),
        after_hash    TEXT REFERENCES content_blobs(hash),
        PRIMARY KEY (message_id, file_path)
    );
    ",
    // Versão 6: marcadores sobrevivem à exclusão de conversas migradas.
    "
    CREATE TABLE history_migrations (
        source_id TEXT PRIMARY KEY NOT NULL
    );
    ",
    // Versão 7: resultados do Quality Gate e verificações individuais.
    "
    CREATE TABLE quality_gates (
        id TEXT PRIMARY KEY NOT NULL, project_root TEXT NOT NULL, repo_path TEXT NOT NULL,
        branch TEXT, thread_id TEXT, run_id TEXT, trigger TEXT NOT NULL, status TEXT NOT NULL,
        fingerprint TEXT, stale INTEGER NOT NULL DEFAULT 0, changed_during TEXT NOT NULL DEFAULT '[]', request_json TEXT,
        started_at INTEGER NOT NULL, finished_at INTEGER
    );
    CREATE INDEX idx_quality_gates_project ON quality_gates(project_root, started_at DESC);
    CREATE TABLE quality_checks (
        gate_id TEXT NOT NULL REFERENCES quality_gates(id) ON DELETE CASCADE,
        check_id TEXT NOT NULL, label TEXT NOT NULL, kind TEXT NOT NULL, status TEXT NOT NULL,
        exit_code INTEGER, duration_ms INTEGER NOT NULL, output TEXT NOT NULL,
        PRIMARY KEY(gate_id, check_id)
    );
    ",
    // Versão 8: ciclos de correção do Quality Gate.
    "
    ALTER TABLE quality_gates ADD COLUMN origin_run_id TEXT;
    ALTER TABLE quality_gates ADD COLUMN attempt INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE quality_gates ADD COLUMN fix_run_id TEXT;
    CREATE TABLE quality_fix_cycles (
        origin_run_id TEXT NOT NULL, project_root TEXT NOT NULL, root TEXT NOT NULL,
        attempt INTEGER NOT NULL, state TEXT NOT NULL, agent_id TEXT NOT NULL, fix_run_id TEXT, gate_id TEXT,
        fingerprint TEXT, error_signature TEXT, tokens_input INTEGER NOT NULL DEFAULT 0,
        tokens_output INTEGER NOT NULL DEFAULT 0, accepted_by TEXT, detail TEXT, updated_at INTEGER NOT NULL,
        PRIMARY KEY(origin_run_id, root)
    );
    CREATE TABLE quality_fix_files (
        origin_run_id TEXT NOT NULL, attempt INTEGER NOT NULL, path TEXT NOT NULL,
        before_hash TEXT REFERENCES content_blobs(hash), after_hash TEXT REFERENCES content_blobs(hash),
        PRIMARY KEY(origin_run_id, attempt, path)
    );
    ",
    // Versão 9: Artifacts HTML por projeto, versões e agendamentos (#181).
    "
    CREATE TABLE artifacts (
        id              TEXT PRIMARY KEY NOT NULL,
        project_root    TEXT NOT NULL,
        kind            TEXT NOT NULL DEFAULT 'user',
        title           TEXT NOT NULL,
        description     TEXT NOT NULL DEFAULT '',
        current_version INTEGER NOT NULL DEFAULT 1,
        theme_mode      TEXT NOT NULL DEFAULT 'app',
        instructions    TEXT NOT NULL DEFAULT '',
        agent_id        TEXT,
        thread_id       TEXT,
        created_at      INTEGER NOT NULL,
        updated_at      INTEGER NOT NULL,
        deleted_at      INTEGER
    );
    CREATE INDEX idx_artifacts_project ON artifacts(project_root, deleted_at, updated_at DESC);

    CREATE TABLE artifact_versions (
        artifact_id  TEXT NOT NULL REFERENCES artifacts(id) ON DELETE CASCADE,
        version      INTEGER NOT NULL,
        content_hash TEXT NOT NULL,
        size         INTEGER NOT NULL DEFAULT 0,
        source       TEXT NOT NULL,
        run_id       TEXT,
        created_at   INTEGER NOT NULL,
        PRIMARY KEY (artifact_id, version)
    );

    CREATE TABLE artifact_schedules (
        artifact_id  TEXT PRIMARY KEY NOT NULL REFERENCES artifacts(id) ON DELETE CASCADE,
        enabled      INTEGER NOT NULL DEFAULT 0,
        frequency    TEXT NOT NULL,
        time         TEXT NOT NULL,
        weekdays     TEXT NOT NULL DEFAULT '[]',
        day_of_month INTEGER,
        timezone     TEXT NOT NULL DEFAULT 'UTC',
        next_run_at  INTEGER,
        last_run_at  INTEGER,
        last_status  TEXT,
        last_error   TEXT,
        failures     INTEGER NOT NULL DEFAULT 0
    );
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
    fn migra_banco_existente_preservando_configuracoes() {
        let mut conexao = Connection::open_in_memory().unwrap();
        for sql in &MIGRACOES[..6] {
            conexao.execute_batch(sql).unwrap();
        }
        conexao.pragma_update(None, "user_version", 6).unwrap();
        conexao
            .execute(
                "INSERT INTO settings (key, value) VALUES ('existing', 'value')",
                [],
            )
            .unwrap();
        migrar(&mut conexao).unwrap();
        let value: String = conexao
            .query_row("SELECT value FROM settings WHERE key='existing'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(value, "value");
        conexao
            .execute("SELECT id FROM quality_gates LIMIT 0", [])
            .unwrap();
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
