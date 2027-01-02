//! Planejamento e execução de verificações do código alterado.
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use agork_adapters::process::{
    configure_process_group, find_executable, path_dos_processos, terminate_process_group,
};
use agork_core::Tool;
use agork_store::{QualityCheckRecord, QualityGateRecord};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tauri::{Emitter, Manager, State};

use crate::erro::ErroApp;
use crate::state::{bloquear, AppState};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GateRequest {
    pub root: String,
    pub project_root: String,
    pub thread_id: Option<String>,
    pub run_id: Option<String>,
    pub trigger: String,
    pub changed_files: Vec<String>,
    pub check_ids: Option<Vec<String>>,
    #[serde(default)]
    pub custom_checks: Vec<CustomCheck>,
    pub approved_signature: Option<String>,
    #[serde(default)]
    pub origin_run_id: Option<String>,
    #[serde(default)]
    pub attempt: u32,
    #[serde(default)]
    pub fix_run_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomCheck {
    pub id: String,
    pub label: String,
    pub kind: String,
    pub command: String,
    pub args: Vec<String>,
    pub working_dir: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GateCheck {
    pub id: String,
    pub label: String,
    pub kind: String,
    pub command: String,
    pub args: Vec<String>,
    pub cwd: String,
    pub needs_node_modules: bool,
    pub required: bool,
    pub timeout_seconds: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GatePreview {
    pub checks: Vec<GateCheck>,
    pub signature: String,
    pub warnings: Vec<String>,
    pub shared_rules: bool,
    pub approval_commands: Vec<String>,
    pub approval_root: Option<String>,
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn safe_relative(path: &str) -> bool {
    !path.is_empty()
        && Path::new(path)
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
}

fn nearest(root: &Path, path: &Path, marker: &str) -> Option<PathBuf> {
    path.ancestors()
        .take_while(|dir| dir.starts_with(root))
        .find(|dir| dir.join(marker).is_file())
        .map(Path::to_path_buf)
}

fn cargo_workspace(root: &Path, package: &Path) -> PathBuf {
    package
        .ancestors()
        .take_while(|dir| dir.starts_with(root))
        .find(|dir| {
            fs::read_to_string(dir.join("Cargo.toml"))
                .is_ok_and(|text| text.lines().any(|line| line.trim() == "[workspace]"))
        })
        .unwrap_or(package)
        .to_path_buf()
}

fn node_manager(root: &Path, package: &Path) -> &'static str {
    for dir in package.ancestors().take_while(|dir| dir.starts_with(root)) {
        for (lock, manager) in [
            ("pnpm-lock.yaml", "pnpm"),
            ("yarn.lock", "yarn"),
            ("bun.lock", "bun"),
            ("bun.lockb", "bun"),
            ("package-lock.json", "npm"),
        ] {
            if dir.join(lock).is_file() {
                return manager;
            }
        }
    }
    "npm"
}

fn add_check(
    checks: &mut BTreeMap<String, GateCheck>,
    root: &Path,
    cwd: &Path,
    kind: &str,
    command: &str,
    args: &[&str],
    node: bool,
) {
    let rel = cwd.strip_prefix(root).unwrap_or(cwd).to_string_lossy();
    let id = digest(format!("{rel}\0{command}\0{}", args.join("\0")).as_bytes())[..20].to_owned();
    let label = format!(
        "{}{} {}",
        if rel.is_empty() {
            String::new()
        } else {
            format!("{rel}: ")
        },
        command,
        args.join(" ")
    );
    checks.insert(
        id.clone(),
        GateCheck {
            id,
            label,
            kind: kind.into(),
            command: command.into(),
            args: args.iter().map(|s| (*s).into()).collect(),
            cwd: cwd.to_string_lossy().into_owned(),
            needs_node_modules: node,
            required: true,
            timeout_seconds: None,
        },
    );
}

fn validated_root(request: &GateRequest) -> Result<PathBuf, String> {
    let root = PathBuf::from(&request.root)
        .canonicalize()
        .map_err(|e| e.to_string())?;
    let project = PathBuf::from(&request.project_root)
        .canonicalize()
        .map_err(|e| e.to_string())?;
    if !root.starts_with(&project) {
        let mut registered = false;
        for candidate in root.ancestors().filter(|p| p.join(".git").exists()) {
            if crate::run::run_snapshots::registered_worktree(&project, candidate).is_ok() {
                registered = true;
                break;
            }
        }
        if !registered {
            return Err("Pasta fora do projeto e das worktrees registradas.".into());
        }
    }
    Ok(root)
}

pub fn preview(request: &GateRequest) -> Result<GatePreview, String> {
    let root = validated_root(request)?;
    if let Some(rules) = crate::quality_rules::read(&root)? {
        return shared_preview(request, &root, rules);
    }
    detected_preview(request)
}

fn detected_preview(request: &GateRequest) -> Result<GatePreview, String> {
    let root = validated_root(request)?;
    // A correção confere os mesmos comandos da entrega: testes e build só rodam no PR.
    let manual = matches!(request.trigger.as_str(), "manual" | "prePr");
    let mut checks = BTreeMap::new();
    let mut scripts = BTreeMap::new();
    let mut covered = false;
    for file in &request.changed_files {
        if !safe_relative(file) {
            continue;
        }
        let path = root.join(file);
        let parent = path.parent().unwrap_or(&root);
        let extension = path
            .extension()
            .and_then(|x| x.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        match extension.as_str() {
            "rs" => {
                if let Some(package) = nearest(&root, parent, "Cargo.toml") {
                    covered = true;
                    let workspace = cargo_workspace(&root, &package);
                    add_check(
                        &mut checks,
                        &root,
                        &workspace,
                        "format",
                        "cargo",
                        &["fmt", "--all", "--", "--check"],
                        false,
                    );
                    add_check(
                        &mut checks,
                        &root,
                        &workspace,
                        "lint",
                        "cargo",
                        &[
                            "clippy",
                            "--workspace",
                            "--all-targets",
                            "--",
                            "-D",
                            "warnings",
                        ],
                        false,
                    );
                    if manual {
                        add_check(
                            &mut checks,
                            &root,
                            &workspace,
                            "test",
                            "cargo",
                            &["test", "--workspace"],
                            false,
                        );
                    }
                }
            }
            "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "css" | "scss" => {
                if let Some(package) = nearest(&root, parent, "package.json") {
                    covered = true;
                    let package_key = package.to_string_lossy().into_owned();
                    if scripts.contains_key(&package_key) {
                        continue;
                    }
                    let raw = fs::read_to_string(package.join("package.json"))
                        .map_err(|e| e.to_string())?;
                    let json: Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
                    let package_scripts = json.get("scripts").and_then(Value::as_object);
                    scripts.insert(
                        package.to_string_lossy().into_owned(),
                        json.get("scripts").cloned().unwrap_or(Value::Null),
                    );
                    let manager = node_manager(&root, &package);
                    for (script, kind) in [
                        ("format:check", "format"),
                        ("lint", "lint"),
                        ("typecheck", "typecheck"),
                        ("test", "test"),
                        ("build", "build"),
                    ] {
                        if (!manual && matches!(kind, "test" | "build"))
                            || !package_scripts.is_some_and(|s| s.contains_key(script))
                        {
                            continue;
                        }
                        add_check(
                            &mut checks,
                            &root,
                            &package,
                            kind,
                            manager,
                            &["run", script],
                            true,
                        );
                    }
                    if !package_scripts.is_some_and(|s| s.contains_key("typecheck"))
                        && package.join("tsconfig.json").is_file()
                    {
                        add_check(
                            &mut checks,
                            &root,
                            &package,
                            "typecheck",
                            "tsc",
                            &["--noEmit"],
                            true,
                        );
                    }
                }
            }
            "py" => {
                if let Some(package) = nearest(&root, parent, "pyproject.toml") {
                    covered = true;
                    let config =
                        fs::read_to_string(package.join("pyproject.toml")).unwrap_or_default();
                    if config.contains("ruff") {
                        add_check(
                            &mut checks,
                            &root,
                            &package,
                            "lint",
                            "ruff",
                            &["check", "."],
                            false,
                        );
                    }
                    if config.contains("mypy") {
                        add_check(
                            &mut checks,
                            &root,
                            &package,
                            "typecheck",
                            "mypy",
                            &["."],
                            false,
                        );
                    }
                    if manual {
                        add_check(&mut checks, &root, &package, "test", "pytest", &[], false);
                    }
                }
            }
            "go" => {
                if let Some(package) = nearest(&root, parent, "go.mod") {
                    covered = true;
                    add_check(
                        &mut checks,
                        &root,
                        &package,
                        "lint",
                        "go",
                        &["vet", "./..."],
                        false,
                    );
                    if manual {
                        add_check(
                            &mut checks,
                            &root,
                            &package,
                            "test",
                            "go",
                            &["test", "./..."],
                            false,
                        );
                    }
                }
            }
            _ => {}
        }
    }
    if covered || manual {
        for custom in &request.custom_checks {
            let cwd = match custom.working_dir.as_deref().filter(|s| !s.is_empty()) {
                Some(".") => root.clone(),
                Some(path) if safe_relative(path) => root.join(path),
                Some(_) => return Err("diretório inválido na verificação personalizada".into()),
                None => root.clone(),
            };
            let id = format!("custom-{}", custom.id);
            checks.insert(
                id.clone(),
                GateCheck {
                    id,
                    label: custom.label.clone(),
                    kind: custom.kind.clone(),
                    command: custom.command.clone(),
                    args: custom.args.clone(),
                    cwd: cwd.to_string_lossy().into_owned(),
                    needs_node_modules: false,
                    required: request.trigger == "manual",
                    timeout_seconds: None,
                },
            );
        }
    }
    let mut checks: Vec<_> = checks.into_values().collect();
    if let Some(ids) = &request.check_ids {
        checks.retain(|check| ids.contains(&check.id) || ids.iter().any(|id| id == &check.kind));
    }
    let signature = digest(&serde_json::to_vec(&(&checks, &scripts)).map_err(|e| e.to_string())?);
    Ok(GatePreview {
        checks,
        signature,
        warnings: Vec::new(),
        shared_rules: false,
        approval_commands: Vec::new(),
        approval_root: None,
    })
}

pub(crate) fn detect_rule_suggestions(request: &GateRequest) -> Vec<Value> {
    let root = PathBuf::from(&request.root);
    let files = git_output(
        &root,
        &[
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ],
        &[],
    )
    .unwrap_or_default();
    let mut request = request.clone();
    request.changed_files = files
        .split(|b| *b == 0)
        .filter_map(|v| std::str::from_utf8(v).ok())
        .filter(|p| safe_relative(p))
        .map(str::to_owned)
        .collect();
    let Ok(plan) = detected_preview(&request) else {
        return Vec::new();
    };
    plan.checks.into_iter().map(|c| {
        let cwd = Path::new(&c.cwd).strip_prefix(&root).unwrap_or(Path::new(".")).to_string_lossy();
        let quote = |s: &str| if s.chars().all(|c| c.is_ascii_alphanumeric() || "-_./=".contains(c)) { s.to_owned() } else { format!("'{}'", s.replace('\'', "'\''")) };
        let command = std::iter::once(c.command.as_str()).chain(c.args.iter().map(String::as_str))
            .map(quote).collect::<Vec<_>>().join(" ");
        serde_json::json!({"id": c.id, "name": c.label, "command": command,
            "kind": c.kind, "when": if matches!(c.kind.as_str(), "test" | "build") { "pre-pr" } else { "delivery" },
            "required": true, "workingDir": if cwd.is_empty() { "." } else { &cwd }})
    }).collect()
}

fn shared_preview(
    request: &GateRequest,
    root: &Path,
    rules: crate::quality_rules::Rules,
) -> Result<GatePreview, String> {
    let mut checks = Vec::new();
    let mut approval_commands = Vec::new();
    for rule in &rules.checks {
        let cwd = crate::quality_rules::working_dir(root, rule.working_dir.as_deref())?;
        let command = if cfg!(windows) {
            rule.command_windows.as_deref().unwrap_or(&rule.command)
        } else {
            &rule.command
        };
        approval_commands.push(format!("[{}] {}: {}", rule.when, cwd.display(), command));
    }
    for custom in &request.custom_checks {
        let cwd = crate::quality_rules::working_dir(root, custom.working_dir.as_deref())?;
        approval_commands.push(format!(
            "[pessoal] {}: {} {}",
            cwd.display(),
            custom.command,
            custom.args.join(" ")
        ));
    }
    for rule in &rules.checks {
        let when = match request.trigger.as_str() {
            "delivery" | "fix" => rule.when == "delivery",
            "prePr" => rule.when == "delivery" || rule.when == "pre-pr",
            "manual" => true,
            _ => false,
        };
        if !when {
            continue;
        }
        if let Some(patterns) = &rule.paths {
            if request.trigger != "manual"
                && !request.changed_files.iter().any(|file| {
                    patterns
                        .iter()
                        .any(|p| crate::quality_rules::path_matches(p, file))
                })
            {
                continue;
            }
        }
        let cwd = crate::quality_rules::working_dir(root, rule.working_dir.as_deref())?;
        let command_text = if cfg!(windows) {
            rule.command_windows.as_deref().unwrap_or(&rule.command)
        } else {
            &rule.command
        };
        let (command, args) = if cfg!(windows) {
            ("cmd".to_owned(), vec!["/C".into(), command_text.into()])
        } else {
            ("sh".to_owned(), vec!["-lc".into(), command_text.into()])
        };
        checks.push(GateCheck {
            id: format!("rule-{}", rule.id),
            label: rule.name.clone(),
            kind: rule.kind.clone(),
            command,
            args,
            cwd: cwd.to_string_lossy().into_owned(),
            needs_node_modules: false,
            required: rule.required,
            timeout_seconds: rule.timeout_seconds,
        });
    }
    for custom in &request.custom_checks {
        let id = format!("custom-{}", custom.id);
        let cwd = crate::quality_rules::working_dir(root, custom.working_dir.as_deref())?;
        checks.push(GateCheck {
            id,
            label: custom.label.clone(),
            kind: custom.kind.clone(),
            command: custom.command.clone(),
            args: custom.args.clone(),
            cwd: cwd.to_string_lossy().into_owned(),
            needs_node_modules: false,
            required: request.trigger == "manual",
            timeout_seconds: None,
        });
    }
    if let Some(ids) = &request.check_ids {
        checks.retain(|c| ids.contains(&c.id) || ids.iter().any(|id| id == &c.kind));
    }
    let personal: Vec<_> = request.custom_checks.iter().map(|c| serde_json::json!({
        "id": c.id, "command": c.command, "args": c.args, "workingDir": c.working_dir, "kind": c.kind
    })).collect();
    let signature = digest(
        &serde_json::to_vec(&(root, crate::quality_rules::approval_data(&rules), personal))
            .map_err(|e| e.to_string())?,
    );
    Ok(GatePreview {
        checks,
        signature,
        warnings: crate::quality_rules::warnings(&rules),
        shared_rules: true,
        approval_commands,
        approval_root: Some(root.to_string_lossy().into_owned()),
    })
}

fn repository_roots(root: &Path, files: &[String]) -> Vec<PathBuf> {
    let mut roots = std::collections::BTreeSet::new();
    for file in files {
        if !safe_relative(file) {
            continue;
        }
        let path = root.join(file);
        if let Some(dir) = path.parent().and_then(|parent| {
            parent
                .ancestors()
                .take_while(|p| p.starts_with(root))
                .find(|p| p.join(".git").exists())
        }) {
            roots.insert(dir.to_path_buf());
        }
    }
    roots.into_iter().collect()
}

fn git_output(
    dir: &Path,
    args: &[&str],
    envs: &[(&str, &std::ffi::OsStr)],
) -> Result<Vec<u8>, String> {
    let executable = find_executable("git", Tool::Codex).map_err(|e| e.to_string())?;
    let mut command = Command::new(executable);
    command.current_dir(dir).args(args).stdin(Stdio::null());
    if let Some(path) = path_dos_processos() {
        command.env("PATH", path);
    }
    for (key, value) in envs {
        command.env(key, value);
    }
    let output = command.output().map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    Ok(output.stdout)
}

type Tree = BTreeMap<String, String>;

fn repository_tree(repo: &Path) -> Result<(String, Tree), String> {
    let git_path = |name: &str| -> Result<PathBuf, String> {
        let raw = git_output(repo, &["rev-parse", "--git-path", name], &[])?;
        let path = PathBuf::from(String::from_utf8_lossy(&raw).trim());
        Ok(if path.is_absolute() {
            path
        } else {
            repo.join(path)
        })
    };
    let index = git_path("index")?;
    let objects = git_path("objects")?;
    let temp = tempfile::tempdir().map_err(|e| e.to_string())?;
    let temp_index = temp.path().join("index");
    let temp_objects = temp.path().join("objects");
    fs::create_dir(&temp_objects).map_err(|e| e.to_string())?;
    if index.is_file() {
        fs::copy(&index, &temp_index).map_err(|e| e.to_string())?;
    }
    let envs = [
        ("GIT_INDEX_FILE", temp_index.as_os_str()),
        ("GIT_OBJECT_DIRECTORY", temp_objects.as_os_str()),
        ("GIT_ALTERNATE_OBJECT_DIRECTORIES", objects.as_os_str()),
    ];
    if !temp_index.exists() {
        git_output(repo, &["read-tree", "--empty"], &envs)?;
    }
    git_output(repo, &["add", "-A", "--", "."], &envs)?;
    let hash = String::from_utf8_lossy(&git_output(repo, &["write-tree"], &envs)?)
        .trim()
        .to_string();
    let entries = git_output(repo, &["ls-tree", "-r", "-z", &hash], &envs)?;
    let mut tree = Tree::new();
    for entry in entries.split(|b| *b == 0).filter(|e| !e.is_empty()) {
        if let Some(tab) = entry.iter().position(|b| *b == b'\t') {
            let metadata = String::from_utf8_lossy(&entry[..tab]);
            let name = String::from_utf8_lossy(&entry[tab + 1..]).into_owned();
            tree.insert(name, metadata.into_owned());
        }
    }
    Ok((hash, tree))
}

fn fingerprint(repos: &[PathBuf]) -> Option<(String, Tree)> {
    if repos.is_empty() {
        return None;
    }
    let mut hashes = BTreeMap::new();
    let mut files = Tree::new();
    for repo in repos {
        let (hash, tree) = repository_tree(repo).ok()?;
        let prefix = repo.to_string_lossy().into_owned();
        hashes.insert(prefix.clone(), hash);
        for (path, value) in tree {
            files.insert(format!("{prefix}/{path}"), value);
        }
    }
    Some((digest(&serde_json::to_vec(&hashes).ok()?), files))
}

fn strip_ansi(text: &str) -> String {
    let mut chars = text.chars().peekable();
    let mut clean = String::new();
    while let Some(ch) = chars.next() {
        if ch == '\u{1b}' && chars.peek() == Some(&'[') {
            chars.next();
            for code in chars.by_ref() {
                if ('@'..='~').contains(&code) {
                    break;
                }
            }
        } else if ch != '\r' {
            clean.push(ch);
        }
    }
    clean
}

fn read_tail(mut reader: impl Read) -> Vec<u8> {
    use std::collections::VecDeque;
    let mut tail = VecDeque::with_capacity(32768);
    let mut buf = [0; 4096];
    loop {
        match reader.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                for byte in &buf[..n] {
                    if tail.len() == 32768 {
                        tail.pop_front();
                    }
                    tail.push_back(*byte);
                }
            }
        }
    }
    tail.into_iter().collect()
}

pub(crate) fn drain_output(
    reader: impl Read + Send + 'static,
) -> std::sync::mpsc::Receiver<Vec<u8>> {
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = sender.send(read_tail(reader));
    });
    receiver
}

