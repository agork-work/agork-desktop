//! Dev Harness: detecção automática de stack e execução de Quality Gate (test, lint, typecheck, build).

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter};

use crate::erro::ErroApp;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DevCheckCommand {
    pub id: String,
    pub label: String,
    pub kind: String, // "typecheck" | "lint" | "test" | "build"
    pub stack: String,
    pub command: String,
    pub args: Vec<String>,
    pub working_dir: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DevStackDetection {
    pub stacks: Vec<String>,
    pub checks: Vec<DevCheckCommand>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DevCheckResult {
    pub id: String,
    pub label: String,
    pub kind: String,
    pub passed: bool,
    pub exit_code: i32,
    pub duration_ms: u64,
    pub output: String,
}

fn detect_node_checks(root: &Path, rel_dir: Option<&str>, checks: &mut Vec<DevCheckCommand>) {
    let dir = match rel_dir {
        Some(r) => root.join(r),
        None => root.to_path_buf(),
    };
    let pkg_path = dir.join("package.json");
    let Ok(raw) = fs::read_to_string(&pkg_path) else {
        return;
    };
    let Ok(val) = serde_json::from_str::<Value>(&raw) else {
        return;
    };
    let Some(scripts) = val.get("scripts").and_then(Value::as_object) else {
        return;
    };

    let prefix = rel_dir.map(|r| format!("{r}: ")).unwrap_or_default();
    let id_prefix = rel_dir
        .map(|r| format!("node-{}-", r.replace('/', "-")))
        .unwrap_or_else(|| "node-".to_string());

    let candidates = [
        ("typecheck", "typecheck", "Typecheck"),
        ("lint", "lint", "Lint"),
        ("test", "test", "Testes"),
        ("build", "build", "Build"),
    ];

    for (script_name, kind, title) in candidates {
        if scripts.contains_key(script_name) {
            checks.push(DevCheckCommand {
                id: format!("{id_prefix}{script_name}"),
                label: format!("{prefix}npm run {script_name} ({title})"),
                kind: kind.to_string(),
                stack: "Node/TypeScript".to_string(),
                command: "npm".to_string(),
                args: vec!["run".to_string(), script_name.to_string()],
                working_dir: rel_dir.map(ToString::to_string),
            });
        }
    }
}

pub fn detect_checks_in_dir(root: &Path) -> DevStackDetection {
    let mut stacks = Vec::new();
    let mut checks = Vec::new();

    if root.join("Cargo.toml").is_file() {
        stacks.push("Rust".to_string());
        checks.push(DevCheckCommand {
            id: "rust-test".to_string(),
            label: "cargo test --workspace".to_string(),
            kind: "test".to_string(),
            stack: "Rust".to_string(),
            command: "cargo".to_string(),
            args: vec!["test".to_string(), "--workspace".to_string()],
            working_dir: None,
        });
        checks.push(DevCheckCommand {
            id: "rust-clippy".to_string(),
            label: "cargo clippy --workspace".to_string(),
            kind: "lint".to_string(),
            stack: "Rust".to_string(),
            command: "cargo".to_string(),
            args: vec![
                "clippy".to_string(),
                "--workspace".to_string(),
                "--all-targets".to_string(),
                "--".to_string(),
                "-D".to_string(),
                "warnings".to_string(),
            ],
            working_dir: None,
        });
    }

    if root.join("package.json").is_file() {
        stacks.push("Node/TypeScript".to_string());
        detect_node_checks(root, None, &mut checks);
    } else if root.join("apps/desktop/package.json").is_file() {
        stacks.push("Node/TypeScript".to_string());
        detect_node_checks(root, Some("apps/desktop"), &mut checks);
    }

    if root.join("pyproject.toml").is_file() || root.join("pytest.ini").is_file() {
        stacks.push("Python".to_string());
        checks.push(DevCheckCommand {
            id: "python-pytest".to_string(),
            label: "pytest".to_string(),
            kind: "test".to_string(),
            stack: "Python".to_string(),
            command: "pytest".to_string(),
            args: Vec::new(),
            working_dir: None,
        });
    }

    if root.join("go.mod").is_file() {
        stacks.push("Go".to_string());
        checks.push(DevCheckCommand {
            id: "go-test".to_string(),
            label: "go test ./...".to_string(),
            kind: "test".to_string(),
            stack: "Go".to_string(),
            command: "go".to_string(),
            args: vec!["test".to_string(), "./...".to_string()],
            working_dir: None,
        });
    }

    DevStackDetection { stacks, checks }
}

#[tauri::command]
pub fn detect_project_dev_checks(project_root: String) -> Result<DevStackDetection, ErroApp> {
    let path = PathBuf::from(project_root.trim());
    if !path.is_dir() {
        return Err(ErroApp::new(
            "dev_harness.invalid_project",
            "diretório do projeto não encontrado",
        ));
    }
    Ok(detect_checks_in_dir(&path))
}

#[tauri::command]
pub async fn run_project_dev_checks(
    app: AppHandle,
    project_root: String,
    checks: Vec<DevCheckCommand>,
) -> Result<Vec<DevCheckResult>, ErroApp> {
    let root = project_root.trim().to_string();
    if root.is_empty() || !Path::new(&root).is_dir() {
        return Err(ErroApp::new(
            "dev_harness.invalid_project",
            "diretório do projeto não encontrado",
        ));
    }
    let cancel_flag = Arc::new(AtomicBool::new(false));
    if let Ok(mut map) = dev_check_cancellations().lock() {
        if let Some(previous) = map.insert(root.clone(), Arc::clone(&cancel_flag)) {
            previous.store(true, Ordering::SeqCst);
        }
    }
    let cleanup_key = root.clone();
    let flag_for_run = Arc::clone(&cancel_flag);
    let joined = tauri::async_runtime::spawn_blocking(move || {
        run_project_dev_checks_sync(app, root, checks, flag_for_run)
    })
    .await;
    if let Ok(mut map) = dev_check_cancellations().lock() {
        if map
            .get(&cleanup_key)
            .is_some_and(|current| Arc::ptr_eq(current, &cancel_flag))
        {
            map.remove(&cleanup_key);
        }
    }
    joined.map_err(|e| ErroApp::new("dev_harness.checks_failed", e.to_string()))?
}

fn dev_check_cancellations() -> &'static Mutex<HashMap<String, Arc<AtomicBool>>> {
    static MAP: OnceLock<Mutex<HashMap<String, Arc<AtomicBool>>>> = OnceLock::new();
    MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

#[tauri::command]
pub fn cancel_project_dev_checks(project_root: String) -> Result<(), ErroApp> {
    if let Ok(map) = dev_check_cancellations().lock() {
        if let Some(flag) = map.get(project_root.trim()) {
            flag.store(true, Ordering::SeqCst);
        }
    }
    Ok(())
}

fn run_project_dev_checks_sync(
    app: AppHandle,
    project_root: String,
    checks: Vec<DevCheckCommand>,
    cancel_flag: Arc<AtomicBool>,
) -> Result<Vec<DevCheckResult>, ErroApp> {
    let root = PathBuf::from(project_root.trim());
    if !root.is_dir() {
        return Err(ErroApp::new(
            "dev_harness.invalid_project",
            "diretório do projeto não encontrado",
        ));
    }

    let mut results = Vec::with_capacity(checks.len());
    for check in checks {
        if cancel_flag.load(Ordering::SeqCst) {
            break;
        }
        let cwd = match &check.working_dir {
            Some(rel) if !rel.trim().is_empty() => root.join(rel),
            _ => root.clone(),
        };
        let started = Instant::now();
        let mut command = Command::new(&check.command);
        command
            .args(&check.args)
            .current_dir(&cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        configure_dev_check_process_group(&mut command);
        let check_result = match command.spawn() {
            Ok(mut child) => {
                let stdout = child.stdout.take().map(drain_dev_check_output);
                let stderr = child.stderr.take().map(drain_dev_check_output);
                let mut cancelled = false;
                let status = loop {
                    if cancel_flag.load(Ordering::SeqCst) {
                        terminate_dev_check_process_tree(&mut child);
                        cancelled = true;
                        break None;
                    }
                    match child.try_wait() {
                        Ok(Some(status)) => break Some(status),
                        Ok(None) => thread::sleep(Duration::from_millis(50)),
                        Err(_) => {
                            terminate_dev_check_process_tree(&mut child);
                            break None;
                        }
                    }
                };
                if !cancelled {
                    let _ = child.wait();
                }
                let duration_ms = started.elapsed().as_millis() as u64;
                let stdout = stdout
                    .and_then(|reader| reader.join().ok())
                    .unwrap_or_default();
                let stderr = stderr
                    .and_then(|reader| reader.join().ok())
                    .unwrap_or_default();
                if cancelled {
                    DevCheckResult {
                        id: check.id,
                        label: check.label,
                        kind: check.kind,
                        passed: false,
                        exit_code: -1,
                        duration_ms,
                        output: "Execução cancelada pelo usuário.".to_string(),
                    }
                } else {
                    let passed = status.as_ref().is_some_and(|status| status.success());
                    let exit_code = status.and_then(|status| status.code()).unwrap_or(-1);
                    let stdout = String::from_utf8_lossy(&stdout);
                    let stderr = String::from_utf8_lossy(&stderr);
                    let combined = match (stdout.trim().is_empty(), stderr.trim().is_empty()) {
                        (false, false) => format!("{}\n{}", stdout.trim(), stderr.trim()),
                        (false, true) => stdout.trim().to_string(),
                        (true, false) => stderr.trim().to_string(),
                        (true, true) => String::new(),
                    };
                    let truncated = if combined.chars().count() > 8000 {
                        let tail: String = combined
                            .chars()
                            .rev()
                            .take(8000)
                            .collect::<Vec<_>>()
                            .into_iter()
                            .rev()
                            .collect();
                        format!("…(saída truncada)…\n{tail}")
                    } else {
                        combined
                    };
                    DevCheckResult {
                        id: check.id,
                        label: check.label,
                        kind: check.kind,
                        passed,
                        exit_code,
                        duration_ms,
                        output: truncated,
                    }
                }
            }
            Err(err) => DevCheckResult {
                id: check.id,
                label: check.label,
                kind: check.kind,
                passed: false,
                exit_code: -1,
                duration_ms: started.elapsed().as_millis() as u64,
                output: format!("Falha ao executar '{}': {err}", check.command),
            },
        };
        let _ = app.emit(
            "dev-checks-progress",
            serde_json::json!({ "projectRoot": project_root, "result": &check_result }),
        );
        results.push(check_result);
        if cancel_flag.load(Ordering::SeqCst) {
            break;
        }
    }

    Ok(results)
}

fn drain_dev_check_output<R: Read + Send + 'static>(mut reader: R) -> thread::JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut output = Vec::new();
        let _ = reader.read_to_end(&mut output);
        output
    })
}

