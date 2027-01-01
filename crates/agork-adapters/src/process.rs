//! Execução de processos das ferramentas: inicia o CLI, lê a saída linha a linha, aceita
//! cancelamento e reporta erros no formato de `RunError`.

use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::Duration;

use agork_core::{RunError, Tool};

const STDOUT_QUEUE_CAPACITY: usize = 128;
const STDOUT_MAX_LINE_BYTES: usize = 1024 * 1024;
const STDERR_MAX_BYTES: usize = 256 * 1024;

static ANTIGRAVITY_MCP_CONFIG_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn antigravity_mcp_lock() -> &'static Mutex<()> {
    ANTIGRAVITY_MCP_CONFIG_LOCK.get_or_init(|| Mutex::new(()))
}

fn antigravity_global_config_dir() -> Result<PathBuf, RunError> {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            RunError::Protocol(
                "variável HOME/USERPROFILE não definida; não é possível localizar ~/.gemini/config/mcp_config.json".into(),
            )
        })?;
    Ok(PathBuf::from(home).join(".gemini").join("config"))
}

/// Instala temporariamente os MCPs efetivos no arquivo global do Antigravity CLI
/// (`~/.gemini/config/mcp_config.json`) e restaura as entradas anteriores ao final da execução.
pub struct ScopedAntigravityMcpConfig {
    path: PathBuf,
    config_dir: PathBuf,
    existed: bool,
    created_config_dir: bool,
    previous_entries: Vec<(String, Option<serde_json::Value>)>,
}

impl ScopedAntigravityMcpConfig {
    pub fn install(servers: &[agork_core::McpServerConfig]) -> Result<Self, RunError> {
        let config_dir = antigravity_global_config_dir()?;
        Self::install_in(&config_dir, servers)
    }

    pub fn install_in(
        config_dir: &Path,
        servers: &[agork_core::McpServerConfig],
    ) -> Result<Self, RunError> {
        let _lock = antigravity_mcp_lock()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        if std::fs::symlink_metadata(config_dir)
            .is_ok_and(|metadata| metadata.file_type().is_symlink())
        {
            return Err(RunError::Protocol(
                "a pasta de configuração do Antigravity é um link simbólico; não é possível configurar MCPs com segurança"
                    .into(),
            ));
        }
        let created_config_dir = !config_dir.exists();
        std::fs::create_dir_all(config_dir).map_err(RunError::Spawn)?;
        let path = config_dir.join("mcp_config.json");
        if std::fs::symlink_metadata(&path).is_ok_and(|metadata| metadata.file_type().is_symlink())
        {
            if created_config_dir {
                let _ = std::fs::remove_dir(config_dir);
            }
            return Err(RunError::Protocol(
                "mcp_config.json do Antigravity é um link simbólico; não é possível configurar MCPs com segurança"
                    .into(),
            ));
        }
        let original = match std::fs::read(&path) {
            Ok(bytes) => Some(bytes),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => {
                if created_config_dir {
                    let _ = std::fs::remove_dir(config_dir);
                }
                return Err(RunError::Spawn(error));
            }
        };
        let mut config = match original.as_deref() {
            Some(bytes) => serde_json::from_slice::<serde_json::Value>(bytes).map_err(|error| {
                RunError::Protocol(format!(
                    "mcp_config.json do Antigravity não contém JSON válido: {error}"
                ))
            })?,
            None => serde_json::json!({}),
        };
        let object = config.as_object_mut().ok_or_else(|| {
            RunError::Protocol(
                "a raiz de mcp_config.json do Antigravity deve ser um objeto JSON".into(),
            )
        })?;
        let entries = object
            .entry("mcpServers")
            .or_insert_with(|| serde_json::json!({}));
        let entries = entries.as_object_mut().ok_or_else(|| {
            RunError::Protocol(
                "mcpServers em mcp_config.json do Antigravity deve ser um objeto JSON".into(),
            )
        })?;

        let mut previous_entries = Vec::with_capacity(servers.len());
        for server in servers {
            let value = if server.transport == "http" {
                let mut obj = serde_json::Map::new();
                if let Some(url) = server.url.as_deref() {
                    obj.insert("url".into(), serde_json::Value::String(url.to_owned()));
                }
                if !server.headers.is_empty() {
                    let headers = server
                        .headers
                        .iter()
                        .map(|(k, v)| (k.clone(), serde_json::Value::String(v.clone())))
                        .collect::<serde_json::Map<_, _>>();
                    obj.insert("headers".into(), serde_json::Value::Object(headers));
                }
                serde_json::Value::Object(obj)
            } else {
                let mut obj = serde_json::Map::new();
                if let Some(command) = server.command.as_deref() {
                    obj.insert(
                        "command".into(),
                        serde_json::Value::String(command.to_owned()),
                    );
                }
                if !server.args.is_empty() {
                    obj.insert("args".into(), serde_json::json!(server.args));
                }
                if !server.env.is_empty() {
                    let env = server
                        .env
                        .iter()
                        .map(|(k, v)| (k.clone(), serde_json::Value::String(v.clone())))
                        .collect::<serde_json::Map<_, _>>();
                    obj.insert("env".into(), serde_json::Value::Object(env));
                }
                serde_json::Value::Object(obj)
            };
            let prev = entries.insert(server.name.clone(), value);
            previous_entries.push((server.name.clone(), prev));
        }

        let bytes = serde_json::to_vec_pretty(&config)
            .map_err(|error| RunError::Protocol(error.to_string()))?;
        std::fs::write(&path, bytes).map_err(RunError::Spawn)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
        }

