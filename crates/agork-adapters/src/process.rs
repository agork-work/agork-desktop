//! Execução de processos das ferramentas: inicia o CLI, lê a saída linha a linha, aceita
//! cancelamento e reporta erros no formato de `RunError`.

use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use agork_core::{RunError, Tool};

/// Intervalo em que o cancelamento é verificado enquanto o processo roda.
const CANCEL_POLL: Duration = Duration::from_millis(100);

/// Procura o executável no PATH e nos locais comuns de instalação e gerenciadores de versões.
pub fn find_executable(name: &str, tool: Tool) -> Result<PathBuf, RunError> {
    let mut candidatos: Vec<PathBuf> = Vec::new();
    if let Some(path) = std::env::var_os("PATH") {
        candidatos.extend(std::env::split_paths(&path).map(|dir| dir.join(name)));
    }
    if let Some(home) = std::env::var_os("HOME") {
        let home = PathBuf::from(home);
        for dir in [
            ".local/bin",
            ".cargo/bin",
            ".npm-global/bin",
            ".npm/bin",
            ".bun/bin",
            ".opencode/bin",
            ".volta/bin",
            ".asdf/shims",
            ".nodenv/shims",
            ".local/share/fnm/aliases/default/bin",
            ".local/share/pnpm",
            "Library/pnpm",
            "bin",
        ] {
            candidatos.push(home.join(dir).join(name));
        }
        for (manager_dir, executable_suffix) in [
            (".nvm/versions/node", "bin"),
            (".asdf/installs/nodejs", "bin"),
            (".local/share/mise/installs/node", "bin"),
            (".local/share/fnm/node-versions", "installation/bin"),
        ] {
            if let Ok(versions) = std::fs::read_dir(home.join(manager_dir)) {
                candidatos.extend(
                    versions
                        .filter_map(Result::ok)
                        .map(|version| version.path().join(executable_suffix).join(name)),
                );
            }
        }
    }
    candidatos.push(PathBuf::from("/opt/homebrew/bin").join(name));
    candidatos.push(PathBuf::from("/usr/local/bin").join(name));
    candidatos.push(PathBuf::from("/opt/local/bin").join(name));
    candidatos.push(PathBuf::from("/usr/bin").join(name));
    candidatos.push(PathBuf::from("/bin").join(name));
    candidatos.push(PathBuf::from("/snap/bin").join(name));

    candidatos
        .into_iter()
        .find(|candidato| is_executable_file(candidato))
        .ok_or(RunError::NotInstalled { tool })
}

fn is_executable_file(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path)
            .map(|metadata| metadata.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }

    #[cfg(not(unix))]
    {
        true
    }
}

/// Resultado de uma execução de processo: status de saída e stderr completo.
pub struct ProcessResult {
    pub status: ExitStatus,
    pub stderr: String,
}

/// Executa `program args` em `cwd`, entregando cada linha de stdout a `on_line`.
///
/// Se `cancel` ficar `true`, o processo é encerrado e devolve `RunError::Cancelled`.
pub fn run_streaming(
    program: &Path,
    args: &[String],
    cwd: &Path,
    cancel: &Arc<AtomicBool>,
    on_line: impl FnMut(&str),
) -> Result<ProcessResult, RunError> {
    run_streaming_with_env(program, args, cwd, cancel, &[], on_line)
}

/// Variante de `run_streaming` que configura variáveis de ambiente para um CLI específico.
pub fn run_streaming_with_env(
    program: &Path,
    args: &[String],
    cwd: &Path,
    cancel: &Arc<AtomicBool>,
    env: &[(&str, &str)],
    mut on_line: impl FnMut(&str),
) -> Result<ProcessResult, RunError> {
    let mut child: Child = Command::new(program)
        .args(args)
        .current_dir(cwd)
        .envs(env.iter().copied())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(RunError::Spawn)?;

    // stderr é lido em paralelo para não travar o processo quando o buffer encher.
    let stderr_pipe = child.stderr.take();
    let stderr_reader = thread::spawn(move || {
        let mut texto = String::new();
        if let Some(mut pipe) = stderr_pipe {
            let _ = pipe.read_to_string(&mut texto);
        }
        texto
    });

    let stdout = child.stdout.take().ok_or_else(|| {
        RunError::Protocol("a saída padrão do processo não está disponível".into())
    })?;

    // Thread separada lê stdout; o laço principal observa o cancelamento.
    let (sender, receiver) = std::sync::mpsc::channel::<String>();
    let stdout_reader = thread::spawn(move || {
        for linha in BufReader::new(stdout).lines().map_while(Result::ok) {
            if sender.send(linha).is_err() {
                break;
            }
        }
    });

    loop {
        if cancel.load(Ordering::SeqCst) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(RunError::Cancelled);
        }
        match receiver.recv_timeout(CANCEL_POLL) {
            Ok(linha) => on_line(&linha),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    let _ = stdout_reader.join();
    let status = child.wait().map_err(RunError::Spawn)?;
    let stderr = stderr_reader.join().unwrap_or_default();

    Ok(ProcessResult { status, stderr })
}

/// Converte um término com erro em `RunError::Failed`, se for o caso.
pub fn check_status(result: ProcessResult) -> Result<ProcessResult, RunError> {
    if result.status.success() {
        Ok(result)
    } else {
        Err(RunError::Failed {
            code: result.status.code(),
            stderr: result.stderr,
        })
    }
}