fn configure_dev_check_process_group(command: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
}

fn terminate_dev_check_process_tree(child: &mut Child) {
    #[cfg(unix)]
    {
        let _ = Command::new("kill")
            .args(["-KILL", &format!("-{}", child.id())])
            .status();
    }
    #[cfg(windows)]
    {
        let _ = Command::new("taskkill")
            .args(["/PID", &child.id().to_string(), "/T", "/F"])
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskWorktreeInfo {
    pub path: String,
    pub branch: String,
    pub head: String,
    pub is_main: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeDiffSummary {
    pub branch: String,
    pub status_lines: Vec<String>,
    pub diff_stat: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeRemovalPreview {
    pub status_lines: Vec<String>,
    pub snapshot: String,
}

fn git_worktree_output(dir: &Path, args: &[&str]) -> Result<Vec<u8>, ErroApp> {
    let output = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .map_err(|e| {
            ErroApp::new(
                "dev_harness.git_failed",
                format!("falha ao verificar worktree: {e}"),
            )
        })?;
    if !output.status.success() {
        return Err(ErroApp::new(
            "dev_harness.git_failed",
            String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        ));
    }
    Ok(output.stdout)
}

fn validated_worktree(project_root: &str, worktree_path: &str) -> Result<PathBuf, ErroApp> {
    let root = fs::canonicalize(project_root.trim()).map_err(|e| {
        ErroApp::new(
            "dev_harness.invalid_project",
            format!("diretório do projeto não encontrado: {e}"),
        )
    })?;
    let target = fs::canonicalize(worktree_path.trim()).map_err(|e| {
        ErroApp::new(
            "dev_harness.invalid_worktree",
            format!("worktree não encontrada: {e}"),
        )
    })?;
    if target == root {
        return Err(ErroApp::new(
            "dev_harness.cannot_remove_main",
            "não é permitido remover a worktree principal do projeto",
        ));
    }
    let registered = list_task_worktrees_sync(root.to_string_lossy().into_owned())?;
    if !registered
        .iter()
        .any(|wt| fs::canonicalize(&wt.path).ok().as_ref() == Some(&target))
    {
        return Err(ErroApp::new(
            "dev_harness.invalid_worktree",
            "worktree não registrada ou principal",
        ));
    }
    Ok(target)
}

fn removal_preview(target: &Path) -> Result<WorktreeRemovalPreview, ErroApp> {
    let status = git_worktree_output(
        target,
        &[
            "status",
            "--porcelain=v1",
            "--untracked-files=all",
            "--ignored=matching",
        ],
    )?;
    let status_lines = String::from_utf8_lossy(&status)
        .lines()
        .map(str::to_owned)
        .collect();
    let mut hash = Sha256::new();
    hash.update(target.as_os_str().to_string_lossy().as_bytes());
    hash.update(&status);
    for args in [
        vec!["diff", "--no-ext-diff", "--no-textconv", "--binary"],
        vec![
            "diff",
            "--cached",
            "--no-ext-diff",
            "--no-textconv",
            "--binary",
        ],
    ] {
        hash.update(git_worktree_output(target, &args)?);
    }
    for args in [
        vec!["ls-files", "--others", "--exclude-standard", "-z"],
        vec![
            "ls-files",
            "--others",
            "--ignored",
            "--exclude-standard",
            "-z",
        ],
    ] {
        let paths = git_worktree_output(target, &args)?;
        hash.update((paths.len() as u64).to_le_bytes());
        hash.update(&paths);
        for path in paths.split(|b| *b == 0).filter(|p| !p.is_empty()) {
            let path = std::str::from_utf8(path).map_err(|_| {
                ErroApp::new(
                    "dev_harness.invalid_worktree",
                    "nome de arquivo inválido na worktree",
                )
            })?;
            let file = target.join(path);
            let metadata = fs::symlink_metadata(&file)
                .map_err(|e| ErroApp::new("dev_harness.git_failed", e.to_string()))?;
            hash.update((path.len() as u64).to_le_bytes());
            hash.update(path.as_bytes());
            hash.update(metadata.len().to_le_bytes());
            if metadata.file_type().is_symlink() {
                let link = fs::read_link(&file)
                    .map_err(|e| ErroApp::new("dev_harness.git_failed", e.to_string()))?;
                hash.update(link.as_os_str().to_string_lossy().as_bytes());
            } else if metadata.is_file() {
                let mut reader = fs::File::open(&file)
                    .map_err(|e| ErroApp::new("dev_harness.git_failed", e.to_string()))?;
                let mut buffer = [0_u8; 8192];
                loop {
                    let count = reader
                        .read(&mut buffer)
                        .map_err(|e| ErroApp::new("dev_harness.git_failed", e.to_string()))?;
                    if count == 0 {
                        break;
                    }
                    hash.update(&buffer[..count]);
                }
            } else {
                return Err(ErroApp::new(
                    "dev_harness.invalid_worktree",
                    "não foi possível verificar um item da worktree",
                ));
            }
        }
    }
    Ok(WorktreeRemovalPreview {
        status_lines,
        snapshot: format!("{:x}", hash.finalize()),
    })
}

#[tauri::command]
pub fn task_worktree_removal_preview(
    project_root: String,
    worktree_path: String,
) -> Result<WorktreeRemovalPreview, ErroApp> {
    let target = validated_worktree(&project_root, &worktree_path)?;
    removal_preview(&target)
}

fn sanitize_branch_slug(name: &str) -> String {
    let slug: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    slug.trim_matches('-').to_string()
}

fn parse_worktree_porcelain(raw: &str, main_root: &Path) -> Vec<TaskWorktreeInfo> {
    let mut out = Vec::new();
    let mut cur_path = String::new();
    let mut cur_head = String::new();
    let mut cur_branch = String::new();

    let flush =
        |out: &mut Vec<TaskWorktreeInfo>, p: &mut String, h: &mut String, b: &mut String| {
            if !p.is_empty() {
                let is_main = fs::canonicalize(&*p)
                    .ok()
                    .zip(fs::canonicalize(main_root).ok())
                    .map(|(a, b)| a == b)
                    .unwrap_or(false);
                out.push(TaskWorktreeInfo {
                    path: std::mem::take(p),
                    head: std::mem::take(h),
                    branch: std::mem::take(b),
                    is_main,
                });
            }
        };

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            flush(&mut out, &mut cur_path, &mut cur_head, &mut cur_branch);
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("worktree ") {
            cur_path = rest.trim().to_string();
        } else if let Some(rest) = trimmed.strip_prefix("HEAD ") {
            cur_head = rest.trim().chars().take(8).collect();
        } else if let Some(rest) = trimmed.strip_prefix("branch ") {
            cur_branch = rest
                .trim()
                .strip_prefix("refs/heads/")
                .unwrap_or(rest.trim())
                .to_string();
        } else if trimmed == "detached" && cur_branch.is_empty() {
            cur_branch = "(detached)".to_string();
        }
    }
    flush(&mut out, &mut cur_path, &mut cur_head, &mut cur_branch);
    out
}

#[tauri::command]
pub async fn list_task_worktrees(project_root: String) -> Result<Vec<TaskWorktreeInfo>, ErroApp> {
    tauri::async_runtime::spawn_blocking(move || list_task_worktrees_sync(project_root))
        .await
        .map_err(|e| ErroApp::new("dev_harness.git_failed", e.to_string()))?
}

fn list_task_worktrees_sync(project_root: String) -> Result<Vec<TaskWorktreeInfo>, ErroApp> {
    let root = PathBuf::from(project_root.trim());
    if !root.is_dir() {
        return Err(ErroApp::new(
            "dev_harness.invalid_project",
            "diretório do projeto não encontrado",
        ));
    }
    let out = Command::new("git")
        .args(["worktree", "list", "--porcelain"])
        .current_dir(&root)
        .output()
        .map_err(|e| {
            ErroApp::new(
                "dev_harness.git_failed",
                format!("falha ao listar worktrees: {e}"),
            )
        })?;
    if !out.status.success() {
        return Err(ErroApp::new(
            "dev_harness.git_failed",
            String::from_utf8_lossy(&out.stderr).trim().to_string(),
        ));
    }
    Ok(parse_worktree_porcelain(
        &String::from_utf8_lossy(&out.stdout),
        &root,
    ))
}

#[tauri::command]
pub async fn create_task_worktree(
    project_root: String,
    branch_name: String,
) -> Result<TaskWorktreeInfo, ErroApp> {
    tauri::async_runtime::spawn_blocking(move || {
        create_task_worktree_sync(project_root, branch_name)
    })
    .await
    .map_err(|e| ErroApp::new("dev_harness.git_failed", e.to_string()))?
}

fn create_task_worktree_sync(
    project_root: String,
    branch_name: String,
) -> Result<TaskWorktreeInfo, ErroApp> {
    let root = PathBuf::from(project_root.trim());
    if !root.is_dir() {
        return Err(ErroApp::new(
            "dev_harness.invalid_project",
            "diretório do projeto não encontrado",
        ));
    }
    let clean_branch = branch_name.trim();
    if clean_branch.is_empty() || clean_branch.contains(' ') {
        return Err(ErroApp::new(
            "dev_harness.invalid_branch",
            "informe um nome de branch válido (sem espaços)",
        ));
    }
    let slug = sanitize_branch_slug(clean_branch);
    let project_name = root
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("project");
    let wt_base = root.parent().unwrap_or(&root).join(".agork-worktrees");
    fs::create_dir_all(&wt_base).map_err(|e| {
        ErroApp::new(
            "dev_harness.worktree_dir",
            format!("não foi possível criar pasta de worktrees: {e}"),
        )
    })?;
    let wt_path = wt_base.join(format!("{project_name}-{slug}"));
    let wt_str = wt_path.to_string_lossy().to_string();

    // Tenta criar nova branch; se já existir, anexa a branch existente.
    let out = Command::new("git")
        .args(["worktree", "add", "-b", clean_branch, &wt_str])
        .current_dir(&root)
        .output()
        .map_err(|e| {
            ErroApp::new(
                "dev_harness.git_failed",
                format!("falha ao criar worktree: {e}"),
            )
        })?;

    if !out.status.success() {
        let retry = Command::new("git")
            .args(["worktree", "add", &wt_str, clean_branch])
            .current_dir(&root)
            .output()
            .map_err(|e| {
                ErroApp::new(
                    "dev_harness.git_failed",
                    format!("falha ao anexar worktree: {e}"),
                )
            })?;
        if !retry.status.success() {
            return Err(ErroApp::new(
                "dev_harness.git_failed",
                String::from_utf8_lossy(&retry.stderr).trim().to_string(),
            ));
        }
    }

    Ok(TaskWorktreeInfo {
        path: wt_str,
        branch: clean_branch.to_string(),
        head: String::new(),
        is_main: false,
    })
}

#[tauri::command]
pub fn remove_task_worktree(
    project_root: String,
    worktree_path: String,
    force: Option<bool>,
    confirmation_snapshot: Option<String>,
) -> Result<(), ErroApp> {
    let root = PathBuf::from(project_root.trim());
    if !root.is_dir() {
        return Err(ErroApp::new(
            "dev_harness.invalid_project",
            "diretório do projeto não encontrado",
        ));
    }
    let target = validated_worktree(&project_root, &worktree_path)?;
    let preview = removal_preview(&target)?;
    let allow_force = force.unwrap_or(false);
    if allow_force {
        if confirmation_snapshot.as_deref() != Some(preview.snapshot.as_str()) {
            return Err(ErroApp::new(
                "dev_harness.worktree_changed",
                "A worktree mudou desde a confirmação. Revise as alterações antes de remover.",
            ));
        }
    } else if !preview.status_lines.is_empty() {
        return Err(ErroApp::new(
            "dev_harness.worktree_dirty",
            format!(
                "A worktree exige confirmação:\n{}",
                preview.status_lines.join("\n")
            ),
        ));
    }
    let mut args = vec!["worktree", "remove"];
    if allow_force {
        args.push("--force");
    }
    args.push("--");
    let target_str = target
        .to_str()
        .ok_or_else(|| ErroApp::new("dev_harness.invalid_worktree", "caminho inválido"))?;
    args.push(target_str);
    let out = Command::new("git")
        .args(args)
        .current_dir(&root)
        .output()
        .map_err(|e| {
            ErroApp::new(
                "dev_harness.git_failed",
                format!("falha ao remover worktree: {e}"),
            )
        })?;
    if !out.status.success() {
        return Err(ErroApp::new(
            "dev_harness.git_failed",
            String::from_utf8_lossy(&out.stderr).trim().to_string(),
        ));
    }
    Ok(())
}

#[tauri::command]
pub async fn task_worktree_diff_summary(
    worktree_path: String,
) -> Result<WorktreeDiffSummary, ErroApp> {
    tauri::async_runtime::spawn_blocking(move || task_worktree_diff_summary_sync(worktree_path))
        .await
        .map_err(|e| ErroApp::new("dev_harness.git_failed", e.to_string()))?
}

fn task_worktree_diff_summary_sync(worktree_path: String) -> Result<WorktreeDiffSummary, ErroApp> {
    let dir = PathBuf::from(worktree_path.trim());
    if !dir.is_dir() {
        return Err(ErroApp::new(
            "dev_harness.invalid_worktree",
            "diretório da worktree não encontrado",
        ));
    }
    let branch_out = Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .current_dir(&dir)
        .output();
    let branch = branch_out
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();

    let status_out = Command::new("git")
        .args(["status", "--short"])
        .current_dir(&dir)
        .output();
    let status_lines = status_out
        .ok()
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .map(|l| l.trim_end().to_string())
                .filter(|l| !l.is_empty())
                .collect()
        })
        .unwrap_or_default();

    let diff_out = Command::new("git")
        .args(["diff", "--stat"])
        .current_dir(&dir)
        .output();
    let diff_stat = diff_out
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();

    Ok(WorktreeDiffSummary {
        branch,
        status_lines,
        diff_stat,
    })
}

struct RunningDevServer {
    command_line: String,
    child: Child,
    logs: Arc<Mutex<VecDeque<String>>>,
}

static DEV_SERVERS: OnceLock<Mutex<HashMap<String, RunningDevServer>>> = OnceLock::new();

fn dev_servers() -> &'static Mutex<HashMap<String, RunningDevServer>> {
    DEV_SERVERS.get_or_init(|| Mutex::new(HashMap::new()))
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DevServerStatus {
    pub running: bool,
    pub command_line: Option<String>,
    pub suggested_command: Option<String>,
    pub logs: Vec<String>,
}

fn suggest_dev_server_command(root: &Path) -> Option<String> {
    if let Ok(raw) = fs::read_to_string(root.join("package.json")) {
        if let Ok(val) = serde_json::from_str::<Value>(&raw) {
            if let Some(scripts) = val.get("scripts").and_then(Value::as_object) {
                if scripts.contains_key("dev") {
                    return Some("npm run dev".to_string());
                }
                if scripts.contains_key("start") {
                    return Some("npm start".to_string());
                }
            }
        }
    }
    if root.join("apps/desktop/package.json").is_file() {
        return Some("npm --prefix apps/desktop run dev".to_string());
    }
    if root.join("Cargo.toml").is_file() {
        return Some("cargo run".to_string());
    }
    if root.join("go.mod").is_file() {
        return Some("go run .".to_string());
    }
    None
}

fn push_log_line(logs: &Arc<Mutex<VecDeque<String>>>, line: String) {
    if let Ok(mut buf) = logs.lock() {
        if buf.len() >= 200 {
            buf.pop_front();
        }
        buf.push_back(line);
    }
}

#[tauri::command]
pub fn get_project_dev_server_status(project_root: String) -> Result<DevServerStatus, ErroApp> {
    let root = PathBuf::from(project_root.trim());
    let suggested = if root.is_dir() {
        suggest_dev_server_command(&root)
    } else {
        None
    };

    let mut map = dev_servers()
        .lock()
        .map_err(|_| ErroApp::new("dev_harness.lock", "erro interno ao acessar dev servers"))?;
    if let Some(entry) = map.get_mut(project_root.trim()) {
        let still_running = entry
            .child
            .try_wait()
            .map(|status| status.is_none())
            .unwrap_or(false);
        let logs = entry
            .logs
            .lock()
            .map(|b| b.iter().cloned().collect())
            .unwrap_or_default();
        return Ok(DevServerStatus {
            running: still_running,
            command_line: Some(entry.command_line.clone()),
            suggested_command: suggested,
            logs,
        });
    }

    Ok(DevServerStatus {
        running: false,
        command_line: None,
        suggested_command: suggested,
        logs: Vec::new(),
    })
}

#[tauri::command]
pub fn start_project_dev_server(
    project_root: String,
    command_line: String,
) -> Result<DevServerStatus, ErroApp> {
    let root = PathBuf::from(project_root.trim());
    if !root.is_dir() {
        return Err(ErroApp::new(
            "dev_harness.invalid_project",
            "diretório do projeto não encontrado",
        ));
    }
    let clean_cmd = command_line.trim();
    if clean_cmd.is_empty() {
        return Err(ErroApp::new(
            "dev_harness.empty_command",
            "informe o comando para iniciar o dev server",
        ));
    }

    // Encerra instância anterior se existir
    let _ = stop_project_dev_server(project_root.clone());

    #[cfg(target_os = "windows")]
    let mut cmd = {
        let mut c = Command::new("cmd");
        c.args(["/C", clean_cmd]);
        c
    };
    #[cfg(not(target_os = "windows"))]
    let mut cmd = {
        let mut c = Command::new("sh");
        c.args(["-lc", clean_cmd]);
        c
    };

    let mut child = cmd
        .current_dir(&root)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            ErroApp::new(
                "dev_harness.spawn_failed",
                format!("falha ao iniciar dev server: {e}"),
            )
        })?;

    let logs = Arc::new(Mutex::new(VecDeque::with_capacity(200)));
    push_log_line(&logs, format!("$ {clean_cmd}"));

    if let Some(stdout) = child.stdout.take() {
        let logs_clone = Arc::clone(&logs);
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                push_log_line(&logs_clone, line);
            }
        });
    }
    if let Some(stderr) = child.stderr.take() {
        let logs_clone = Arc::clone(&logs);
        thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                push_log_line(&logs_clone, format!("[stderr] {line}"));
            }
        });
    }

    let mut map = dev_servers()
        .lock()
        .map_err(|_| ErroApp::new("dev_harness.lock", "erro interno ao registrar dev server"))?;
    map.insert(
        project_root.trim().to_string(),
        RunningDevServer {
            command_line: clean_cmd.to_string(),
            child,
            logs: Arc::clone(&logs),
        },
    );

    Ok(DevServerStatus {
        running: true,
        command_line: Some(clean_cmd.to_string()),
        suggested_command: suggest_dev_server_command(&root),
        logs: logs
            .lock()
            .map(|b| b.iter().cloned().collect())
            .unwrap_or_default(),
    })
}