        Ok(Self {
            path,
            config_dir: config_dir.to_path_buf(),
            existed: original.is_some(),
            created_config_dir,
            previous_entries,
        })
    }
}

impl Drop for ScopedAntigravityMcpConfig {
    fn drop(&mut self) {
        let _lock = antigravity_mcp_lock()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        let Ok(bytes) = std::fs::read(&self.path) else {
            return;
        };
        let Ok(mut config) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
            return;
        };
        if let Some(entries) = config
            .as_object_mut()
            .and_then(|obj| obj.get_mut("mcpServers"))
            .and_then(serde_json::Value::as_object_mut)
        {
            for (name, prev) in self.previous_entries.iter().rev() {
                match prev {
                    Some(value) => {
                        entries.insert(name.clone(), value.clone());
                    }
                    None => {
                        entries.remove(name);
                    }
                }
            }
            if !self.existed && entries.is_empty() {
                let _ = std::fs::remove_file(&self.path);
                if self.created_config_dir {
                    let _ = std::fs::remove_dir(&self.config_dir);
                }
                return;
            }
        }
        if let Ok(updated) = serde_json::to_vec_pretty(&config) {
            let _ = std::fs::write(&self.path, updated);
        }
    }
}

/// Pastas do contexto fora da raiz do projeto, em uma lista JSON de caminhos absolutos.
pub const ENV_CONTEXT_DIRS: &str = "AGORK_CONTEXT_DIRS";

/// Pastas do contexto liberadas para esta execução, além de `working_dir`.
pub fn context_dirs(request: &agork_core::RunRequest) -> Vec<String> {
    request
        .env_vars
        .get(ENV_CONTEXT_DIRS)
        .and_then(|raw| serde_json::from_str::<Vec<String>>(raw).ok())
        .unwrap_or_default()
        .into_iter()
        .filter(|dir| Path::new(dir).is_absolute())
        .collect()
}

/// SSH command for a project with project-scoped identities. Git inherits this for every
/// configured harness without changing the user's global SSH or Git configuration.
fn git_ssh_command(config: &agork_core::ProjectGitConfig) -> Option<String> {
    if config.protocol.as_deref() != Some("ssh") || config.ssh_key_paths.is_empty() {
        return None;
    }
    let mut command = String::from("ssh");
    for key in &config.ssh_key_paths {
        command.push_str(" -i ");
        command.push_str(&shell_quote(key));
    }
    command.push_str(" -o IdentitiesOnly=yes");
    Some(command)
}

/// Git environment overrides scoped to the current project process tree.
pub fn project_git_environment(cwd: &Path) -> Vec<(String, String)> {
    let Ok(contents) = std::fs::read(cwd.join(".agork/git.json")) else {
        return Vec::new();
    };
    let Ok(config) = serde_json::from_slice::<agork_core::ProjectGitConfig>(&contents) else {
        return Vec::new();
    };
    git_environment(Some(&config), &[])
}

