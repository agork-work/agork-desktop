//! Regras compartilhadas do Quality Gate. A leitura nunca executa comandos.
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rules {
    pub version: u32,
    #[serde(default)]
    pub auto_fix: AutoFix,
    pub checks: Vec<RuleCheck>,
    #[serde(flatten)]
    extra: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoFix {
    pub enabled: bool,
    pub max_attempts: u32,
    #[serde(flatten)]
    extra: BTreeMap<String, Value>,
}
impl Default for AutoFix {
    fn default() -> Self {
        Self {
            enabled: true,
            max_attempts: 2,
            extra: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleCheck {
    pub id: String,
    pub name: String,
    pub command: String,
    pub command_windows: Option<String>,
    pub kind: String,
    pub when: String,
    pub required: bool,
    pub paths: Option<Vec<String>>,
    pub working_dir: Option<String>,
    pub timeout_seconds: Option<u64>,
    #[serde(flatten)]
    extra: BTreeMap<String, Value>,
}

pub fn read(root: &Path) -> Result<Option<Rules>, String> {
    let path = root.join("agork.quality.json");
    match std::fs::symlink_metadata(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
        Ok(meta) if meta.len() > 1024 * 1024 => {
            return Err("agork.quality.json excede o tamanho permitido.".into())
        }
        Ok(meta) if meta.file_type().is_symlink() || !meta.is_file() => {
            return Err("agork.quality.json deve ser um arquivo regular.".into())
        }
        _ => {}
    }
    let raw = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    if raw.len() > 1024 * 1024 {
        return Err("agork.quality.json excede o tamanho permitido.".into());
    }
    parse(root, &raw).map(Some)
}

pub fn parse(root: &Path, raw: &str) -> Result<Rules, String> {
    if raw.len() > 1024 * 1024 {
        return Err("agork.quality.json excede o tamanho permitido.".into());
    }
    let rules: Rules = serde_json::from_str(raw).map_err(|e| format!("agork.quality.json: {e}"))?;
    if rules.version != 1 {
        return Err(format!(
            "agork.quality.json usa a versão {}. Atualize o Agork para continuar.",
            rules.version
        ));
    }
    if rules.auto_fix.max_attempts > 5 {
        return Err("autoFix.maxAttempts deve estar entre 0 e 5.".into());
    }
    let mut ids = std::collections::HashSet::new();
    for check in &rules.checks {
        if check.id.is_empty()
            || !check
                .id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
            || !ids.insert(&check.id)
        {
            return Err(
                "Cada verificação precisa de um id único com letras, números, hífen ou sublinhado."
                    .into(),
            );
        }
        if check.command.trim().is_empty()
            || !matches!(check.when.as_str(), "delivery" | "pre-pr" | "manual")
        {
            return Err(format!("Comando ou momento inválido em {}.", check.id));
        }
        if check.timeout_seconds.is_some_and(|n| n == 0 || n > 7200) {
            return Err(format!("Tempo limite inválido em {}.", check.id));
        }
        working_dir(root, check.working_dir.as_deref())?;
    }
    Ok(rules)
}

pub fn working_dir(root: &Path, value: Option<&str>) -> Result<PathBuf, String> {
    let value = value.unwrap_or(".");
    let path = Path::new(value);
    if value != "."
        && (value.is_empty()
            || !path.components().all(|c| matches!(c, Component::Normal(_)))
            || value.contains('\\')
            || value.contains(':'))
    {
        return Err("workingDir deve ser relativo e permanecer dentro do repositório.".into());
    }
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    let dir = root
        .join(path)
        .canonicalize()
        .map_err(|e| format!("workingDir inválido: {e}"))?;
    if !dir.starts_with(&root) || !dir.is_dir() {
        return Err("workingDir aponta para fora do repositório ou não é uma pasta.".into());
    }
    Ok(dir)
}

pub fn warnings(rules: &Rules) -> Vec<String> {
    rules
        .extra
        .keys()
        .chain(rules.auto_fix.extra.keys())
        .chain(rules.checks.iter().flat_map(|c| c.extra.keys()))
        .map(|key| format!("Campo desconhecido em agork.quality.json: {key}"))
        .collect()
}

// ** atravessa diretórios, enquanto * e ? se limitam a um segmento.
pub fn path_matches(pattern: &str, path: &str) -> bool {
    fn matches_at(
        p: &[u8],
        s: &[u8],
        memo: &mut BTreeMap<(usize, usize), bool>,
        pi: usize,
        si: usize,
    ) -> bool {
        if let Some(v) = memo.get(&(pi, si)) {
            return *v;
        }
        let result = if pi == p.len() {
            si == s.len()
        } else if p[pi] == b'*' {
            let double = p.get(pi + 1) == Some(&b'*');
            let next = pi + if double { 2 } else { 1 };
            if double && p.get(next) == Some(&b'/') {
                matches_at(p, s, memo, next + 1, si)
                    || s[si..]
                        .iter()
                        .position(|b| *b == b'/')
                        .is_some_and(|offset| matches_at(p, s, memo, pi, si + offset + 1))
            } else {
                matches_at(p, s, memo, next, si)
                    || (si < s.len()
                        && (double || s[si] != b'/')
                        && matches_at(p, s, memo, pi, si + 1))
            }
        } else {
            si < s.len()
                && ((p[pi] == b'?' && s[si] != b'/') || p[pi] == s[si])
                && matches_at(p, s, memo, pi + 1, si + 1)
        };
        memo.insert((pi, si), result);
        result
    }
    if pattern.len() > 512 || path.len() > 4096 {
        return false;
    }
    matches_at(
        pattern.as_bytes(),
        path.replace('\\', "/").as_bytes(),
        &mut BTreeMap::new(),
        0,
        0,
    )
}

// Nome e campos desconhecidos não alteram os comandos aprovados.
pub fn approval_data(rules: &Rules) -> Value {
    serde_json::json!({
        "version": rules.version,
        "autoFix": { "enabled": rules.auto_fix.enabled, "maxAttempts": rules.auto_fix.max_attempts },
        "checks": rules.checks.iter().map(|c| serde_json::json!({
            "id": c.id, "command": c.command, "commandWindows": c.command_windows,
            "kind": c.kind, "when": c.when, "required": c.required, "paths": c.paths,
            "workingDir": c.working_dir, "timeoutSeconds": c.timeout_seconds,
        })).collect::<Vec<_>>()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_version_paths_and_unknown_fields() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("agork.quality.json");
        assert!(read(dir.path()).unwrap().is_none());
        std::fs::write(&file, r#"{"version":2,"checks":[]}"#).unwrap();
        assert!(read(dir.path()).unwrap_err().contains("versão"));
        std::fs::write(&file, r#"{"version":1,"extra":1,"checks":[{"id":"lint","name":"Lint","command":"test","kind":"lint","when":"delivery","required":true,"workingDir":".."}]}"#).unwrap();
        assert!(read(dir.path()).is_err());
        std::fs::write(&file, r#"{"version":1,"extra":1,"checks":[]}"#).unwrap();
        assert_eq!(warnings(&read(dir.path()).unwrap().unwrap()).len(), 1);
        std::fs::write(&file, "{").unwrap();
        assert!(read(dir.path()).unwrap_err().contains("line"));
    }
    #[test]
    fn paths_and_approval_are_stable_for_names_only() {
        assert!(path_matches("crates/**", "crates/a/src/lib.rs"));
        assert!(path_matches("**/*.rs", "lib.rs"));
        assert!(!path_matches("**/foo.rs", "xfoo.rs"));
        assert!(!path_matches("src/*.rs", "src/a/lib.rs"));
        assert!(path_matches("src/?.rs", "src/a.rs"));
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("agork.quality.json");
        let raw = r#"{"version":1,"checks":[{"id":"lint","name":"Lint","command":"cargo test","kind":"lint","when":"delivery","required":true}]}"#;
        std::fs::write(&file, raw).unwrap();
        let a = approval_data(&read(dir.path()).unwrap().unwrap());
        std::fs::write(&file, raw.replace("Lint", "Nome")).unwrap();
        assert_eq!(a, approval_data(&read(dir.path()).unwrap().unwrap()));
        std::fs::write(&file, raw.replace("cargo test", "cargo check")).unwrap();
        assert_ne!(a, approval_data(&read(dir.path()).unwrap().unwrap()));
    }
    #[cfg(unix)]
    #[test]
    fn rejects_symlinks_outside_repository() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(outside.path(), root.path().join("escape")).unwrap();
        assert!(working_dir(root.path(), Some("escape")).is_err());
        assert!(working_dir(root.path(), Some("/tmp")).is_err());
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorData {
    raw: Option<String>,
    error: Option<String>,
    warnings: Vec<String>,
    snapshot: String,
    can_save: bool,
    repositories: Vec<String>,
    suggested: serde_json::Value,
    detected: Vec<serde_json::Value>,
}

fn project_root(
    state: &crate::state::AppState,
    root: &str,
) -> Result<PathBuf, crate::erro::ErroApp> {
    let store = crate::state::bloquear(&state.store)?;
    let raw = store
        .setting("projects.recent")
        .map_err(crate::erro::ErroApp::interno)?
        .unwrap_or_default();
    let projects: Vec<Value> = serde_json::from_str(&raw).unwrap_or_default();
    let candidate = Path::new(root)
        .canonicalize()
        .map_err(crate::erro::ErroApp::interno)?;
    let allowed = projects
        .iter()
        .filter_map(|p| p.get("root").and_then(Value::as_str))
        .any(|p| {
            Path::new(p)
                .canonicalize()
                .is_ok_and(|path| path == candidate)
        });
    if !allowed {
        return Err(crate::erro::ErroApp::interno("Projeto não cadastrado."));
    }
    Ok(candidate)
}

fn editor_repository(
    project: &Path,
    selected: Option<&str>,
) -> Result<PathBuf, crate::erro::ErroApp> {
    let selected = selected.unwrap_or(".");
    if selected != "."
        && (selected.is_empty()
            || selected.contains('\\')
            || selected.contains(':')
            || !Path::new(selected)
                .components()
                .all(|c| matches!(c, Component::Normal(_))))
    {
        return Err(crate::erro::ErroApp::interno("Repositório inválido."));
    }
    let root = project
        .join(selected)
        .canonicalize()
        .map_err(crate::erro::ErroApp::interno)?;
    if !root.starts_with(project) || (selected != "." && !root.join(".git").exists()) {
        return Err(crate::erro::ErroApp::interno(
            "Repositório fora do projeto.",
        ));
    }
    Ok(root)
}

fn repositories(project: &Path) -> Vec<String> {
    fn visit(base: &Path, dir: &Path, depth: usize, out: &mut Vec<String>) {
        if dir.join(".git").exists() {
            out.push(
                dir.strip_prefix(base)
                    .unwrap_or(dir)
                    .to_string_lossy()
                    .replace('\\', "/")
                    .trim_matches('/')
                    .to_owned(),
            );
        }
        if depth == 0 || out.len() >= 100 {
            return;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.')
                || matches!(
                    name.as_str(),
                    "node_modules" | "target" | "dist" | "build" | "vendor"
                )
                || !entry.file_type().is_ok_and(|t| t.is_dir())
            {
                continue;
            }
            visit(base, &path, depth - 1, out);
        }
    }
    let mut result = Vec::new();
    visit(project, project, 3, &mut result);
    for path in &mut result {
        if path.is_empty() {
            *path = ".".into();
        }
    }
    result.sort();
    result
}

fn snapshot(raw: Option<&str>) -> String {
    use sha2::{Digest, Sha256};
    format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&raw).unwrap_or_default())
    )
}

fn read_raw(root: &Path) -> Result<Option<String>, String> {
    let path = root.join("agork.quality.json");
    match std::fs::symlink_metadata(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
        Ok(m) if !m.is_file() || m.file_type().is_symlink() => {
            Err("O arquivo de regras deve ser um arquivo regular.".into())
        }
        Ok(m) if m.len() > 1024 * 1024 => Err("Arquivo de regras muito grande.".into()),
        Ok(_) => std::fs::read_to_string(path)
            .map(Some)
            .map_err(|e| e.to_string()),
    }
}

#[tauri::command]
pub fn quality_rules_editor(
    state: tauri::State<'_, crate::state::AppState>,
    project_root_path: String,
    repo_path: Option<String>,
) -> Result<EditorData, crate::erro::ErroApp> {
    let project = project_root(&state, &project_root_path)?;
    let repositories = repositories(&project);
    let root = editor_repository(&project, repo_path.as_deref())?;
    let raw = read_raw(&root).map_err(crate::erro::ErroApp::interno)?;
    let parsed = raw.as_deref().map(|raw| parse(&root, raw));
    let error = parsed.as_ref().and_then(|p| p.as_ref().err()).cloned();
    let warnings = parsed
        .as_ref()
        .and_then(|p| p.as_ref().ok())
        .map(warnings)
        .unwrap_or_default();
    let request = crate::quality_gate::GateRequest {
        root: root.to_string_lossy().into_owned(),
        project_root: project_root_path,
        thread_id: None,
        run_id: None,
        trigger: "prePr".into(),
        changed_files: Vec::new(),
        check_ids: None,
        custom_checks: Vec::new(),
        approved_signature: None,
        origin_run_id: None,
        attempt: 0,
        fix_run_id: None,
    };
    // A detecção deve ignorar o arquivo existente, inclusive quando inválido.
    let detected = crate::quality_gate::detect_rule_suggestions(&request);
    let suggested = serde_json::json!({"version":1,"autoFix":{"enabled":true,"maxAttempts":2},"checks":detected});
    let path = root.join("agork.quality.json");
    let can_save = root.join(".git").exists()
        && !std::fs::metadata(&path).is_ok_and(|m| m.permissions().readonly());
    Ok(EditorData {
        snapshot: snapshot(raw.as_deref()),
        raw,
        error,
        warnings,
        can_save,
        repositories,
        detected: suggested["checks"].as_array().cloned().unwrap_or_default(),
        suggested,
    })
}

#[tauri::command]
pub fn save_quality_rules(
    state: tauri::State<'_, crate::state::AppState>,
    project_root_path: String,
    repo_path: Option<String>,
    raw: String,
    expected_snapshot: String,
) -> Result<(), crate::erro::ErroApp> {
    state.ensure_writable_store()?;
    let project = project_root(&state, &project_root_path)?;
    let root = editor_repository(&project, repo_path.as_deref())?;
    if !root.join(".git").exists() {
        return Err(crate::erro::ErroApp::interno(
            "O projeto não tem repositório Git.",
        ));
    }
    let current = read_raw(&root).map_err(crate::erro::ErroApp::interno)?;
    if snapshot(current.as_deref()) != expected_snapshot {
        return Err(crate::erro::ErroApp::interno(
            "O arquivo mudou. Recarregue as regras antes de salvar.",
        ));
    }
    parse(&root, &raw).map_err(crate::erro::ErroApp::interno)?;
    let path = root.join("agork.quality.json");
    if std::fs::metadata(&path).is_ok_and(|m| m.permissions().readonly()) {
        return Err(crate::erro::ErroApp::interno(
            "O arquivo de regras é somente leitura.",
        ));
    }
    let mut temp = tempfile::NamedTempFile::new_in(&root).map_err(crate::erro::ErroApp::interno)?;
    use std::io::Write;
    temp.write_all(raw.as_bytes())
        .map_err(crate::erro::ErroApp::interno)?;
    if let Ok(meta) = std::fs::metadata(&path) {
        temp.as_file()
            .set_permissions(meta.permissions())
            .map_err(crate::erro::ErroApp::interno)?;
    }
    temp.persist(&path).map_err(crate::erro::ErroApp::interno)?;
    Ok(())
}
