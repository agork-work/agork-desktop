//! Persistência do histórico e estado de execuções (`runs`).

use std::collections::HashMap;

use rusqlite::{params, OptionalExtension, Row};

use crate::{Store, StoreResult};

const COLUNAS: &str = "id, workflow_id, workflow_name, project_root, request_text, status, steps, sessions, warnings, error, started_at, finished_at";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunRecord {
    pub id: String,
    pub workflow_id: String,
    pub workflow_name: String,
    pub project_root: String,
    pub request_text: String,
    pub status: String,
    pub steps: usize,
    pub sessions: HashMap<String, String>,
    pub warnings: Vec<String>,
    pub error: Option<String>,
    pub started_at: i64,
    pub finished_at: Option<i64>,
}

impl RunRecord {
    fn do_banco(linha: &Row<'_>) -> rusqlite::Result<Self> {
        let sessions_json: String = linha.get("sessions")?;
        let warnings_json: String = linha.get("warnings")?;
        let steps_raw: i64 = linha.get("steps")?;
        Ok(Self {
            id: linha.get("id")?,
            workflow_id: linha.get("workflow_id")?,
            workflow_name: linha.get("workflow_name")?,
            project_root: linha.get("project_root")?,
            request_text: linha.get("request_text")?,
            status: linha.get("status")?,
            steps: usize::try_from(steps_raw).unwrap_or(0),
            sessions: serde_json::from_str(&sessions_json).unwrap_or_default(),
            warnings: serde_json::from_str(&warnings_json).unwrap_or_default(),
            error: linha.get("error")?,
            started_at: linha.get("started_at")?,
            finished_at: linha.get("finished_at")?,
        })
    }
}

impl Store {
    /// Insere ou atualiza um registro de execução na tabela `runs`.
    pub fn save_run(&self, run: &RunRecord) -> StoreResult<()> {
        let sessions = serde_json::to_string(&run.sessions)?;
        let warnings = serde_json::to_string(&run.warnings)?;
        let steps = i64::try_from(run.steps).unwrap_or(i64::MAX);
        self.conexao().execute(
            "INSERT INTO runs (id, workflow_id, workflow_name, project_root, request_text, status, steps, sessions, warnings, error, started_at, finished_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
             ON CONFLICT(id) DO UPDATE SET
                 status = excluded.status,
                 steps = excluded.steps,
                 sessions = excluded.sessions,
                 warnings = excluded.warnings,
                 error = excluded.error,
                 finished_at = excluded.finished_at",
            params![
                run.id,
                run.workflow_id,
                run.workflow_name,
                run.project_root,
                run.request_text,
                run.status,
                steps,
                sessions,
                warnings,
                run.error,
                run.started_at,
                run.finished_at,
            ],
        )?;
        Ok(())
    }

    /// Busca uma execução pelo `id`.
    pub fn get_run(&self, id: &str) -> StoreResult<Option<RunRecord>> {
        let sql = format!("SELECT {COLUNAS} FROM runs WHERE id = ?1");
        self.conexao()
            .query_row(&sql, [id], RunRecord::do_banco)
            .optional()
            .map_err(Into::into)
    }

    /// Lista execuções recentes, opcionalmente filtradas por `project_root`.
    pub fn list_runs(
        &self,
        project_root: Option<&str>,
        limit: usize,
    ) -> StoreResult<Vec<RunRecord>> {
        let limit_i64 = i64::try_from(limit).unwrap_or(50);
        match project_root {
            Some(root) => {
                let sql = format!(
                    "SELECT {COLUNAS} FROM runs WHERE project_root = ?1 ORDER BY started_at DESC, rowid DESC LIMIT ?2"
                );
                let mut stmt = self.conexao().prepare(&sql)?;
                let rows = stmt
                    .query_map(params![root, limit_i64], RunRecord::do_banco)?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                Ok(rows)
            }
            None => {
                let sql = format!(
                    "SELECT {COLUNAS} FROM runs ORDER BY started_at DESC, rowid DESC LIMIT ?1"
                );
                let mut stmt = self.conexao().prepare(&sql)?;
                let rows = stmt
                    .query_map(params![limit_i64], RunRecord::do_banco)?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                Ok(rows)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn salva_atualiza_e_lista_execucoes() {
        let store = Store::open_in_memory().expect("abre o banco");
        let mut run = RunRecord {
            id: "run-1".into(),
            workflow_id: "wf-1".into(),
            workflow_name: "Fluxo completo".into(),
            project_root: "/tmp/proj".into(),
            request_text: "Criar API".into(),
            status: "running".into(),
            steps: 0,
            sessions: HashMap::new(),
            warnings: Vec::new(),
            error: None,
            started_at: 1_700_000_000,
            finished_at: None,
        };
        store.save_run(&run).expect("salva");
        assert_eq!(store.get_run("run-1").expect("lê"), Some(run.clone()));

        run.status = "completed".into();
        run.steps = 4;
        run.sessions.insert("agente-1".into(), "sessao-xyz".into());
        run.finished_at = Some(1_700_000_050);
        store.save_run(&run).expect("atualiza");

        let lista = store.list_runs(Some("/tmp/proj"), 10).expect("lista");
        assert_eq!(lista, vec![run]);
    }
}