fn run_check(
    check: &GateCheck,
    root: &Path,
    cancel: &AtomicBool,
    timeout: Duration,
) -> QualityCheckRecord {
    let start = Instant::now();
    let mut result = QualityCheckRecord {
        check_id: check.id.clone(),
        label: check.label.clone(),
        kind: check.kind.clone(),
        status: "unavailable".into(),
        exit_code: None,
        duration_ms: 0,
        output: String::new(),
    };
    let cwd = PathBuf::from(&check.cwd);
    let valid_cwd = cwd
        .canonicalize()
        .ok()
        .filter(|path| path.starts_with(root));
    if valid_cwd.is_none() {
        result.output = "Diretório indisponível ou fora do projeto.".into();
        return result;
    }
    if check.needs_node_modules
        && !cwd
            .ancestors()
            .take_while(|p| p.starts_with(root))
            .any(|p| p.join("node_modules").is_dir())
    {
        result.output = "Dependências do projeto não instaladas.".into();
        return result;
    }
    let mut args = check.args.clone();
    let program = if cfg!(windows) && check.command == "sh" && args.len() == 2 && args[0] == "-lc" {
        args[0] = "/C".into();
        std::env::var("COMSPEC").unwrap_or_else(|_| "cmd.exe".into())
    } else {
        check.command.clone()
    };
    let executable = if check.command == "tsc" {
        cwd.ancestors()
            .take_while(|p| p.starts_with(root))
            .map(|p| {
                p.join("node_modules/.bin")
                    .join(if cfg!(windows) { "tsc.cmd" } else { "tsc" })
            })
            .find(|p| p.is_file())
    } else {
        find_executable(&program, Tool::Codex).ok()
    };
    let Some(executable) = executable else {
        result.output = format!("Programa indisponível: {}", check.command);
        return result;
    };
    if cancel.load(Ordering::SeqCst) {
        result.status = "cancelled".into();
        return result;
    }
    let mut command = Command::new(executable);
    command
        .current_dir(&cwd)
        .args(&args)
        .env("CI", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(path) = path_dos_processos() {
        command.env("PATH", path);
    }
    configure_process_group(&mut command);
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            result.output = error.to_string();
            return result;
        }
    };
    let stdout = child.stdout.take().map(drain_output);
    let stderr = child.stderr.take().map(drain_output);
    loop {
        if cancel.load(Ordering::SeqCst) {
            terminate_process_group(&mut child);
            result.status = "cancelled".into();
            break;
        }
        if start.elapsed() >= timeout {
            terminate_process_group(&mut child);
            result.status = "timed_out".into();
            break;
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                result.exit_code = status.code();
                result.status = if status.success() { "passed" } else { "failed" }.into();
                // Descendentes podem manter os pipes abertos mesmo após o processo principal sair.
                #[cfg(unix)]
                terminate_process_group(&mut child);
                break;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(error) => {
                terminate_process_group(&mut child);
                result.status = "failed".into();
                result.output = error.to_string();
                break;
            }
        }
    }
    let collect = |receiver: std::sync::mpsc::Receiver<Vec<u8>>| {
        receiver
            .recv_timeout(Duration::from_secs(1))
            .unwrap_or_default()
    };
    let stdout = stdout.map(collect).unwrap_or_default();
    let stderr = stderr.map(collect).unwrap_or_default();
    if result.status != "passed" {
        let clean = |bytes: &[u8]| {
            agork_adapters::tool_sanitize::redact_common_secrets(&strip_ansi(
                &String::from_utf8_lossy(bytes),
            ))
        };
        result.output = join_output(&clean(&stdout), &clean(&stderr), 8000);
    }
    result.duration_ms = start.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
    result
}