/// Ambiente do Git para uma configuração ainda não gravada em disco (ex.: clone feito durante a
/// criação do projeto). `extra` acrescenta pares de configuração que valem só neste processo.
pub fn git_environment(
    config: Option<&agork_core::ProjectGitConfig>,
    extra: &[(String, String)],
) -> Vec<(String, String)> {
    let mut env = Vec::new();
    let mut rewrites: Vec<(String, String)> = Vec::new();
    match config.and_then(|config| config.protocol.as_deref()) {
        Some("ssh") => {
            let host = config
                .and_then(|config| config.ssh_host.as_deref())
                .unwrap_or("github.com");
            for prefix in [
                "https://github.com/",
                "git@github.com:",
                "ssh://git@github.com/",
            ] {
                rewrites.push((format!("url.git@{host}:.insteadOf"), prefix.to_owned()));
            }
        }
        Some("https") => {
            for prefix in ["git@github.com:", "ssh://git@github.com/"] {
                rewrites.push((
                    "url.https://github.com/.insteadOf".into(),
                    prefix.to_owned(),
                ));
            }
        }
        _ => {}
    }
    rewrites.extend_from_slice(extra);
    if !rewrites.is_empty() {
        env.push(("GIT_CONFIG_COUNT".into(), rewrites.len().to_string()));
        for (index, (key, value)) in rewrites.into_iter().enumerate() {
            env.push((format!("GIT_CONFIG_KEY_{index}"), key));
            env.push((format!("GIT_CONFIG_VALUE_{index}"), value));
        }
    }
    if let Some(ssh_command) = config.and_then(git_ssh_command) {
        env.push(("GIT_SSH_COMMAND".into(), ssh_command));
    }
    env
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\"'\"'"))
}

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
            ".local/share/mise/shims",
            ".nix-profile/bin",
            ".linuxbrew/bin",
            ".yarn/bin",
            ".codex/bin",
            ".local/share/npm/bin",
            ".local/share/flatpak/exports/bin",
            ".config/yarn/global/node_modules/.bin",
            "Library/pnpm",
            "bin",
        ] {
            candidatos.push(home.join(dir).join(name));
        }
        for (manager_dir, executable_suffix) in [
            (".nvm/versions/node", "bin"),
            (".config/nvm/versions/node", "bin"),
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
    #[cfg(target_os = "windows")]
    if let Some(app_data) = std::env::var_os("APPDATA") {
        candidatos.push(PathBuf::from(app_data).join("npm").join(name));
    }
    candidatos.push(PathBuf::from("/opt/homebrew/bin").join(name));
    candidatos.push(PathBuf::from("/usr/local/bin").join(name));
    candidatos.push(PathBuf::from("/opt/local/bin").join(name));
    candidatos.push(PathBuf::from("/usr/bin").join(name));
    candidatos.push(PathBuf::from("/bin").join(name));
    candidatos.push(PathBuf::from("/snap/bin").join(name));
    candidatos.push(PathBuf::from("/var/lib/flatpak/exports/bin").join(name));
    candidatos.push(PathBuf::from("/usr/local/share/npm/bin").join(name));
    candidatos.push(PathBuf::from("/home/linuxbrew/.linuxbrew/bin").join(name));
    // O app ChatGPT para Linux embute a CLI do Codex (`/usr/bin/chatgpt` é só o app gráfico).
    if name == "codex" {
        for base in ["/usr/lib/chatgpt", "/opt/chatgpt", "/opt/ChatGPT"] {
            candidatos.push(PathBuf::from(base).join("resources/codex"));
        }
    }

    #[cfg(target_os = "windows")]
    {
        let with_extensions: Vec<_> = candidatos
            .iter()
            .flat_map(|candidate| {
                ["exe", "cmd", "bat"].map(|extension| candidate.with_extension(extension))
            })
            .collect();
        candidatos.extend(with_extensions);
    }

    candidatos
        .into_iter()
        .find(|candidato| is_executable_file(candidato))
        .or_else(|| find_in_login_shell(name))
        .ok_or(RunError::NotInstalled { tool })
}

