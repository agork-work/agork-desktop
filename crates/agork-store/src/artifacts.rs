//! Persistência de Artifacts HTML por projeto, versões e agendamentos (#181).

use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::{Store, StoreError, StoreResult};

pub const PROJECT_REPORT_TITLE: &str = "Project report";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtifactRecord {
    pub id: String,
    pub project_root: String,
    /// `"system"` (Project report fixo) ou `"user"`.
    pub kind: String,
    pub title: String,
    pub description: String,
    pub current_version: i64,
    /// `"app"` ou `"custom"`.
    pub theme_mode: String,
    pub instructions: String,
    pub agent_id: Option<String>,
    pub thread_id: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub deleted_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtifactVersionRecord {
    pub artifact_id: String,
    pub version: i64,
    pub content_hash: String,
    pub size: i64,
    /// `"create" | "edit" | "manual_refresh" | "schedule" | "restore"`
    pub source: String,
    pub run_id: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtifactScheduleRecord {
    pub artifact_id: String,
    pub enabled: bool,
    pub frequency: String,
    pub time: String,
    pub weekdays: String,
    pub day_of_month: Option<i64>,
    pub timezone: String,
    pub next_run_at: Option<i64>,
    pub last_run_at: Option<i64>,
    pub last_status: Option<String>,
    pub last_error: Option<String>,
    pub failures: i64,
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn project_report_id(project_root: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in project_root.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("system-project-report-{hash:016x}")
}

impl Store {
    /// Garante que o item fixo `Project report` (`kind = 'system'`) exista para o projeto.
    pub fn ensure_project_report(&self, project_root: &str) -> StoreResult<ArtifactRecord> {
        let id = project_report_id(project_root);
        let now = now_unix();
        self.conexao().execute(
            "INSERT OR IGNORE INTO artifacts (
                id, project_root, kind, title, description, current_version,
                theme_mode, instructions, agent_id, thread_id, created_at, updated_at, deleted_at
            ) VALUES (?1, ?2, 'system', ?3, 'Dashboard do projeto', 1, 'app', '', NULL, NULL, ?4, ?4, NULL)",
            params![id, project_root, PROJECT_REPORT_TITLE, now],
        )?;
        self.get_artifact(&id)?
            .ok_or_else(|| StoreError::ValorInvalido {
                campo: "artifact_id",
                valor: id,
            })
    }

    /// Lista artifacts ativos do projeto com `Project report` sempre em primeiro.
    pub fn list_artifacts(&self, project_root: &str) -> StoreResult<Vec<ArtifactRecord>> {
        self.ensure_project_report(project_root)?;
        let mut stmt = self.conexao().prepare(
            "SELECT id, project_root, kind, title, description, current_version,
                    theme_mode, instructions, agent_id, thread_id, created_at, updated_at, deleted_at
             FROM artifacts
             WHERE project_root = ?1 AND deleted_at IS NULL
             ORDER BY CASE WHEN kind = 'system' THEN 0 ELSE 1 END, updated_at DESC, created_at DESC",
        )?;
        let rows = stmt.query_map(params![project_root], map_artifact)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn get_artifact(&self, artifact_id: &str) -> StoreResult<Option<ArtifactRecord>> {
        self.conexao()
            .query_row(
                "SELECT id, project_root, kind, title, description, current_version,
                        theme_mode, instructions, agent_id, thread_id, created_at, updated_at, deleted_at
                 FROM artifacts
                 WHERE id = ?1",
                params![artifact_id],
                map_artifact,
            )
            .optional()
            .map_err(Into::into)
    }

    /// Registra o artifact. Cada página entra depois, por `add_artifact_version`.
    pub fn create_artifact(&self, artifact: &ArtifactRecord) -> StoreResult<()> {
        self.conexao().execute(
            "INSERT INTO artifacts (
                id, project_root, kind, title, description, current_version,
                theme_mode, instructions, agent_id, thread_id, created_at, updated_at, deleted_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                artifact.id,
                artifact.project_root,
                artifact.kind,
                artifact.title,
                artifact.description,
                artifact.current_version,
                artifact.theme_mode,
                artifact.instructions,
                artifact.agent_id,
                artifact.thread_id,
                artifact.created_at,
                artifact.updated_at,
                artifact.deleted_at,
            ],
        )?;
        Ok(())
    }

    pub fn set_artifact_agent(&self, artifact_id: &str, agent_id: &str) -> StoreResult<()> {
        self.conexao().execute(
            "UPDATE artifacts SET agent_id = ?2 WHERE id = ?1",
            params![artifact_id, agent_id],
        )?;
        Ok(())
    }

    pub fn add_artifact_version(&self, version: &ArtifactVersionRecord) -> StoreResult<()> {
        self.conexao().execute(
            "INSERT INTO artifact_versions (
                artifact_id, version, content_hash, size, source, run_id, created_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                version.artifact_id,
                version.version,
                version.content_hash,
                version.size,
                version.source,
                version.run_id,
                version.created_at,
            ],
        )?;
        self.conexao().execute(
            "UPDATE artifacts SET current_version = ?2, updated_at = ?3 WHERE id = ?1",
            params![version.artifact_id, version.version, version.created_at],
        )?;
        Ok(())
    }

    pub fn list_artifact_versions(
        &self,
        artifact_id: &str,
    ) -> StoreResult<Vec<ArtifactVersionRecord>> {
        let mut stmt = self.conexao().prepare(
            "SELECT artifact_id, version, content_hash, size, source, run_id, created_at
             FROM artifact_versions
             WHERE artifact_id = ?1
             ORDER BY version DESC",
        )?;
        let rows = stmt.query_map(params![artifact_id], |row| {
            Ok(ArtifactVersionRecord {
                artifact_id: row.get(0)?,
                version: row.get(1)?,
                content_hash: row.get(2)?,
                size: row.get(3)?,
                source: row.get(4)?,
                run_id: row.get(5)?,
                created_at: row.get(6)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Exclui (soft-delete) um artifact de usuário. Recusa excluir `kind = 'system'` (`Project report`).
    pub fn delete_artifact(&self, artifact_id: &str) -> StoreResult<()> {
        let Some(existing) = self.get_artifact(artifact_id)? else {
            return Err(StoreError::ValorInvalido {
                campo: "artifact_id",
                valor: artifact_id.to_string(),
            });
        };
        if existing.kind == "system" {
            return Err(StoreError::ValorInvalido {
                campo: "kind",
                valor: "Project report não pode ser excluído".to_string(),
            });
        }
        let now = now_unix();
        self.conexao().execute(
            "UPDATE artifacts SET deleted_at = ?2, updated_at = ?2 WHERE id = ?1",
            params![artifact_id, now],
        )?;
        self.conexao().execute(
            "DELETE FROM artifact_schedules WHERE artifact_id = ?1",
            params![artifact_id],
        )?;
        Ok(())
    }

    pub fn upsert_artifact_schedule(&self, schedule: &ArtifactScheduleRecord) -> StoreResult<()> {
        self.conexao().execute(
            "INSERT INTO artifact_schedules (
                artifact_id, enabled, frequency, time, weekdays, day_of_month,
                timezone, next_run_at, last_run_at, last_status, last_error, failures
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
            ON CONFLICT(artifact_id) DO UPDATE SET
                enabled = excluded.enabled,
                frequency = excluded.frequency,
                time = excluded.time,
                weekdays = excluded.weekdays,
                day_of_month = excluded.day_of_month,
                timezone = excluded.timezone,
                next_run_at = excluded.next_run_at,
                last_run_at = excluded.last_run_at,
                last_status = excluded.last_status,
                last_error = excluded.last_error,
                failures = excluded.failures",
            params![
                schedule.artifact_id,
                i64::from(schedule.enabled),
                schedule.frequency,
                schedule.time,
                schedule.weekdays,
                schedule.day_of_month,
                schedule.timezone,
                schedule.next_run_at,
                schedule.last_run_at,
                schedule.last_status,
                schedule.last_error,
                schedule.failures,
            ],
        )?;
        Ok(())
    }
}

fn map_artifact(row: &rusqlite::Row<'_>) -> rusqlite::Result<ArtifactRecord> {
    Ok(ArtifactRecord {
        id: row.get(0)?,
        project_root: row.get(1)?,
        kind: row.get(2)?,
        title: row.get(3)?,
        description: row.get(4)?,
        current_version: row.get(5)?,
        theme_mode: row.get(6)?,
        instructions: row.get(7)?,
        agent_id: row.get(8)?,
        thread_id: row.get(9)?,
        created_at: row.get(10)?,
        updated_at: row.get(11)?,
        deleted_at: row.get(12)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_report_is_always_first_and_cannot_be_deleted() {
        let store = Store::open_in_memory().expect("store");
        let list = store.list_artifacts("/tmp/proj").expect("list");
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].kind, "system");
        assert_eq!(list[0].title, PROJECT_REPORT_TITLE);

        // Recusa exclusão do Project report
        assert!(store.delete_artifact(&list[0].id).is_err());

        // Artifact de usuário aparece depois do Project report
        let user_art = ArtifactRecord {
            id: "art-1".to_string(),
            project_root: "/tmp/proj".to_string(),
            kind: "user".to_string(),
            title: "Resumo semanal de PRs".to_string(),
            description: "PRs dos últimos 7 dias".to_string(),
            current_version: 0,
            theme_mode: "app".to_string(),
            instructions: "Listar PRs".to_string(),
            agent_id: Some("analista".to_string()),
            thread_id: Some("thread-1".to_string()),
            created_at: 100,
            updated_at: 200,
            deleted_at: None,
        };
        let v1 = ArtifactVersionRecord {
            artifact_id: "art-1".to_string(),
            version: 1,
            content_hash: "abc123".to_string(),
            size: 512,
            source: "create".to_string(),
            run_id: Some("run-1".to_string()),
            created_at: 100,
        };
        store.create_artifact(&user_art).expect("create");
        let criado = store.get_artifact("art-1").expect("get").expect("existe");
        assert_eq!(criado.current_version, 0);
        assert!(store
            .list_artifact_versions("art-1")
            .expect("versions")
            .is_empty());
        store.add_artifact_version(&v1).expect("v1");
        store
            .set_artifact_agent("art-1", "escritor")
            .expect("agente");
        let criado = store.get_artifact("art-1").expect("get").expect("existe");
        assert_eq!(criado.current_version, 1);
        assert_eq!(criado.agent_id.as_deref(), Some("escritor"));

        let list = store.list_artifacts("/tmp/proj").expect("list");
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].kind, "system");
        assert_eq!(list[1].id, "art-1");

        // Nova versão atualiza current_version
        let v2 = ArtifactVersionRecord {
            artifact_id: "art-1".to_string(),
            version: 2,
            content_hash: "def456".to_string(),
            size: 768,
            source: "edit".to_string(),
            run_id: Some("run-2".to_string()),
            created_at: 300,
        };
        store.add_artifact_version(&v2).expect("v2");
        let versions = store.list_artifact_versions("art-1").expect("versions");
        assert_eq!(versions.len(), 2);
        assert_eq!(versions[0].version, 2);

        // Exclusão de artifact de usuário funciona
        store.delete_artifact("art-1").expect("delete");
        let list = store.list_artifacts("/tmp/proj").expect("list");
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].kind, "system");
    }
}