fn tail(text: &str, limit: usize) -> &str {
    let skip = text.chars().count().saturating_sub(limit);
    text.char_indices()
        .nth(skip)
        .map_or("", |(start, _)| &text[start..])
}

/// Guarda o fim das duas saídas. Sem dividir o espaço, avisos longos no stderr apagariam o
/// erro que o comando escreveu no stdout (caso do `cargo test`).
fn join_output(stdout: &str, stderr: &str, limit: usize) -> String {
    let (out, err) = (stdout.chars().count(), stderr.chars().count());
    let half = limit / 2;
    let out_limit = limit.saturating_sub(err.min(half));
    let err_limit = limit.saturating_sub(out.min(out_limit));
    format!("{}{}", tail(stdout, out_limit), tail(stderr, err_limit))
}

struct Job {
    root: String,
    cancel: Arc<AtomicBool>,
    active: bool,
}

fn jobs() -> &'static Mutex<HashMap<String, Job>> {
    static JOBS: OnceLock<Mutex<HashMap<String, Job>>> = OnceLock::new();
    JOBS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn persist(app: &tauri::AppHandle, gate: &QualityGateRecord) -> Result<(), String> {
    let state = app.state::<AppState>();
    let mut store = state.store.lock().map_err(|e| e.to_string())?;
    store.save_quality_gate(gate).map_err(|e| e.to_string())
}