/// Fallback no Linux: apps lançados pelo menu gráfico herdam um PATH mínimo, sem os
/// diretórios adicionados em `.bashrc`/`.zshrc`. Pergunta ao shell de login do usuário.
#[cfg(target_os = "linux")]
fn find_in_login_shell(name: &str) -> Option<PathBuf> {
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
    {
        return None;
    }
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/bash".into());
    // Tenta login+interativo (carrega .bashrc/.zshrc), depois só login e só interativo.
    for flags in [&["-l", "-i"][..], &["-l"][..], &["-i"][..]] {
        let Ok(out) = std::process::Command::new(&shell)
            .args(flags)
            .args(["-c", &format!("command -v {name}")])
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output()
        else {
            continue;
        };
        let achado = String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(|l| PathBuf::from(l.trim()))
            .find(|p| p.is_absolute() && is_executable_file(p));
        if achado.is_some() {
            return achado;
        }
    }
    None
}

#[cfg(not(target_os = "linux"))]
fn find_in_login_shell(_name: &str) -> Option<PathBuf> {
    None
}

/// Retorna o executável e argumentos que ativam o launcher do Billion Context, quando instalado
/// pelo setup do Agork. O separador `--` preserva os argumentos originais do cliente.
pub fn command_for_agent(
    executable: &str,
    args: &[String],
    tool: Tool,
) -> Result<(PathBuf, Vec<String>), RunError> {
    let enabled = std::env::var_os("HOME")
        .map(PathBuf::from)
        .is_some_and(|home| home.join(".agork/billion-context-enabled").is_file());
    if !enabled {
        return Ok((find_executable(executable, tool)?, args.to_vec()));
    }
    let bili = find_executable("bili", tool)?;
    let client = match tool {
        Tool::ClaudeCode => "claude",
        Tool::Codex => "codex",
        Tool::Antigravity => "antigravity",
        Tool::OpenCode => "opencode",
        Tool::DeepSeek | Tool::OpenAiCompatible => executable,
    };
    let mut launcher_args = vec![client.to_owned(), "--".to_owned()];
    launcher_args.extend(args.iter().cloned());
    Ok((bili, launcher_args))
}

/// Inclui o diretório do RTK no PATH dos processos dos agentes. As integrações do OpenCode e
/// os hooks das outras CLIs chamam `rtk` pelo nome e não conseguem descobri-lo fora do PATH.
pub fn path_dos_processos() -> Option<OsString> {
    let atual = std::env::var_os("PATH").unwrap_or_default();
    let mut caminhos = Vec::new();
    // O Bili inicia a CLI pelo nome (`claude`, `codex` etc.), então o PATH do
    // processo do Agork também precisa expor as instalações encontradas fora dele.
    for nome in ["claude", "codex", "agy", "opencode", "bili", "rtk"] {
        if let Some(pasta) = find_executable(nome, Tool::Codex)
            .ok()
            .and_then(|executavel| executavel.parent().map(Path::to_path_buf))
        {
            if !caminhos.contains(&pasta) {
                caminhos.push(pasta);
            }
        }
    }
    caminhos.extend(std::env::split_paths(&atual));
    std::env::join_paths(caminhos).ok()
}

