//! Captura arquivos de cada execução sem ler toda a árvore de um repositório Git.
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

const MAX_TEXT_BYTES: u64 = 1_000_000;
type Files = BTreeMap<String, String>;

static WORKSPACES: OnceLock<Mutex<BTreeSet<PathBuf>>> = OnceLock::new();

pub(crate) struct WorkspaceLease(PathBuf);

fn workspace_key(root: &Path) -> Result<PathBuf, String> {
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    Ok(git(&root, &["rev-parse", "--show-toplevel"])
        .ok()
        .and_then(|b| String::from_utf8(b).ok())
        .and_then(|s| PathBuf::from(s.trim()).canonicalize().ok())
        .unwrap_or(root))
}

impl WorkspaceLease {
    pub(crate) fn try_acquire(root: &Path) -> Result<Self, String> {
        let key = workspace_key(root)?;
        let mut active = WORKSPACES
            .get_or_init(Default::default)
            .lock()
            .map_err(|e| e.to_string())?;
        if active
            .iter()
            .any(|p| p.starts_with(&key) || key.starts_with(p))
        {
            return Err("A pasta está em uso por outra execução.".into());
        }
        active.insert(key.clone());
        Ok(Self(key))
    }

    pub(crate) fn acquire(root: &Path, cancelled: &AtomicBool) -> Result<Option<Self>, String> {
        let key = workspace_key(root)?;
        let workspaces = WORKSPACES.get_or_init(Default::default);
        loop {
            if cancelled.load(Ordering::SeqCst) {
                return Ok(None);
            }
            {
                let mut active = workspaces.lock().map_err(|e| e.to_string())?;
                if !active
                    .iter()
                    .any(|p| p.starts_with(&key) || key.starts_with(p))
                {
                    active.insert(key.clone());
                    return Ok(Some(Self(key)));
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
}

impl Drop for WorkspaceLease {
    fn drop(&mut self) {
        if let Some(workspaces) = WORKSPACES.get() {
            if let Ok(mut active) = workspaces.lock() {
                active.remove(&self.0);
            }
        }
    }
}

pub(super) enum Snapshot {
    Git {
        root: PathBuf,
        repo: PathBuf,
        head: Option<String>,
        initial_paths: BTreeSet<String>,
        initially_missing: BTreeSet<String>,
        ignored_paths: BTreeSet<String>,
        files: Files,
    },
    Plain {
        root: PathBuf,
        files: Files,
        unsupported: BTreeSet<String>,
    },
}

fn git(root: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let out = Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned());
    }
    Ok(out.stdout)
}

pub(crate) fn registered_worktree(project: &Path, candidate: &Path) -> Result<PathBuf, String> {
    let candidate = candidate.canonicalize().map_err(|e| e.to_string())?;
    let listing = git(project, &["worktree", "list", "--porcelain", "-z"])?;
    let registered = listing
        .split(|byte| *byte == 0)
        .filter_map(|entry| {
            let path = std::str::from_utf8(entry.strip_prefix(b"worktree ")?).ok()?;
            Path::new(path).canonicalize().ok()
        })
        .any(|path| path == candidate);
    if registered {
        Ok(candidate)
    } else {
        Err("a pasta não é uma worktree registrada neste projeto".into())
    }
}

fn valid_relative(path: &str) -> bool {
    !path.is_empty()
        && Path::new(path)
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
}

fn read_text(root: &Path, relative: &str) -> Option<String> {
    if !valid_relative(relative) {
        return None;
    }
    let path = root.join(relative);
    let meta = fs::symlink_metadata(&path).ok()?;
    if !meta.is_file() || meta.file_type().is_symlink() || meta.len() > MAX_TEXT_BYTES {
        return None;
    }
    if !path.canonicalize().ok()?.starts_with(root) {
        return None;
    }
    fs::read_to_string(path).ok()
}

fn status_paths(root: &Path, repo: &Path) -> Result<BTreeSet<String>, String> {
    let bytes = git(
        root,
        &[
            "-c",
            "status.renames=false",
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=all",
            "--",
            ".",
        ],
    )?;
    let mut paths = BTreeSet::new();
    for entry in bytes.split(|b| *b == 0).filter(|e| !e.is_empty()) {
        if entry.len() < 4 {
            return Err("resposta inválida do git status".into());
        }
        let rel = std::str::from_utf8(&entry[3..]).map_err(|_| "caminho Git inválido")?;
        if !valid_relative(rel) {
            continue;
        }
        if let Ok(path) = repo.join(rel).strip_prefix(root) {
            let path = path.to_string_lossy().replace('\\', "/");
            if valid_relative(&path) {
                paths.insert(path);
            }
        }
    }
    Ok(paths)
}

fn ignored_paths(root: &Path, repo: &Path) -> Result<BTreeSet<String>, String> {
    let bytes = git(
        root,
        &[
            "ls-files",
            "--others",
            "--ignored",
            "--exclude-standard",
            "--full-name",
            "-z",
            "--",
            ".",
        ],
    )?;
    let mut paths = BTreeSet::new();
    for raw in bytes.split(|b| *b == 0).filter(|p| !p.is_empty()) {
        let rel = std::str::from_utf8(raw).map_err(|_| "caminho Git inválido")?;
        if valid_relative(rel) {
            if let Ok(path) = repo.join(rel).strip_prefix(root) {
                paths.insert(path.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    Ok(paths)
}

fn visit(
    root: &Path,
    dir: &Path,
    files: &mut Files,
    unsupported: &mut BTreeSet<String>,
) -> Result<(), String> {
    let entries = fs::read_dir(dir).map_err(|e| e.to_string())?;
    for entry in entries {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name();
        if matches!(
            name.to_str(),
            Some(".git" | ".agork" | "node_modules" | "target" | "dist")
        ) {
            continue;
        }
        let kind = entry.file_type().map_err(|e| e.to_string())?;
        if kind.is_symlink() {
            if let Ok(relative) = entry.path().strip_prefix(root) {
                unsupported.insert(relative.to_string_lossy().replace('\\', "/"));
            }
            continue;
        }
        if kind.is_dir() {
            visit(root, &entry.path(), files, unsupported)?;
        } else if kind.is_file() {
            if let Ok(relative) = entry.path().strip_prefix(root) {
                let relative = relative.to_string_lossy().replace('\\', "/");
                if let Some(text) = read_text(root, &relative) {
                    files.insert(relative, text);
                } else {
                    unsupported.insert(relative);
                }
            }
        }
    }
    Ok(())
}

pub(super) fn capture(root: &Path) -> Result<Snapshot, String> {
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    let in_git = root.ancestors().any(|p| p.join(".git").exists());
    if !in_git {
        let mut files = Files::new();
        let mut unsupported = BTreeSet::new();
        visit(&root, &root, &mut files, &mut unsupported)?;
        return Ok(Snapshot::Plain {
            root,
            files,
            unsupported,
        });
    }
    let repo = String::from_utf8(git(&root, &["rev-parse", "--show-toplevel"])?)
        .map_err(|_| "raiz Git inválida")?
        .trim()
        .to_owned();
    let repo = PathBuf::from(repo)
        .canonicalize()
        .map_err(|e| e.to_string())?;
    let head = git(&root, &["rev-parse", "--verify", "HEAD"])
        .ok()
        .and_then(|b| String::from_utf8(b).ok())
        .map(|s| s.trim().to_owned());
    let initial_paths = status_paths(&root, &repo)?;
    let ignored_paths = ignored_paths(&root, &repo)?;
    let initially_missing = initial_paths
        .iter()
        .filter(|p| {
            fs::symlink_metadata(root.join(p))
                .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        })
        .cloned()
        .collect();
    let files = initial_paths
        .iter()
        .filter_map(|p| Some((p.clone(), read_text(&root, p)?)))
        .collect();
    Ok(Snapshot::Git {
        root,
        repo,
        head,
        initial_paths,
        initially_missing,
        ignored_paths,
        files,
    })
}

fn baseline_text(
    repo: &Path,
    head: Option<&str>,
    root: &Path,
    relative: &str,
) -> Result<Option<String>, String> {
    let Some(head) = head else {
        return Ok(None);
    };
    let path = root
        .join(relative)
        .strip_prefix(repo)
        .map_err(|_| "caminho fora do Git")?
        .to_string_lossy()
        .replace('\\', "/");
    let entry = git(
        repo,
        &["--literal-pathspecs", "ls-tree", "-z", head, "--", &path],
    )?;
    if entry.is_empty() {
        return Ok(None);
    }
    // Links simbólicos e submódulos não podem ser restaurados como arquivos de texto.
    if !entry.starts_with(b"100644 blob ") && !entry.starts_with(b"100755 blob ") {
        return Err("arquivo não regular".into());
    }
    let spec = format!("{head}:{path}");
    let size = git(repo, &["cat-file", "-s", &spec])?;
    let size = String::from_utf8_lossy(&size)
        .trim()
        .parse::<u64>()
        .map_err(|e| e.to_string())?;
    if size > MAX_TEXT_BYTES {
        return Err("arquivo excede o limite de diff".into());
    }
    let bytes = git(repo, &["cat-file", "blob", &spec])?;
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| "arquivo binário".into())
}

pub(super) fn finish(snapshot: Snapshot) -> Result<(Files, Files), String> {
    match snapshot {
        Snapshot::Plain {
            root,
            mut files,
            unsupported,
        } => {
            let mut after = Files::new();
            let mut unsupported_after = BTreeSet::new();
            visit(&root, &root, &mut after, &mut unsupported_after)?;
            for path in unsupported {
                after.remove(&path);
            }
            for path in unsupported_after {
                files.remove(&path);
            }
            Ok((files, after))
        }
        Snapshot::Git {
            root,
            repo,
            head,
            initial_paths,
            initially_missing,
            ignored_paths,
            files,
        } => {
            let mut paths = status_paths(&root, &repo)?;
            paths.extend(initial_paths.iter().cloned());
            // Inclui alterações que foram commitadas durante a execução.
            if let Some(head) = head.as_deref() {
                if git(&root, &["rev-parse", "--verify", "HEAD"]).is_ok() {
                    let diff = git(
                        &root,
                        &[
                            "diff",
                            "--name-only",
                            "--relative",
                            "--no-renames",
                            "-z",
                            head,
                            "HEAD",
                            "--",
                            ".",
                        ],
                    )?;
                    for raw in diff.split(|b| *b == 0).filter(|p| !p.is_empty()) {
                        let rel = std::str::from_utf8(raw).map_err(|_| "caminho Git inválido")?;
                        // --name-only usa caminhos relativos ao diretório atual com --relative.
                        if valid_relative(rel) {
                            paths.insert(rel.replace('\\', "/"));
                        }
                    }
                }
            }
            let mut before = Files::new();
            let mut after = Files::new();
            for path in paths {
                if ignored_paths.contains(&path) && !initial_paths.contains(&path) {
                    continue;
                }
                let original = if initial_paths.contains(&path) {
                    // Arquivo existente que não pôde ser lido fica fora do diff.
                    match files.get(&path) {
                        Some(text) => Some(text.clone()),
                        None if initially_missing.contains(&path) => None,
                        None => continue,
                    }
                } else {
                    match baseline_text(&repo, head.as_deref(), &root, &path) {
                        Ok(text) => text,
                        Err(_) => continue,
                    }
                };
                let current = read_text(&root, &path);
                if current.is_none()
                    && !fs::symlink_metadata(root.join(&path))
                        .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
                {
                    continue;
                }
                if let Some(text) = original {
                    before.insert(path.clone(), text);
                }
                if let Some(text) = current {
                    after.insert(path, text);
                }
            }
            Ok((before, after))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("agork-snapshot-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).expect("cria fixture");
        dir.canonicalize().expect("raiz canônica")
    }

    fn git_fixture(root: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .env("GIT_AUTHOR_NAME", "Test")
            .env("GIT_AUTHOR_EMAIL", "test@example.invalid")
            .env("GIT_COMMITTER_NAME", "Test")
            .env("GIT_COMMITTER_EMAIL", "test@example.invalid")
            .args(args)
            .current_dir(root)
            .output()
            .expect("git da fixture");
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout)
            .expect("UTF-8")
            .trim()
            .to_owned()
    }

    #[test]
    fn git_preserva_estado_inicial_e_separa_execucoes_sequenciais() {
        let root = fixture();
        git_fixture(&root, &["init"]);
        fs::write(root.join("clean.txt"), "base").expect("grava");
        fs::write(root.join("dirty.txt"), "base").expect("grava");
        fs::write(root.join("delete.txt"), "base").expect("grava");
        fs::write(root.join(".gitignore"), "ignored.txt\n").expect("grava");
        git_fixture(&root, &["add", "."]);
        let tree = git_fixture(&root, &["write-tree"]);
        let commit = git_fixture(&root, &["commit-tree", &tree, "-m", "fixture"]);
        git_fixture(&root, &["update-ref", "HEAD", &commit]);
        fs::write(root.join("dirty.txt"), "antes").expect("edita");
        fs::write(root.join("ignored.txt"), "ignorado").expect("grava");
        let first = capture(&root).expect("captura");
        fs::write(root.join("clean.txt"), "primeira").expect("edita");
        fs::write(root.join("new.txt"), "novo").expect("grava");
        fs::remove_file(root.join("delete.txt")).expect("remove fixture");
        let (before, after) = finish(first).expect("compara");
        assert_eq!(before.get("clean.txt").map(String::as_str), Some("base"));
        assert_eq!(before.get("dirty.txt").map(String::as_str), Some("antes"));
        assert_eq!(after.get("clean.txt").map(String::as_str), Some("primeira"));
        assert!(!after.contains_key("delete.txt"));
        assert!(!before.contains_key("new.txt"));
        assert!(!after.contains_key("ignored.txt"));
        let second = capture(&root).expect("segunda captura");
        fs::write(root.join("dirty.txt"), "segunda").expect("edita");
        let (before, after) = finish(second).expect("compara");
        assert_eq!(before.get("dirty.txt").map(String::as_str), Some("antes"));
        assert_eq!(after.get("dirty.txt").map(String::as_str), Some("segunda"));
        assert_eq!(before.get("clean.txt"), after.get("clean.txt"));
        fs::remove_dir_all(root).expect("limpa fixture");
    }

    #[test]
    fn pasta_sem_git_usa_captura_completa() {
        let root = fixture();
        fs::write(root.join("a.txt"), "antes").expect("grava");
        let snapshot = capture(&root).expect("captura");
        fs::write(root.join("a.txt"), "depois").expect("edita");
        let (before, after) = finish(snapshot).expect("compara");
        assert_eq!(before.get("a.txt").map(String::as_str), Some("antes"));
        assert_eq!(after.get("a.txt").map(String::as_str), Some("depois"));
        fs::remove_dir_all(root).expect("limpa fixture");
    }

    #[test]
    fn execucoes_na_mesma_pasta_aguardam_e_podem_ser_canceladas() {
        let root = fixture();
        let other = fixture();
        let lease = WorkspaceLease::try_acquire(&root).expect("reserva");
        assert!(WorkspaceLease::try_acquire(&root).is_err());
        assert!(WorkspaceLease::try_acquire(&other).is_ok());
        let cancel = AtomicBool::new(true);
        assert!(WorkspaceLease::acquire(&root, &cancel)
            .expect("consulta")
            .is_none());
        drop(lease);
        assert!(WorkspaceLease::try_acquire(&root).is_ok());
        fs::remove_dir_all(root).expect("limpa fixture");
        fs::remove_dir_all(other).expect("limpa fixture");
    }

    #[test]
    fn execucao_aguarda_liberacao_da_mesma_pasta() {
        let root = fixture();
        let lease = WorkspaceLease::try_acquire(&root).expect("reserva");
        let (tx, rx) = std::sync::mpsc::channel();
        let other_root = root.clone();
        let worker = std::thread::spawn(move || {
            let _lease = WorkspaceLease::acquire(&other_root, &AtomicBool::new(false))
                .expect("aguarda")
                .expect("reserva");
            tx.send(()).expect("avisa");
        });
        assert!(rx
            .recv_timeout(std::time::Duration::from_millis(100))
            .is_err());
        drop(lease);
        rx.recv_timeout(std::time::Duration::from_secs(5))
            .expect("segunda execução liberada");
        worker.join().expect("finaliza");
        fs::remove_dir_all(root).expect("limpa fixture");
    }
}
