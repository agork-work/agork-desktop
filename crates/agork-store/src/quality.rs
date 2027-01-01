use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::{Store, StoreResult};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QualityCheckRecord {
    pub check_id: String,
    pub label: String,
    pub kind: String,
    pub status: String,
    pub exit_code: Option<i32>,
    pub duration_ms: u64,
    pub output: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QualityGateRecord {
    pub id: String,
    pub project_root: String,
    pub repo_path: String,
    pub branch: Option<String>,
    pub thread_id: Option<String>,
    pub run_id: Option<String>,
    pub trigger: String,
    pub status: String,
    pub fingerprint: Option<String>,
    pub request: Option<serde_json::Value>,
    pub origin_run_id: Option<String>,
    pub attempt: u32,
    pub fix_run_id: Option<String>,
    pub stale: bool,
    pub changed_during: Vec<String>,
    pub started_at: i64,
    pub finished_at: Option<i64>,
    pub checks: Vec<QualityCheckRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QualityFixCycle {
    pub origin_run_id: String,
    pub project_root: String,
    pub root: String,
    pub attempt: u32,
    pub state: String,
    pub agent_id: String,
    pub fix_run_id: Option<String>,
    pub gate_id: Option<String>,
    pub fingerprint: Option<String>,
    pub error_signature: Option<String>,
    pub tokens_input: u64,
    pub tokens_output: u64,
    pub accepted_by: Option<String>,
    pub detail: Option<String>,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QualityFixFile {
    pub attempt: u32,
    pub path: String,
    pub original: Option<String>,
    pub updated: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QualityGateSummary {
    #[serde(skip)]
    pub content_checked_at: i64,
    pub id: String,
    pub project_root: String,
    pub repo_path: String,
    pub branch: Option<String>,
    pub current_branch: Option<String>,
    pub thread_id: Option<String>,
    pub origin_run_id: Option<String>,
    pub trigger: String,
    pub status: String,
    pub fingerprint: Option<String>,
    pub stale: bool,
    pub started_at: i64,
    pub finished_at: Option<i64>,
    pub changed: bool,
    pub attempt: u32,
    pub fix_state: Option<String>,
    pub fix_gate_id: Option<String>,
    pub auto_fix_enabled: bool,
    pub tokens: u64,
    pub checks: Vec<QualityCheckSummary>,
    pub first_error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QualityCheckSummary {
    pub kind: String,
    pub label: String,
    pub status: String,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QualityReportStats {
    pub deliveries: usize,
    pub first_pass: usize,
    pub incomplete: usize,
    pub rate: Option<usize>,
    pub failures: std::collections::BTreeMap<String, usize>,
    pub resolved: usize,
    pub tokens: u64,
}

impl Store {
    pub fn quality_report_stats(&self, root: &str) -> StoreResult<QualityReportStats> {
        use std::collections::{BTreeMap, HashSet};
        let mut stats = QualityReportStats::default();
        let mut groups: BTreeMap<String, (bool, bool)> = BTreeMap::new();
        let mut changed = HashSet::new();
        let mut stmt = self.conexao().prepare(
            "SELECT g.id,g.origin_run_id,g.status,g.request_json,c.state,c.attempt,c.tokens_input,c.tokens_output
             FROM quality_gates g LEFT JOIN quality_fix_cycles c ON c.origin_run_id=g.origin_run_id AND c.root=g.repo_path
             WHERE g.project_root=?1 AND g.trigger='delivery'"
        )?;
        let rows = stmt.query_map(params![root], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, Option<u32>>(5)?.unwrap_or(0),
                r.get::<_, Option<i64>>(6)?.unwrap_or(0),
                r.get::<_, Option<i64>>(7)?.unwrap_or(0),
            ))
        })?;
        for row in rows {
            let (id, origin, status, request, state, attempt, input, output) = row?;
            let has_changes = request
                .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
                .and_then(|v| {
                    v.get("changedFiles")
                        .and_then(|v| v.as_array())
                        .map(|a| !a.is_empty())
                })
                .unwrap_or(false);
            if !has_changes {
                continue;
            }
            changed.insert(id.clone());
            let group = groups.entry(origin.unwrap_or(id)).or_insert((true, false));
            group.0 &= status == "passed";
            group.1 |= !matches!(status.as_str(), "passed" | "failed");
            if state.as_deref() == Some("passed") && attempt > 0 {
                stats.resolved += 1;
            }
            stats.tokens = stats
                .tokens
                .saturating_add(input.max(0) as u64)
                .saturating_add(output.max(0) as u64);
        }
        let mut stmt = self.conexao().prepare(
            "SELECT c.gate_id,c.kind FROM quality_checks c JOIN quality_gates g ON g.id=c.gate_id
             WHERE g.project_root=?1 AND g.trigger='delivery' AND c.status IN ('failed','timed_out')"
        )?;
        for row in stmt.query_map(params![root], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })? {
            let (id, kind) = row?;
            if changed.contains(&id) {
                *stats.failures.entry(kind).or_default() += 1;
            }
        }
        stats.deliveries = groups.len();
        stats.incomplete = groups
            .values()
            .filter(|(_, incomplete)| *incomplete)
            .count();
        stats.first_pass = groups
            .values()
            .filter(|(passed, incomplete)| *passed && !*incomplete)
            .count();
        let valid = stats.deliveries - stats.incomplete;
        if valid >= 5 {
            stats.rate = Some((stats.first_pass * 100 + valid / 2) / valid);
        }
        Ok(stats)
    }
    pub fn quality_gate_overview(&self, roots: &[String]) -> StoreResult<Vec<QualityGateSummary>> {
        let mut result = Vec::new();
        let mut gates = self.conexao().prepare(
            "WITH ranked AS (
              SELECT *, ROW_NUMBER() OVER (PARTITION BY thread_id,repo_path,trigger ORDER BY started_at DESC,id DESC) AS thread_rank,
                ROW_NUMBER() OVER (PARTITION BY repo_path,branch,trigger ORDER BY started_at DESC,id DESC) AS repo_rank,
                ROW_NUMBER() OVER (ORDER BY started_at DESC,id DESC) AS history_rank
              FROM quality_gates WHERE project_root=?1
             )
             SELECT g.id,g.project_root,g.repo_path,g.branch,g.thread_id,g.origin_run_id,g.trigger,g.status,
             g.fingerprint,g.stale,g.started_at,g.finished_at,g.request_json,g.attempt,c.state,c.tokens_input,c.tokens_output,c.attempt,c.gate_id,c.fingerprint,c.updated_at
             FROM ranked g LEFT JOIN quality_fix_cycles c ON c.origin_run_id=g.origin_run_id AND c.root=g.repo_path
             WHERE g.thread_rank=1 OR g.repo_rank=1 OR g.history_rank<=20 OR g.id=c.gate_id
             ORDER BY g.started_at DESC,g.id DESC"
        )?;
        let mut checks = self.conexao().prepare(
            "SELECT check_id,label,kind,status,exit_code,duration_ms,
             CASE WHEN status IN ('failed','timed_out','unavailable') THEN substr(output,1,3000) ELSE '' END
             FROM quality_checks WHERE gate_id=?1 ORDER BY rowid"
        )?;
        for root in roots {
            let auto_fix_enabled = self
                .setting(&format!("quality.preferences:{root}"))?
                .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
                .and_then(|v| v.get("autoFixEnabled").and_then(|v| v.as_bool()))
                .unwrap_or(true);
            let rows = gates.query_map(params![root], |r| {
                let request: Option<String> = r.get(12)?;
                let changed = request
                    .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
                    .and_then(|v| {
                        v.get("changedFiles")
                            .and_then(|v| v.as_array())
                            .map(|a| !a.is_empty())
                    })
                    .unwrap_or(false);
                let input = r.get::<_, Option<i64>>(15)?.unwrap_or(0).max(0) as u64;
                let output = r.get::<_, Option<i64>>(16)?.unwrap_or(0).max(0) as u64;
                Ok(QualityGateSummary {
                    content_checked_at: r
                        .get::<_, Option<i64>>(20)?
                        .unwrap_or(r.get::<_, Option<i64>>(11)?.unwrap_or(0)),
                    id: r.get(0)?,
                    project_root: r.get(1)?,
                    repo_path: r.get(2)?,
                    branch: r.get(3)?,
                    current_branch: None,
                    thread_id: r.get(4)?,
                    origin_run_id: r.get(5)?,
                    trigger: r.get(6)?,
                    status: r.get(7)?,
                    fingerprint: r.get::<_, Option<String>>(19)?.or(r.get(8)?),
                    stale: r.get(9)?,
                    started_at: r.get(10)?,
                    finished_at: r.get(11)?,
                    changed,
                    attempt: r
                        .get::<_, u32>(13)?
                        .max(r.get::<_, Option<u32>>(17)?.unwrap_or(0)),
                    fix_state: r.get(14)?,
                    fix_gate_id: r.get(18)?,
                    auto_fix_enabled,
                    tokens: input.saturating_add(output),
                    checks: Vec::new(),
                    first_error: None,
                })
            })?;
            for row in rows {
                let mut gate = row?;
                let rows = checks.query_map(params![gate.id], |r| {
                    Ok((
                        QualityCheckSummary {
                            label: r.get(1)?,
                            kind: r.get(2)?,
                            status: r.get(3)?,
                            duration_ms: r.get::<_, i64>(5)?.max(0) as u64,
                        },
                        r.get::<_, String>(6)?,
                    ))
                })?;
                for row in rows {
                    let (check, output) = row?;
                    if gate.first_error.is_none() {
                        gate.first_error = output
                            .lines()
                            .map(str::trim)
                            .find(|s| !s.is_empty())
                            .map(str::to_owned);
                    }
                    gate.checks.push(check);
                }
                result.push(gate);
            }
        }
        Ok(result)
    }
    pub fn save_quality_fix_file(&self, origin: &str, file: &QualityFixFile) -> StoreResult<()> {
        let before = file
            .original
            .as_deref()
            .map(|s| self.save_content_blob(s))
            .transpose()?;
        let after = file
            .updated
            .as_deref()
            .map(|s| self.save_content_blob(s))
            .transpose()?;
        self.conexao().execute(
            "INSERT OR REPLACE INTO quality_fix_files (origin_run_id,attempt,path,before_hash,after_hash) VALUES (?1,?2,?3,?4,?5)",
            params![origin, file.attempt, file.path, before, after],
        )?;
        Ok(())
    }

    pub fn get_quality_fix_files(&self, origin: &str) -> StoreResult<Vec<QualityFixFile>> {
        let mut stmt = self.conexao().prepare(
            "SELECT f.attempt,f.path,b.content,a.content FROM quality_fix_files f
             LEFT JOIN content_blobs b ON b.hash=f.before_hash LEFT JOIN content_blobs a ON a.hash=f.after_hash
             WHERE f.origin_run_id=?1 ORDER BY f.attempt,f.path",
        )?;
        let rows = stmt.query_map(params![origin], |r| {
            Ok(QualityFixFile {
                attempt: r.get(0)?,
                path: r.get(1)?,
                original: r.get(2)?,
                updated: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }
    pub fn save_quality_fix_cycle(&self, cycle: &QualityFixCycle) -> StoreResult<()> {
        self.conexao().execute(
            "INSERT INTO quality_fix_cycles (origin_run_id,project_root,root,attempt,state,fix_run_id,gate_id,fingerprint,error_signature,tokens_input,tokens_output,accepted_by,detail,updated_at,agent_id)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)
             ON CONFLICT(origin_run_id,root) DO UPDATE SET attempt=excluded.attempt,state=excluded.state,fix_run_id=excluded.fix_run_id,
             gate_id=excluded.gate_id,fingerprint=excluded.fingerprint,error_signature=excluded.error_signature,
             tokens_input=excluded.tokens_input,tokens_output=excluded.tokens_output,accepted_by=excluded.accepted_by,
             detail=excluded.detail,updated_at=excluded.updated_at",
            params![cycle.origin_run_id,cycle.project_root,cycle.root,cycle.attempt,cycle.state,cycle.fix_run_id,cycle.gate_id,
                cycle.fingerprint,cycle.error_signature,i64::try_from(cycle.tokens_input).unwrap_or(i64::MAX),i64::try_from(cycle.tokens_output).unwrap_or(i64::MAX),cycle.accepted_by,cycle.detail,cycle.updated_at,cycle.agent_id],
        )?;
        Ok(())
    }

    pub fn get_quality_fix_cycle(&self, origin: &str) -> StoreResult<Option<QualityFixCycle>> {
        self.get_quality_fix_cycle_for_root(origin, None)
    }

    pub fn get_quality_fix_cycle_for_root(
        &self,
        origin: &str,
        root: Option<&str>,
    ) -> StoreResult<Option<QualityFixCycle>> {
        Ok(self.conexao().query_row(
            "SELECT origin_run_id,project_root,root,attempt,state,fix_run_id,gate_id,fingerprint,error_signature,tokens_input,tokens_output,accepted_by,detail,updated_at,agent_id
             FROM quality_fix_cycles WHERE origin_run_id=?1 AND (?2 IS NULL OR root=?2) ORDER BY updated_at DESC LIMIT 1", params![origin, root], |r| Ok(QualityFixCycle {
                origin_run_id:r.get(0)?,project_root:r.get(1)?,root:r.get(2)?,attempt:r.get(3)?,state:r.get(4)?,
                fix_run_id:r.get(5)?,gate_id:r.get(6)?,fingerprint:r.get(7)?,error_signature:r.get(8)?,
                tokens_input:r.get::<_,i64>(9)?.max(0) as u64,tokens_output:r.get::<_,i64>(10)?.max(0) as u64,accepted_by:r.get(11)?,detail:r.get(12)?,updated_at:r.get(13)?,agent_id:r.get(14)?,
             })
        ).optional()?)
    }

    pub fn quality_fix_attempts(&self, origin: &str) -> StoreResult<u32> {
        Ok(self.conexao().query_row(
            "SELECT COALESCE(MAX(attempt),0) FROM quality_fix_cycles WHERE origin_run_id=?1",
            params![origin],
            |r| r.get(0),
        )?)
    }

    pub fn interrupt_quality_fix_cycles(&self) -> StoreResult<()> {
        self.conexao().execute("UPDATE quality_fix_cycles SET state='interrupted' WHERE state IN ('fixing','verifying')", [])?;
        Ok(())
    }

    pub fn save_quality_gate(&mut self, gate: &QualityGateRecord) -> StoreResult<()> {
        let tx = self.conexao_mut().transaction()?;
        tx.execute(
            "INSERT INTO quality_gates (id, project_root, repo_path, branch, thread_id, run_id, trigger, status, fingerprint, started_at, finished_at, stale, changed_during, request_json, origin_run_id, attempt, fix_run_id)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17)
             ON CONFLICT(id) DO UPDATE SET status=excluded.status, fingerprint=excluded.fingerprint, finished_at=excluded.finished_at,
               stale=excluded.stale, changed_during=excluded.changed_during",
            params![gate.id, gate.project_root, gate.repo_path, gate.branch, gate.thread_id, gate.run_id, gate.trigger,
                gate.status, gate.fingerprint, gate.started_at, gate.finished_at, gate.stale,
                serde_json::to_string(&gate.changed_during).unwrap_or_else(|_| "[]".into()),
                gate.request.as_ref().map(ToString::to_string), gate.origin_run_id, gate.attempt, gate.fix_run_id],
        )?;
        for check in &gate.checks {
            tx.execute(
                "INSERT INTO quality_checks (gate_id, check_id, label, kind, status, exit_code, duration_ms, output)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8)
                 ON CONFLICT(gate_id, check_id) DO UPDATE SET status=excluded.status, exit_code=excluded.exit_code,
                   duration_ms=excluded.duration_ms, output=excluded.output",
                params![gate.id, check.check_id, check.label, check.kind, check.status, check.exit_code,
                    i64::try_from(check.duration_ms).unwrap_or(i64::MAX), check.output],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn get_quality_gate(&self, id: &str) -> StoreResult<Option<QualityGateRecord>> {
        let gate = self.conexao().query_row(
            "SELECT id,project_root,repo_path,branch,thread_id,run_id,trigger,status,fingerprint,started_at,finished_at,stale,changed_during,request_json,origin_run_id,attempt,fix_run_id
             FROM quality_gates WHERE id=?1", params![id], |row| Ok(QualityGateRecord {
                id: row.get(0)?, project_root: row.get(1)?, repo_path: row.get(2)?, branch: row.get(3)?,
                thread_id: row.get(4)?, run_id: row.get(5)?, trigger: row.get(6)?, status: row.get(7)?,
                fingerprint: row.get(8)?,
                request: row.get::<_, Option<String>>(13)?.and_then(|raw| serde_json::from_str(&raw).ok()),
                origin_run_id: row.get(14)?, attempt: row.get(15)?, fix_run_id: row.get(16)?, started_at: row.get(9)?, finished_at: row.get(10)?, stale: row.get(11)?,
                changed_during: serde_json::from_str(&row.get::<_, String>(12)?).unwrap_or_default(), checks: Vec::new(),
            }),
        ).optional()?;
        let Some(mut gate) = gate else {
            return Ok(None);
        };
        let mut stmt = self.conexao().prepare(
            "SELECT check_id,label,kind,status,exit_code,duration_ms,output FROM quality_checks WHERE gate_id=?1 ORDER BY rowid"
        )?;
        let rows = stmt.query_map(params![id], |row| {
            Ok(QualityCheckRecord {
                check_id: row.get(0)?,
                label: row.get(1)?,
                kind: row.get(2)?,
                status: row.get(3)?,
                exit_code: row.get(4)?,
                duration_ms: row.get::<_, i64>(5)?.max(0) as u64,
                output: row.get(6)?,
            })
        })?;
        for row in rows {
            gate.checks.push(row?);
        }
        Ok(Some(gate))
    }

    pub fn list_quality_gates(
        &self,
        root: &str,
        thread: Option<&str>,
        limit: usize,
    ) -> StoreResult<Vec<QualityGateRecord>> {
        let mut stmt = self.conexao().prepare(
            "SELECT id FROM quality_gates WHERE project_root=?1 AND (?2 IS NULL OR thread_id=?2)
             ORDER BY started_at DESC, id DESC LIMIT ?3",
        )?;
        let ids = stmt
            .query_map(params![root, thread, limit.clamp(1, 200) as i64], |row| {
                row.get::<_, String>(0)
            })?
            .collect::<Result<Vec<_>, _>>()?;
        ids.into_iter()
            .filter_map(|id| self.get_quality_gate(&id).transpose())
            .collect()
    }

    pub fn invalidate_unfingerprinted_quality_gates(&self, project_root: &str) -> StoreResult<()> {
        self.conexao().execute(
            "UPDATE quality_gates SET stale=1 WHERE project_root=?1 AND fingerprint IS NULL AND finished_at IS NOT NULL",
            params![project_root],
        )?;
        Ok(())
    }

    pub fn cancel_interrupted_quality_gates(&mut self, now: i64) -> StoreResult<()> {
        let tx = self.conexao_mut().transaction()?;
        tx.execute("UPDATE quality_checks SET status='cancelled' WHERE status IN ('queued','running') AND gate_id IN
            (SELECT id FROM quality_gates WHERE status='running')", [])?;
        tx.execute(
            "UPDATE quality_gates SET status='cancelled',finished_at=?1 WHERE status='running'",
            params![now],
        )?;
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_fix_attempts_usage_and_diffs_on_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("quality.db");
        let cycle = QualityFixCycle {
            origin_run_id: "origin".into(),
            project_root: "/project".into(),
            root: "/project".into(),
            attempt: 2,
            state: "fixing".into(),
            agent_id: "agent".into(),
            fix_run_id: Some("fix".into()),
            gate_id: Some("gate".into()),
            fingerprint: Some("hash".into()),
            error_signature: Some("error".into()),
            tokens_input: 100,
            tokens_output: 25,
            accepted_by: None,
            detail: None,
            updated_at: 1,
        };
        {
            let store = Store::open(&path).unwrap();
            store.save_quality_fix_cycle(&cycle).unwrap();
            let mut other = cycle.clone();
            other.root = "/project/other".into();
            other.attempt = 3;
            store.save_quality_fix_cycle(&other).unwrap();
            store
                .save_quality_fix_file(
                    "origin",
                    &QualityFixFile {
                        attempt: 2,
                        path: "src/main.rs".into(),
                        original: Some("old".into()),
                        updated: Some("new".into()),
                    },
                )
                .unwrap();
        }
        let store = Store::open(&path).unwrap();
        store.interrupt_quality_fix_cycles().unwrap();
        let restored = store
            .get_quality_fix_cycle_for_root("origin", Some("/project"))
            .unwrap()
            .unwrap();
        assert_eq!(restored.state, "interrupted");
        assert_eq!(restored.attempt, 2);
        assert_eq!(restored.tokens_input, 100);
        assert_eq!(store.quality_fix_attempts("origin").unwrap(), 3);
        assert_eq!(
            store
                .get_quality_fix_cycle_for_root("origin", Some("/project/other"))
                .unwrap()
                .unwrap()
                .attempt,
            3
        );
        let files = store.get_quality_fix_files("origin").unwrap();
        assert_eq!(files[0].updated.as_deref(), Some("new"));
        assert!(store.get_quality_fix_files("another").unwrap().is_empty());
    }

    #[test]
    fn persists_results_and_cancels_interrupted_runs_on_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("quality.db");
        let gate = QualityGateRecord {
            id: "gate".into(),
            project_root: "/project".into(),
            repo_path: "/project".into(),
            branch: None,
            thread_id: Some("thread".into()),
            run_id: Some("run".into()),
            trigger: "delivery".into(),
            status: "running".into(),
            fingerprint: Some("hash".into()),
            request: Some(serde_json::json!({"root": "/project", "trigger": "delivery"})),
            origin_run_id: Some("run".into()),
            attempt: 0,
            fix_run_id: None,
            stale: false,
            changed_during: vec![],
            started_at: 1,
            finished_at: None,
            checks: vec![QualityCheckRecord {
                check_id: "lint".into(),
                label: "Lint".into(),
                kind: "lint".into(),
                status: "running".into(),
                exit_code: None,
                duration_ms: 0,
                output: String::new(),
            }],
        };
        {
            let mut store = Store::open(&path).unwrap();
            store.save_quality_gate(&gate).unwrap();
        }
        let mut store = Store::open(&path).unwrap();
        store.cancel_interrupted_quality_gates(2).unwrap();
        let restored = store.get_quality_gate("gate").unwrap().unwrap();
        assert_eq!(restored.status, "cancelled");
        assert_eq!(restored.request.as_ref().unwrap()["root"], "/project");
        assert_eq!(restored.checks[0].status, "cancelled");
        assert_eq!(
            store
                .list_quality_gates("/project", Some("thread"), 10)
                .unwrap()
                .len(),
            1
        );
        let mut failed = gate.clone();
        failed.id = "failed".into();
        failed.status = "failed".into();
        failed.started_at = 3;
        failed.finished_at = Some(4);
        failed.request = Some(serde_json::json!({"changedFiles": ["src/main.rs"]}));
        failed.checks[0].status = "failed".into();
        failed.checks[0].output = "first error\nfull output".into();
        store.save_quality_gate(&failed).unwrap();
        let overview = store.quality_gate_overview(&["/project".into()]).unwrap();
        let summary = overview.iter().find(|g| g.id == "failed").unwrap();
        assert_eq!(summary.first_error.as_deref(), Some("first error"));
        assert_eq!(summary.checks[0].kind, "lint");
        assert!(store
            .quality_gate_overview(&["/other".into()])
            .unwrap()
            .is_empty());
        let report = store.quality_report_stats("/project").unwrap();
        assert_eq!(report.deliveries, 1);
        assert_eq!(report.first_pass, 0);
        assert_eq!(report.failures.get("lint"), Some(&1));
        assert_eq!(report.rate, None);
    }
}