#[cfg(unix)]
fn is_executable_file(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }

    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .map(|metadata| metadata.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable_file(path: &Path) -> bool {
    path.is_file()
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
    let mut command = Command::new(program);
    command
        .args(args)
        .current_dir(cwd)
        .envs(env.iter().copied())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    if let Some(path) = path_dos_processos() {
        command.env("PATH", path);
    }
    for (key, value) in project_git_environment(cwd) {
        command.env(key, value);
    }
    let mut child: Child = command.spawn().map_err(RunError::Spawn)?;

    // stderr é lido em paralelo para não travar o processo quando o buffer encher.
    let stderr_pipe = child.stderr.take();
    let stderr_reader = thread::spawn(move || {
        if let Some(mut pipe) = stderr_pipe {
            read_bounded_stderr(&mut pipe)
        } else {
            String::new()
        }
    });

    let stdout = child.stdout.take().ok_or_else(|| {
        RunError::Protocol("a saída padrão do processo não está disponível".into())
    })?;

    // Thread separada lê stdout; o laço principal observa o cancelamento.
    let (sender, receiver) = std::sync::mpsc::sync_channel::<String>(STDOUT_QUEUE_CAPACITY);
    let stdout_reader = thread::spawn(move || {
        send_bounded_lines(BufReader::new(stdout), &sender);
    });

    loop {
        if cancel.load(Ordering::SeqCst) {
            terminate_process_group(&mut child);
            // O leitor pode estar bloqueado ao enviar para a fila limitada. Drene até EOF para
            // que ele termine e libere o pipe antes de retornar do cancelamento.
            while receiver.recv_timeout(Duration::from_millis(10)).is_ok() {}
            let _ = stdout_reader.join();
            let _ = stderr_reader.join();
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

fn read_bounded_stderr(reader: &mut impl Read) -> String {
    let mut retained = Vec::with_capacity(STDERR_MAX_BYTES);
    let mut chunk = [0_u8; 8192];
    let mut truncated = false;
    loop {
        match reader.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(read) => {
                let remaining = STDERR_MAX_BYTES.saturating_sub(retained.len());
                let keep = read.min(remaining);
                retained.extend_from_slice(&chunk[..keep]);
                truncated |= keep < read;
            }
        }
    }
    let mut text = String::from_utf8_lossy(&retained).into_owned();
    if truncated {
        text.push_str("\n[stderr truncado pelo Agork após 262144 bytes]");
    }
    text
}

fn send_bounded_lines(mut reader: impl BufRead, sender: &std::sync::mpsc::SyncSender<String>) {
    loop {
        let mut line = Vec::with_capacity(4096);
        let mut truncated = false;
        let mut saw_bytes = false;
        loop {
            let available = match reader.fill_buf() {
                Ok(available) if !available.is_empty() => available,
                Ok(_) => break,
                Err(_) => return,
            };
            saw_bytes = true;
            let newline = available.iter().position(|byte| *byte == b'\n');
            let consumed = newline.map_or(available.len(), |index| index + 1);
            let content_len = newline.unwrap_or(consumed);
            let remaining = STDOUT_MAX_LINE_BYTES.saturating_sub(line.len());
            let keep = content_len.min(remaining);
            line.extend_from_slice(&available[..keep]);
            truncated |= keep < content_len;
            reader.consume(consumed);
            if newline.is_some() {
                break;
            }
        }
        if !saw_bytes {
            return;
        }
        if line.last() == Some(&b'\r') {
            line.pop();
        }
        let mut line = String::from_utf8_lossy(&line).into_owned();
        if truncated {
            line.push_str(" [stdout line truncated after 1048576 bytes]");
        }
        if sender.send(line).is_err() {
            return;
        }
    }
}

pub fn configure_process_group(command: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0000_0200);
    }
}

pub fn terminate_process_group(child: &mut Child) {
    #[cfg(unix)]
    {
        let group = -(child.id() as libc::pid_t);
        // O grupo isolado no spawn abrange descendentes que não criaram outro grupo.
        unsafe {
            libc::kill(group, libc::SIGTERM);
        }
        thread::sleep(Duration::from_millis(250));
        unsafe {
            libc::kill(group, libc::SIGKILL);
        }
    }
    #[cfg(windows)]
    {
        let _ = Command::new("taskkill")
            .args(["/PID", &child.id().to_string(), "/T", "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let _ = child.kill();
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = child.kill();
    }
    let _ = child.wait();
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

#[cfg(test)]
mod bounded_process_tests {
    use super::*;
    #[cfg(unix)]
    use std::time::Instant;

    #[test]
    fn stderr_drena_tudo_mas_retem_apenas_o_limite() {
        let input = vec![b'x'; STDERR_MAX_BYTES + 4096];
        let output = read_bounded_stderr(&mut input.as_slice());
        assert!(output.len() <= STDERR_MAX_BYTES + 80);
        assert!(output.starts_with(&"x".repeat(256)));
        assert!(output.contains("stderr truncado pelo Agork"));
    }

    #[test]
    fn linha_stdout_tem_limite_e_marca_truncamento() {
        let (sender, receiver) = std::sync::mpsc::sync_channel(1);
        let input = format!("{}\n", "x".repeat(STDOUT_MAX_LINE_BYTES + 10));
        send_bounded_lines(input.as_bytes(), &sender);
        drop(sender);
        let output = receiver.recv().expect("recebe linha");
        assert!(output.len() <= STDOUT_MAX_LINE_BYTES + 64);
        assert!(output.ends_with("stdout line truncated after 1048576 bytes]"));
    }

    #[cfg(unix)]
    #[test]
    fn streaming_suporta_flood_de_stdout_com_fila_limitada() {
        let cancel = Arc::new(AtomicBool::new(false));
        let linhas = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let contagem = linhas.clone();
        let result = run_streaming(
            Path::new("/bin/sh"),
            &[
                "-c".into(),
                "i=0; while [ $i -lt 5000 ]; do echo linha; i=$((i+1)); done".into(),
            ],
            Path::new("/tmp"),
            &cancel,
            |_| {
                contagem.fetch_add(1, Ordering::Relaxed);
            },
        )
        .expect("processo conclui");
        assert!(result.status.success());
        assert_eq!(linhas.load(Ordering::Relaxed), 5000);
    }

    #[cfg(unix)]
    #[test]
    fn cancelamento_encerra_grupo_de_processos() {
        let cancel = Arc::new(AtomicBool::new(false));
        let sinal = cancel.clone();
        let cancelador = thread::spawn(move || {
            thread::sleep(Duration::from_millis(100));
            sinal.store(true, Ordering::SeqCst);
        });
        let started = Instant::now();
        let result = run_streaming(
            Path::new("/bin/sh"),
            &["-c".into(), "sleep 30 & wait".into()],
            Path::new("/tmp"),
            &cancel,
            |_| {},
        );
        cancelador.join().expect("cancelador conclui");
        assert!(matches!(result, Err(RunError::Cancelled)));
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn scoped_antigravity_mcp_grava_env_real_e_restaura_config_existente() {
        let dir = std::env::temp_dir().join(format!("agork-mcp-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("cria dir temp");
        let path = dir.join("mcp_config.json");
        std::fs::write(
            &path,
            serde_json::json!({
                "mcpServers": {
                    "existente": { "command": "echo", "args": ["ok"] }
                }
            })
            .to_string(),
        )
        .expect("grava config inicial");

        let mut env = std::collections::BTreeMap::new();
        env.insert("JIRA_API_TOKEN".into(), "segredo-real".into());
        env.insert("JIRA_URL".into(), "https://example.atlassian.net".into());
        let servers = vec![
            agork_core::McpServerConfig {
                id: "jira-1".into(),
                name: "jira".into(),
                transport: "stdio".into(),
                command: Some("uvx".into()),
                args: vec!["mcp-atlassian".into()],
                env,
                url: None,
                headers: std::collections::BTreeMap::new(),
                env_secret_bindings: Default::default(),
                header_secret_bindings: Default::default(),
                project_secret_bindings: Default::default(),
                enabled_globally: true,
                project_roots: Vec::new(),
            },
            agork_core::McpServerConfig {
                id: "remote-1".into(),
                name: "remote".into(),
                transport: "http".into(),
                command: None,
                args: Vec::new(),
                env: std::collections::BTreeMap::new(),
                url: Some("https://mcp.example.com/mcp".into()),
                headers: std::collections::BTreeMap::from([(
                    "Authorization".into(),
                    "Bearer tok".into(),
                )]),
                env_secret_bindings: Default::default(),
                header_secret_bindings: Default::default(),
                project_secret_bindings: Default::default(),
                enabled_globally: true,
                project_roots: Vec::new(),
            },
        ];

        {
            let _guard =
                ScopedAntigravityMcpConfig::install_in(&dir, &servers).expect("instala mcps");
            let current: serde_json::Value =
                serde_json::from_slice(&std::fs::read(&path).expect("le config"))
                    .expect("json valido");
            assert_eq!(current["mcpServers"]["existente"]["command"], "echo");
            assert_eq!(current["mcpServers"]["jira"]["command"], "uvx");
            assert_eq!(
                current["mcpServers"]["jira"]["env"]["JIRA_API_TOKEN"],
                "segredo-real"
            );
            assert_eq!(
                current["mcpServers"]["remote"]["url"],
                "https://mcp.example.com/mcp"
            );
            assert_eq!(
                current["mcpServers"]["remote"]["headers"]["Authorization"],
                "Bearer tok"
            );
        }

        let restored: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).expect("le config restaurada"))
                .expect("json valido");
        assert_eq!(restored["mcpServers"]["existente"]["command"], "echo");
        assert!(restored["mcpServers"].get("jira").is_none());
        assert!(restored["mcpServers"].get("remote").is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