fn emit(
    app: &tauri::AppHandle,
    kind: &str,
    gate: &QualityGateRecord,
    check: Option<&QualityCheckRecord>,
) {
    let _ = app.emit(
        "quality-gate-event",
        serde_json::json!({
            "kind": kind, "gateId": gate.id, "projectRoot": gate.project_root,
            "threadId": gate.thread_id, "runId": gate.run_id, "gate": gate, "check": check
        }),
    );
}

fn execute(
    app: tauri::AppHandle,
    mut gate: QualityGateRecord,
    checks: Vec<GateCheck>,
    request: GateRequest,
    signature: String,
) {
    let cancel = {
        let jobs = jobs().lock().expect("quality jobs");
        jobs.get(&gate.id).expect("quality job").cancel.clone()
    };
    loop {
        if cancel.load(Ordering::SeqCst) {
            break;
        }
        let mut jobs = jobs().lock().expect("quality jobs");
        let root = &gate.repo_path;
        if jobs.values().filter(|job| job.active).count() < 2
            && !jobs.values().any(|job| job.active && job.root == *root)
        {
            if let Some(job) = jobs.get_mut(&gate.id) {
                job.active = true;
            }
            break;
        }
        drop(jobs);
        std::thread::sleep(Duration::from_millis(50));
    }
    emit(&app, "started", &gate, None);
    let root = PathBuf::from(&gate.repo_path);
    let _lease = match crate::run::run_snapshots::WorkspaceLease::acquire(&root, &cancel) {
        Ok(lease) => lease,
        Err(_) => {
            cancel.store(true, Ordering::SeqCst);
            None
        }
    };
    if _lease.is_none() {
        cancel.store(true, Ordering::SeqCst);
    }
    let mut repos = repository_roots(&root, &request.changed_files);
    if repos.is_empty() && root.join(".git").exists() {
        repos.push(root.clone());
    }
    let before = if cancel.load(Ordering::SeqCst) {
        None
    } else {
        fingerprint(&repos)
    };
    for (index, check) in checks.iter().enumerate() {
        if cancel.load(Ordering::SeqCst) {
            gate.checks[index].status = "cancelled".into();
            continue;
        }
        if !preview(&request).is_ok_and(|plan| plan.signature == signature) {
            gate.checks[index].status = "skipped".into();
            gate.checks[index].output =
                "Os comandos mudaram. Confirme a nova lista antes de executar.".into();
            continue;
        }
        gate.checks[index].status = "running".into();
        let _ = persist(&app, &gate);
        emit(&app, "check-started", &gate, Some(&gate.checks[index]));
        let timeout = Duration::from_secs(check.timeout_seconds.unwrap_or({
            if matches!(check.kind.as_str(), "test" | "build") {
                1200
            } else {
                300
            }
        }));
        gate.checks[index] = run_check(check, &root, &cancel, timeout);
        if !check.required
            && matches!(
                gate.checks[index].status.as_str(),
                "failed" | "timed_out" | "unavailable"
            )
        {
            gate.checks[index].status = "warning".into();
        }
        let _ = persist(&app, &gate);
        emit(&app, "check-finished", &gate, Some(&gate.checks[index]));
    }
    let after = if cancel.load(Ordering::SeqCst) {
        None
    } else {
        fingerprint(&repos)
    };
    gate.fingerprint = after.as_ref().map(|(hash, _)| hash.clone());
    if let (Some((old_hash, old)), Some((new_hash, new))) = (&before, &after) {
        gate.stale = old_hash != new_hash;
        if gate.stale {
            let paths: std::collections::BTreeSet<_> = old.keys().chain(new.keys()).collect();
            gate.changed_during = paths
                .into_iter()
                .filter(|path| old.get(*path) != new.get(*path))
                .cloned()
                .collect();
        }
    } else {
        gate.stale = before.is_some() != after.is_some();
    }
    gate.status = if cancel.load(Ordering::SeqCst) {
        "cancelled"
    } else if gate
        .checks
        .iter()
        .any(|c| matches!(c.status.as_str(), "failed" | "timed_out"))
    {
        "failed"
    } else if gate
        .checks
        .iter()
        .any(|c| c.status != "passed" && c.status != "warning")
    {
        "incomplete"
    } else {
        "passed"
    }
    .into();
    gate.finished_at = Some(now());
    let _ = persist(&app, &gate);
    drop(_lease);
    if request.trigger == "delivery" {
        crate::quality_fix::after_delivery(app.clone(), gate.clone(), request);
    }
    jobs().lock().expect("quality jobs").remove(&gate.id);
    emit(&app, "finished", &gate, None);
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GateRepository {
    pub root: String,
    pub changed_files: Vec<String>,
}

#[tauri::command]
pub fn quality_gate_repositories(request: GateRequest) -> Result<Vec<GateRepository>, ErroApp> {
    let root = validated_root(&request).map_err(ErroApp::interno)?;
    let repos = repository_roots(&root, &request.changed_files);
    let mut groups = BTreeMap::<PathBuf, Vec<String>>::new();
    for file in request.changed_files {
        if !safe_relative(&file) {
            continue;
        }
        let path = root.join(&file);
        let repo = repos
            .iter()
            .filter(|repo| path.starts_with(repo))
            .max_by_key(|repo| repo.components().count())
            .unwrap_or(&root);
        let relative = path
            .strip_prefix(repo)
            .map_err(ErroApp::interno)?
            .to_string_lossy()
            .into_owned();
        groups.entry(repo.clone()).or_default().push(relative);
    }
    Ok(groups
        .into_iter()
        .map(|(root, changed_files)| GateRepository {
            root: root.to_string_lossy().into_owned(),
            changed_files,
        })
        .collect())
}

#[tauri::command]
pub fn preview_quality_gate(request: GateRequest) -> Result<GatePreview, ErroApp> {
    preview(&request).map_err(ErroApp::interno)
}

fn shared_approved(plan: &GatePreview, prefs: Option<&QualityPreferences>, root: &str) -> bool {
    !plan.shared_rules
        || prefs.is_some_and(|p| p.approved_signatures.get(root) == Some(&plan.signature))
}

#[tauri::command]
pub async fn start_quality_gate(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    request: GateRequest,
) -> Result<String, ErroApp> {
    state.ensure_writable_store()?;
    if request.trigger == "delivery" {
        let prefs = bloquear(&state.store)?
            .setting(&format!("quality.preferences:{}", request.project_root))
            .map_err(ErroApp::interno)?
            .and_then(|raw| serde_json::from_str::<QualityPreferences>(&raw).ok());
        if prefs.is_some_and(|p| p.auto_enabled == Some(false)) {
            return Err(ErroApp::interno(
                "A verificação automática está desligada neste computador.",
            ));
        }
    }
    if !matches!(
        request.trigger.as_str(),
        "delivery" | "manual" | "prePr" | "fix"
    ) {
        return Err(ErroApp::interno("origem da verificação inválida"));
    }
    let plan = preview(&request).map_err(ErroApp::interno)?;
    if plan.shared_rules {
        let root = validated_root(&request)
            .map_err(ErroApp::interno)?
            .to_string_lossy()
            .into_owned();
        let prefs = bloquear(&state.store)?
            .setting(&format!("quality.preferences:{}", request.project_root))
            .map_err(ErroApp::interno)?
            .and_then(|raw| serde_json::from_str::<QualityPreferences>(&raw).ok());
        if !shared_approved(&plan, prefs.as_ref(), &root) {
            return Err(ErroApp::interno(
                "Confirme os comandos atuais do agork.quality.json antes de executar.",
            ));
        }
    }
    if request.approved_signature.as_deref() != Some(plan.signature.as_str()) {
        return Err(ErroApp::interno(
            "confirme os comandos atuais antes de executar",
        ));
    }
    if plan.checks.is_empty() {
        return Err(ErroApp::interno("nenhuma verificação disponível"));
    }
    let root = PathBuf::from(&request.root)
        .canonicalize()
        .map_err(ErroApp::interno)?;
    let branch = git_output(&root, &["symbolic-ref", "--short", "-q", "HEAD"], &[])
        .ok()
        .map(|bytes| String::from_utf8_lossy(&bytes).trim().to_string());
    let id = uuid::Uuid::new_v4().to_string();
    let gate = QualityGateRecord {
        id: id.clone(),
        project_root: request.project_root.clone(),
        repo_path: root.to_string_lossy().into_owned(),
        branch,
        thread_id: request.thread_id.clone(),
        run_id: request.run_id.clone(),
        trigger: request.trigger.clone(),
        status: "running".into(),
        fingerprint: None,
        request: serde_json::to_value(&request).ok(),
        origin_run_id: request
            .origin_run_id
            .clone()
            .or_else(|| request.run_id.clone()),
        attempt: request.attempt,
        fix_run_id: request.fix_run_id.clone(),
        stale: false,
        changed_during: Vec::new(),
        started_at: now(),
        finished_at: None,
        checks: plan
            .checks
            .iter()
            .map(|c| QualityCheckRecord {
                check_id: c.id.clone(),
                label: c.label.clone(),
                kind: c.kind.clone(),
                status: "queued".into(),
                exit_code: None,
                duration_ms: 0,
                output: String::new(),
            })
            .collect(),
    };
    persist(&app, &gate).map_err(ErroApp::interno)?;
    jobs().lock().map_err(ErroApp::interno)?.insert(
        id.clone(),
        Job {
            root: gate.repo_path.clone(),
            cancel: Arc::new(AtomicBool::new(false)),
            active: false,
        },
    );
    std::thread::spawn(move || execute(app, gate, plan.checks, request, plan.signature));
    Ok(id)
}

#[tauri::command]
pub fn cancel_quality_gate(gate_id: String) {
    if let Ok(jobs) = jobs().lock() {
        if let Some(job) = jobs.get(&gate_id) {
            job.cancel.store(true, Ordering::SeqCst);
        }
    }
}

pub fn cancel_all_quality_gates() {
    if let Ok(jobs) = jobs().lock() {
        for job in jobs.values() {
            job.cancel.store(true, Ordering::SeqCst);
        }
    }
    let deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < deadline {
        if jobs().lock().map_or(true, |jobs| jobs.is_empty()) {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[tauri::command]
pub fn invalidate_unfingerprinted_quality_gates(
    state: State<'_, AppState>,
    project_root: String,
) -> Result<(), ErroApp> {
    bloquear(&state.store)?
        .invalidate_unfingerprinted_quality_gates(&project_root)
        .map_err(ErroApp::interno)
}

#[tauri::command]
pub async fn refresh_quality_gate(
    app: tauri::AppHandle,
    gate_id: String,
) -> Result<Option<QualityGateRecord>, ErroApp> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let mut gate = bloquear(&state.store)?
            .get_quality_gate(&gate_id)
            .map_err(ErroApp::interno)?;
        if let Some(gate) = &mut gate {
            if gate.finished_at.is_some() {
                if let Some(saved) = &gate.fingerprint {
                    let root = PathBuf::from(&gate.repo_path);
                    gate.stale = fingerprint(&[root]).is_none_or(|(current, _)| &current != saved);
                }
            }
        }
        Ok(gate)
    })
    .await
    .map_err(ErroApp::interno)?
}

#[tauri::command]
pub fn quality_gate_report(
    state: State<'_, AppState>,
    project_root: String,
) -> Result<agork_store::QualityReportStats, ErroApp> {
    bloquear(&state.store)?
        .quality_report_stats(&project_root)
        .map_err(ErroApp::interno)
}

#[tauri::command]
pub async fn quality_gate_overview(
    app: tauri::AppHandle,
    project_roots: Vec<String>,
    refresh: bool,
) -> Result<Vec<agork_store::QualityGateSummary>, ErroApp> {
    tauri::async_runtime::spawn_blocking(move || {
        type Cached = (Instant, i64, Option<String>, Option<String>);
        static CACHE: std::sync::OnceLock<std::sync::Mutex<HashMap<String, Cached>>> =
            std::sync::OnceLock::new();
        let state = app.state::<AppState>();
        let mut summaries = bloquear(&state.store)?
            .quality_gate_overview(&project_roots)
            .map_err(ErroApp::interno)?;
        let mut cache = CACHE
            .get_or_init(Default::default)
            .lock()
            .map_err(ErroApp::interno)?;
        for gate in &mut summaries {
            let root = PathBuf::from(&gate.repo_path);
            let expired = cache
                .get(&gate.repo_path)
                .is_none_or(|(at, _, _, _)| at.elapsed() >= Duration::from_secs(30));
            if !cache.contains_key(&gate.repo_path) || (refresh && expired) {
                let branch = git_output(&root, &["symbolic-ref", "--short", "-q", "HEAD"], &[])
                    .ok()
                    .map(|b| String::from_utf8_lossy(&b).trim().to_owned());
                let hash = fingerprint(&[root]).map(|(hash, _)| hash);
                cache.insert(
                    gate.repo_path.clone(),
                    (Instant::now(), now(), branch, hash),
                );
            }
            if let Some((_, checked_at, branch, hash)) = cache.get(&gate.repo_path) {
                gate.current_branch = branch.clone();
                if gate.finished_at.is_some() && gate.content_checked_at <= *checked_at {
                    gate.stale = gate
                        .fingerprint
                        .as_ref()
                        .is_none_or(|saved| hash.as_ref() != Some(saved));
                }
            }
        }
        Ok(summaries)
    })
    .await
    .map_err(ErroApp::interno)?
}

#[tauri::command]
pub fn read_quality_gate_file(
    state: State<'_, AppState>,
    gate_id: String,
    path: String,
) -> Result<String, ErroApp> {
    let gate = bloquear(&state.store)?
        .get_quality_gate(&gate_id)
        .map_err(ErroApp::interno)?
        .ok_or_else(|| ErroApp::interno("verificação não encontrada"))?;
    let root = PathBuf::from(gate.repo_path)
        .canonicalize()
        .map_err(ErroApp::interno)?;
    let relative = if Path::new(&path).is_absolute() {
        PathBuf::from(&path)
            .strip_prefix(&root)
            .map_err(ErroApp::interno)?
            .to_path_buf()
    } else {
        PathBuf::from(&path)
    };
    if !safe_relative(&relative.to_string_lossy()) {
        return Err(ErroApp::interno("caminho inválido"));
    }
    let file = root
        .join(relative)
        .canonicalize()
        .map_err(ErroApp::interno)?;
    if !file.starts_with(&root) || fs::metadata(&file).map_err(ErroApp::interno)?.len() > 1_000_000
    {
        return Err(ErroApp::interno("arquivo fora do projeto ou muito grande"));
    }
    fs::read_to_string(file).map_err(ErroApp::interno)
}

#[tauri::command]
pub fn get_quality_gate(
    state: State<'_, AppState>,
    gate_id: String,
) -> Result<Option<QualityGateRecord>, ErroApp> {
    bloquear(&state.store)?
        .get_quality_gate(&gate_id)
        .map_err(ErroApp::interno)
}

#[tauri::command]
pub fn list_quality_gates(
    state: State<'_, AppState>,
    project_root: String,
    thread_id: Option<String>,
    limit: Option<usize>,
) -> Result<Vec<QualityGateRecord>, ErroApp> {
    bloquear(&state.store)?
        .list_quality_gates(&project_root, thread_id.as_deref(), limit.unwrap_or(50))
        .map_err(ErroApp::interno)
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QualityPreferences {
    #[serde(default)]
    pub custom_checks: Vec<CustomCheck>,
    pub approved_signature: Option<String>,
    #[serde(default)]
    pub approved_signatures: BTreeMap<String, String>,
    pub auto_enabled: Option<bool>,
    pub selected_check_ids: Option<Vec<String>>,
    pub auto_fix_enabled: Option<bool>,
    pub max_fix_attempts: Option<u32>,
}

#[tauri::command]
pub fn get_quality_preferences(
    state: State<'_, AppState>,
    project_root: String,
) -> Result<Option<QualityPreferences>, ErroApp> {
    let store = bloquear(&state.store)?;
    store
        .setting(&format!("quality.preferences:{project_root}"))
        .map_err(ErroApp::interno)?
        .map(|raw| serde_json::from_str(&raw).map_err(ErroApp::interno))
        .transpose()
}

#[tauri::command]
pub fn set_quality_preferences(
    state: State<'_, AppState>,
    project_root: String,
    preferences: QualityPreferences,
) -> Result<(), ErroApp> {
    state.ensure_writable_store()?;
    let value = serde_json::to_string(&preferences).map_err(ErroApp::interno)?;
    bloquear(&state.store)?
        .set_setting(&format!("quality.preferences:{project_root}"), &value)
        .map_err(ErroApp::interno)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn correction_rechecks_only_what_the_delivery_ran() {
        let dir = tempfile::tempdir().unwrap();
        put(dir.path(), "tsconfig.json", "{}");
        put(
            dir.path(),
            "package.json",
            r#"{"scripts":{"lint":"x","test":"x","build":"x"}}"#,
        );
        let mut req = request(dir.path(), &["src/a.ts"]);
        let delivery = preview(&req).unwrap();
        req.trigger = "fix".into();
        assert_eq!(preview(&req).unwrap().signature, delivery.signature);
        put(
            dir.path(),
            "agork.quality.json",
            r#"{"version":1,"checks":[
              {"id":"lint","name":"Lint","command":"x","kind":"lint","when":"delivery","required":true},
              {"id":"test","name":"Tests","command":"x","kind":"test","when":"pre-pr","required":true}]}"#,
        );
        let plan = preview(&req).unwrap();
        assert_eq!(plan.checks.len(), 1);
        assert_eq!(plan.checks[0].id, "rule-lint");
    }

    #[test]
    fn long_stderr_does_not_hide_the_failure_in_stdout() {
        let noise = "aviso ".repeat(5000);
        let joined = join_output("teste falhou\n", &noise, 8000);
        assert!(joined.starts_with("teste falhou"));
        assert_eq!(joined.chars().count(), 8000);
        let both = join_output(&format!("{noise}FIM"), &noise, 8000);
        assert!(both.contains("FIM"));
        assert_eq!(both.chars().count(), 8000);
        assert_eq!(join_output(&noise, "", 8000).chars().count(), 8000);
        assert_eq!(join_output("a", "b", 8000), "ab");
    }

    #[test]
    fn shared_rules_select_by_trigger_and_require_fresh_approval() {
        let dir = tempfile::tempdir().unwrap();
        let raw = r#"{"version":1,"autoFix":{"enabled":false,"maxAttempts":1},"checks":[
          {"id":"lint","name":"Lint","command":"echo lint","kind":"lint","when":"delivery","required":true,"paths":["src/**"]},
          {"id":"test","name":"Tests","command":"echo test","kind":"test","when":"pre-pr","required":false,"timeoutSeconds":12},
          {"id":"manual","name":"Manual","command":"echo manual","kind":"custom","when":"manual","required":true}
        ]}"#;
        put(dir.path(), "agork.quality.json", raw);
        let mut req = request(dir.path(), &["src/lib.rs"]);
        let delivery = preview(&req).unwrap();
        assert_eq!(delivery.checks.len(), 1);
        assert_eq!(delivery.approval_commands.len(), 3);
        let root = dir
            .path()
            .canonicalize()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        assert!(!shared_approved(&delivery, None, &root));
        let mut prefs = QualityPreferences::default();
        prefs
            .approved_signatures
            .insert(root.clone(), delivery.signature.clone());
        assert!(shared_approved(&delivery, Some(&prefs), &root));
        req.trigger = "prePr".into();
        let pr = preview(&req).unwrap();
        assert_eq!(pr.checks.len(), 2);
        assert!(!pr.checks[1].required);
        assert_eq!(pr.checks[1].timeout_seconds, Some(12));
        assert_eq!(pr.signature, delivery.signature);
        req.changed_files = vec!["docs/readme.md".into()];
        req.trigger = "delivery".into();
        assert!(preview(&req).unwrap().checks.is_empty());
        std::fs::write(
            dir.path().join("agork.quality.json"),
            raw.replace("Lint", "Novo nome"),
        )
        .unwrap();
        assert_eq!(preview(&req).unwrap().signature, delivery.signature);
        std::fs::write(
            dir.path().join("agork.quality.json"),
            raw.replace("echo lint", "echo changed"),
        )
        .unwrap();
        assert!(!shared_approved(
            &preview(&req).unwrap(),
            Some(&prefs),
            &root
        ));
        std::fs::write(dir.path().join("agork.quality.json"), "{").unwrap();
        assert!(preview(&req).is_err());
    }

    fn put(root: &Path, path: &str, contents: &str) {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    fn request(root: &Path, files: &[&str]) -> GateRequest {
        GateRequest {
            root: root.to_string_lossy().into_owned(),
            project_root: root.to_string_lossy().into_owned(),
            thread_id: None,
            run_id: None,
            trigger: "delivery".into(),
            changed_files: files.iter().map(|s| (*s).into()).collect(),
            check_ids: None,
            custom_checks: vec![],
            approved_signature: None,
            origin_run_id: None,
            attempt: 0,
            fix_run_id: None,
        }
    }

    #[test]
    fn detects_only_changed_packages_and_rechecks_scripts() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        put(root, "Cargo.toml", "[workspace]\nmembers = ['crates/a']\n");
        put(root, "crates/a/Cargo.toml", "[package]\nname='a'\n");
        put(
            root,
            "web/package.json",
            r#"{"scripts":{"lint":"eslint .","test":"vitest"}} "#,
        );
        put(root, "web/tsconfig.json", "{}");
        put(root, "pnpm-lock.yaml", "");
        put(root, "web/src/a.ts", "");
        let web = preview(&request(root, &["web/src/a.ts"])).unwrap();
        assert!(web
            .checks
            .iter()
            .any(|c| c.command == "pnpm" && c.kind == "lint"));
        assert!(web.checks.iter().any(|c| c.command == "tsc"));
        assert!(!web
            .checks
            .iter()
            .any(|c| c.command == "cargo" || c.kind == "test"));
        put(
            root,
            "web/package.json",
            r#"{"scripts":{"lint":"eslint --fix .","test":"vitest"}} "#,
        );
        assert_ne!(
            web.signature,
            preview(&request(root, &["web/src/a.ts"]))
                .unwrap()
                .signature
        );
        let rust = preview(&request(root, &["crates/a/src/lib.rs"])).unwrap();
        assert!(rust
            .checks
            .iter()
            .all(|c| Path::new(&c.cwd) == root.canonicalize().unwrap() && c.command == "cargo"));
        assert!(rust.checks.iter().any(|c| c.kind == "format"));
        assert!(preview(&request(root, &["README.md"]))
            .unwrap()
            .checks
            .is_empty());
    }

    #[test]
    fn detects_package_managers_and_manual_checks() {
        for (lock, manager) in [
            ("pnpm-lock.yaml", "pnpm"),
            ("yarn.lock", "yarn"),
            ("bun.lock", "bun"),
            ("bun.lockb", "bun"),
            ("package-lock.json", "npm"),
        ] {
            let dir = tempfile::tempdir().unwrap();
            put(dir.path(), lock, "");
            put(
                dir.path(),
                "package.json",
                r#"{"scripts":{"test":"test","build":"build","lint":"lint"}}"#,
            );
            let mut req = request(dir.path(), &["src/a.ts"]);
            assert!(preview(&req)
                .unwrap()
                .checks
                .iter()
                .any(|c| c.command == manager));
            req.trigger = "prePr".into();
            assert!(preview(&req)
                .unwrap()
                .checks
                .iter()
                .any(|c| c.kind == "test"));
        }
    }

    #[test]
    fn detects_python_go_and_rejects_external_custom_directory() {
        let dir = tempfile::tempdir().unwrap();
        put(dir.path(), "pyproject.toml", "[tool.ruff]\n[tool.mypy]\n");
        put(dir.path(), "go.mod", "module example");
        let mut req = request(dir.path(), &["a.py", "b.go"]);
        let plan = preview(&req).unwrap();
        assert!(plan.checks.iter().any(|c| c.command == "ruff"));
        assert!(plan.checks.iter().any(|c| c.command == "mypy"));
        assert!(plan.checks.iter().any(|c| c.command == "go"));
        req.custom_checks.push(CustomCheck {
            id: "a".into(),
            label: "a".into(),
            kind: "custom".into(),
            command: "sh".into(),
            args: vec![],
            working_dir: Some("../outside".into()),
        });
        assert!(preview(&req).is_err());
    }

    #[test]
    fn fingerprint_ignores_commit_and_ignored_files_without_touching_index() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        git_output(root, &["init", "-q"], &[]).unwrap();
        put(root, ".gitignore", "*.ignored\n");
        put(root, "a.txt", "one");
        git_output(root, &["add", "."], &[]).unwrap();
        let index = fs::read(root.join(".git/index")).unwrap();
        let (before, _) = repository_tree(root).unwrap();
        assert_eq!(index, fs::read(root.join(".git/index")).unwrap());
        git_output(
            root,
            &[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
                "commit",
                "-qm",
                "initial",
            ],
            &[],
        )
        .unwrap();
        assert_eq!(before, repository_tree(root).unwrap().0);
        put(root, "a.ignored", "ignored");
        assert_eq!(before, repository_tree(root).unwrap().0);
        put(root, "a.txt", "two");
        assert_ne!(before, repository_tree(root).unwrap().0);
        put(root, "new.txt", "new");
        let (_, tree) = repository_tree(root).unwrap();
        assert!(tree.contains_key("new.txt"));
    }

    #[test]
    fn groups_nested_repositories() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        git_output(root, &["init", "-q"], &[]).unwrap();
        fs::create_dir(root.join("nested")).unwrap();
        git_output(&root.join("nested"), &["init", "-q"], &[]).unwrap();
        let roots = repository_roots(root, &["a.rs".into(), "nested/b.ts".into()]);
        assert_eq!(roots.len(), 2);
        let groups = quality_gate_repositories(request(root, &["a.rs", "nested/b.ts"])).unwrap();
        assert!(groups
            .iter()
            .any(|g| g.root.ends_with("nested") && g.changed_files == ["b.ts"]));
    }

    #[cfg(unix)]
    #[test]
    fn output_is_cleaned_and_redacted_before_persistence() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let check = GateCheck {
            id: "redact".into(),
            label: "redact".into(),
            kind: "lint".into(),
            command: "sh".into(),
            args: vec![
                "-c".into(),
                "printf '\u{1b}[31mGITHUB_TOKEN=ghp_1234567890abcdef1234\u{1b}[0m\n'; exit 1"
                    .into(),
            ],
            cwd: root.to_string_lossy().into_owned(),
            needs_node_modules: false,
            required: true,
            timeout_seconds: None,
        };
        let result = run_check(
            &check,
            &root,
            &AtomicBool::new(false),
            Duration::from_secs(30),
        );
        assert_eq!(result.status, "failed");
        assert!(!result.output.contains("ghp_1234567890abcdef1234"));
        assert!(!result.output.contains('\u{1b}'));
    }

    #[cfg(unix)]
    #[test]
    fn timeout_and_cancel_terminate_child_processes() {
        for cancel_instead in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().canonicalize().unwrap();
            let check = GateCheck {
                id: "test".into(),
                label: "test".into(),
                kind: "test".into(),
                command: "sh".into(),
                args: vec!["-c".into(), "(sleep 2; touch marker) & wait".into()],
                cwd: root.to_string_lossy().into_owned(),
                needs_node_modules: false,
                required: true,
                timeout_seconds: None,
            };
            let cancel = Arc::new(AtomicBool::new(false));
            let worker = cancel.clone();
            let timer = std::thread::spawn(move || {
                if cancel_instead {
                    std::thread::sleep(Duration::from_millis(300));
                    worker.store(true, Ordering::SeqCst);
                }
            });
            let result = run_check(&check, &root, &cancel, Duration::from_millis(900));
            timer.join().unwrap();
            assert_eq!(
                result.status,
                if cancel_instead {
                    "cancelled"
                } else {
                    "timed_out"
                }
            );
            std::thread::sleep(Duration::from_millis(2100));
            assert!(!root.join("marker").exists());
        }
    }

    #[test]
    fn missing_program_is_unavailable() {
        let dir = tempfile::tempdir().unwrap();
        let check = GateCheck {
            id: "missing".into(),
            label: "missing".into(),
            kind: "lint".into(),
            command: "agork-nonexistent-check-program".into(),
            args: vec![],
            cwd: dir.path().to_string_lossy().into_owned(),
            needs_node_modules: false,
            required: true,
            timeout_seconds: None,
        };
        assert_eq!(
            run_check(
                &check,
                dir.path(),
                &AtomicBool::new(false),
                Duration::from_secs(1)
            )
            .status,
            "unavailable"
        );
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrQualityPlan {
    request: GateRequest,
    preview: GatePreview,
    fingerprint: Option<String>,
    reused: Vec<QualityCheckRecord>,
    latest: Vec<QualityCheckRecord>,
    local_head_sha: Option<String>,
    dirty: bool,
}

/// Monta a verificação completa apenas para o repositório que receberá o PR.
#[tauri::command]
pub async fn plan_pr_quality(
    app: tauri::AppHandle,
    project_root: String,
    repo_path: String,
) -> Result<PrQualityPlan, ErroApp> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let active = bloquear(&state.project)?
            .as_ref()
            .map(|p| p.root.clone())
            .ok_or_else(|| ErroApp::interno("Nenhum projeto aberto."))?;
        if active.canonicalize().ok() != PathBuf::from(&project_root).canonicalize().ok()
            || !PathBuf::from(&project_root).is_dir()
        {
            return Err(ErroApp::interno("O projeto informado não está aberto."));
        }
        let path = PathBuf::from(&repo_path);
        let root = if path.is_absolute() {
            path
        } else {
            PathBuf::from(&project_root).join(path)
        };
        let mut request = GateRequest {
            root: root.to_string_lossy().into_owned(),
            project_root: project_root.clone(),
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
        let root = validated_root(&request).map_err(ErroApp::interno)?;
        if !root.join(".git").exists() {
            return Err(ErroApp::interno(
                "Selecione a raiz do repositório que receberá o PR.",
            ));
        }
        request.root = root.to_string_lossy().into_owned();
        let files = git_output(
            &root,
            &[
                "ls-files",
                "-z",
                "--cached",
                "--others",
                "--exclude-standard",
            ],
            &[],
        )
        .map_err(ErroApp::interno)?;
        request.changed_files = files
            .split(|b| *b == 0)
            .filter(|v| !v.is_empty())
            .filter_map(|v| std::str::from_utf8(v).ok())
            .filter(|p| safe_relative(p))
            .map(str::to_owned)
            .collect();
        let store = bloquear(&state.store)?;
        let prefs: QualityPreferences = store
            .setting(&format!("quality.preferences:{project_root}"))
            .map_err(ErroApp::interno)?
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        request.custom_checks = prefs.custom_checks;
        let plan = preview(&request).map_err(ErroApp::interno)?;
        let current = fingerprint(std::slice::from_ref(&root)).map(|(hash, _)| hash);
        let mut reused = Vec::new();
        let mut latest: Vec<QualityCheckRecord> = Vec::new();
        if let Some(hash) = &current {
            let gates = store
                .list_quality_gates(&project_root, None, 200)
                .map_err(ErroApp::interno)?;
            for gate in gates {
                if gate.repo_path != request.root
                    || gate.stale
                    || gate.fingerprint.as_ref() != Some(hash)
                {
                    continue;
                }
                let Some(old) = gate
                    .request
                    .as_ref()
                    .and_then(|v| serde_json::from_value::<GateRequest>(v.clone()).ok())
                else {
                    continue;
                };
                let Ok(old_plan) = preview(&old) else {
                    continue;
                };
                if old.approved_signature.as_deref() != Some(&old_plan.signature) {
                    continue;
                }
                for check in &gate.checks {
                    if latest.iter().any(|r| r.check_id == check.check_id) {
                        continue;
                    }
                    let before = old_plan.checks.iter().find(|c| c.id == check.check_id);
                    let after = plan.checks.iter().find(|c| c.id == check.check_id);
                    if let (Some(a), Some(b)) = (before, after) {
                        if a.command == b.command
                            && a.args == b.args
                            && a.cwd == b.cwd
                            && a.kind == b.kind
                        {
                            if !latest.iter().any(|r| r.check_id == check.check_id) {
                                latest.push(check.clone());
                            }
                            if matches!(check.status.as_str(), "passed" | "warning") {
                                reused.push(check.clone());
                            }
                        }
                    }
                }
            }
        }
        let local_head_sha = git_output(&root, &["rev-parse", "HEAD"], &[])
            .ok()
            .map(|v| String::from_utf8_lossy(&v).trim().to_owned());
        let dirty = git_output(&root, &["status", "--porcelain=v1", "-z"], &[])
            .map_or(true, |v| !v.is_empty());
        Ok(PrQualityPlan {
            request,
            preview: plan,
            fingerprint: current,
            reused,
            latest,
            local_head_sha,
            dirty,
        })
    })
    .await
    .map_err(ErroApp::interno)?
}