#[tauri::command]
pub fn stop_project_dev_server(project_root: String) -> Result<(), ErroApp> {
    let mut map = dev_servers()
        .lock()
        .map_err(|_| ErroApp::new("dev_harness.lock", "erro interno ao parar dev server"))?;
    if let Some(mut entry) = map.remove(project_root.trim()) {
        let _ = entry.child.kill();
        let _ = entry.child.wait();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remocao_exige_previa_atual_e_preserva_worktree_ate_confirmacao() {
        let temp =
            std::env::temp_dir().join(format!("agork-worktree-test-{}", uuid::Uuid::new_v4()));
        let root = temp.join("repo");
        let wt = temp.join("worktree");
        fs::create_dir_all(&root).expect("cria repositório temporário");
        let git = |dir: &Path, args: &[&str]| {
            let output = Command::new("git")
                .env("GIT_AUTHOR_NAME", "Test")
                .env("GIT_AUTHOR_EMAIL", "test@example.invalid")
                .env("GIT_COMMITTER_NAME", "Test")
                .env("GIT_COMMITTER_EMAIL", "test@example.invalid")
                .args(args)
                .current_dir(dir)
                .output()
                .expect("executa git de teste");
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
        };
        git(&root, &["init"]);
        fs::write(root.join("tracked.txt"), "original").expect("grava arquivo tracked");
        fs::write(root.join(".gitignore"), "ignored.txt\n").expect("grava gitignore");
        git(&root, &["add", "."]);
        git(&root, &["commit", "-m", "fixture"]);
        git(
            &root,
            &[
                "worktree",
                "add",
                "--detach",
                wt.to_str().expect("caminho"),
                "HEAD",
            ],
        );

        let root_str = root.display().to_string();
        let wt_str = wt.display().to_string();
        assert!(validated_worktree(&root_str, &root_str).is_err());
        fs::write(wt.join("tracked.txt"), "mudança 1").expect("edita tracked");
        fs::write(wt.join("new.txt"), "novo").expect("cria untracked");
        fs::write(wt.join("ignored.txt"), "local").expect("cria ignored");

        let preview = removal_preview(&fs::canonicalize(&wt).expect("caminho canônico"))
            .expect("gera prévia");
        assert!(preview
            .status_lines
            .iter()
            .any(|line| line.contains("tracked.txt")));
        assert!(preview
            .status_lines
            .iter()
            .any(|line| line.contains("new.txt")));
        assert!(preview
            .status_lines
            .iter()
            .any(|line| line.contains("ignored.txt")));
        assert!(remove_task_worktree(root_str.clone(), wt_str.clone(), Some(false), None).is_err());
        assert!(remove_task_worktree(root_str.clone(), wt_str.clone(), Some(true), None).is_err());

        fs::write(wt.join("tracked.txt"), "mudança 2").expect("altera depois da prévia");
        assert!(remove_task_worktree(
            root_str.clone(),
            wt_str.clone(),
            Some(true),
            Some(preview.snapshot),
        )
        .is_err());
        assert!(wt.join("tracked.txt").exists());

        let current = removal_preview(&fs::canonicalize(&wt).expect("caminho canônico"))
            .expect("atualiza prévia");
        remove_task_worktree(
            root_str.clone(),
            wt_str.clone(),
            Some(true),
            Some(current.snapshot),
        )
        .expect("remove após confirmação atual");
        assert!(!wt.exists());

        git(
            &root,
            &[
                "worktree",
                "add",
                "--detach",
                wt.to_str().expect("caminho"),
                "HEAD",
            ],
        );
        remove_task_worktree(root_str, wt_str, Some(false), None)
            .expect("remove worktree limpa sem force");
        fs::remove_dir_all(temp).expect("limpa fixture");
    }

    #[test]
    fn detects_rust_and_node_stacks() {
        let dir = std::env::temp_dir().join(format!("agork_dev_harness_{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        fs::write(dir.join("Cargo.toml"), "[package]\nname = \"demo\"\n").unwrap();
        fs::write(
            dir.join("package.json"),
            r#"{"scripts":{"build":"vite build","test":"vitest"}}"#,
        )
        .unwrap();

        let detected = detect_checks_in_dir(&dir);
        let _ = fs::remove_dir_all(&dir);

        assert!(detected.stacks.contains(&"Rust".to_string()));
        assert!(detected.stacks.contains(&"Node/TypeScript".to_string()));
        assert!(detected.checks.iter().any(|c| c.id == "rust-test"));
        assert!(detected.checks.iter().any(|c| c.id == "node-build"));
    }
}