pub(crate) fn pr_agent_instructions(
    project_root: &str,
    root: &Path,
    custom_checks: Vec<CustomCheck>,
) -> String {
    let mut text = String::from("\n\nAntes de abrir um pull request, execute o Quality Gate completo do repositório que receberá o PR. Inclua na descrição a seção Verificações com os resultados reais, inclusive falhas e comandos não executados. Preserve o modelo de PR existente. Peça autorização quando necessário e não publique saída completa ou segredos.");
    if !root.join(".git").exists() {
        return text;
    }
    let Ok(files) = git_output(
        root,
        &[
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ],
        &[],
    ) else {
        return text;
    };
    let request = GateRequest {
        root: root.to_string_lossy().into_owned(),
        project_root: project_root.into(),
        thread_id: None,
        run_id: None,
        trigger: "prePr".into(),
        changed_files: files
            .split(|b| *b == 0)
            .filter_map(|v| std::str::from_utf8(v).ok())
            .filter(|p| safe_relative(p))
            .map(str::to_owned)
            .collect(),
        check_ids: None,
        custom_checks,
        approved_signature: None,
        origin_run_id: None,
        attempt: 0,
        fix_run_id: None,
    };
    if let Ok(plan) = preview(&request) {
        for check in plan.checks {
            let line = format!(
                "\n- {}: {} {} (em {})",
                check.label,
                check.command,
                check.args.join(" "),
                check.cwd
            );
            text.push_str(&agork_adapters::tool_sanitize::redact_common_secrets(&line));
        }
    }
    text
}
