//! Criação e edição de projetos: identidade, conexão Git e contexto (pastas e repositórios).
//!
//! O contexto de um projeto é a raiz, onde os agentes trabalham, mais as outras pastas que eles
//! podem usar. Repositórios do GitHub são clonados em `<pasta de projetos>/<nome do projeto>/`.

use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use agork_adapters::process::{find_executable, git_environment};
use agork_core::{Project, ProjectAppearance, ProjectGitConfig, Tool};
use agork_store::{get_api_key, Store};
use base64::Engine;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};

use crate::commands::{ativar_projeto, validar_configuracao_git};
use crate::dto::ProjectInfoDto;
use crate::erro::ErroApp;
use crate::github::token_key_for_project;
use crate::state::{bloquear, erro_interno, AppState};

/// Descrição e pastas extras de cada projeto, por raiz (JSON no banco do app).
pub(crate) const CHAVE_CONTEXTOS: &str = "projects.context";
/// A conexão feita antes de o projeto existir fica guardada sob este caminho fictício.
const PROJETO_RASCUNHO: &str = "agork:new-project";
const EVENTO_PROGRESSO: &str = "project-setup-progress";
const CLONES_SIMULTANEOS: usize = 4;
const MAX_DESCRICAO: usize = 2000;

static CANCELAR: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Contexto {
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    directories: Vec<PathBuf>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSetupInput {
    /// Raiz do projeto em edição; ausente ao criar.
    pub root: Option<String>,
    pub name: String,
    pub description: String,
    pub icon: String,
    pub color: String,
    pub git_config: Option<ProjectGitConfig>,
    /// Pasta que guarda os projetos criados pelo Agork.
    pub base_dir: String,
    /// Pastas locais. Ao criar, a primeira é a raiz do projeto.
    pub directories: Vec<String>,
    /// Repositórios do GitHub a clonar, no formato `dono/nome`.
    pub repositories: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloneFailureDto {
    pub repository: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSetupResultDto {
    pub project: ProjectInfoDto,
    /// Repositórios que não puderam ser clonados; o projeto existe mesmo assim.
    pub failures: Vec<CloneFailureDto>,
}

#[derive(Debug, Clone, Serialize)]
struct Progresso {
    done: usize,
    total: usize,
}

fn ler_contextos(store: &Store) -> Result<BTreeMap<String, Contexto>, ErroApp> {
    match store.setting(CHAVE_CONTEXTOS).map_err(erro_interno)? {
        Some(json) => serde_json::from_str(&json).map_err(erro_interno),
        None => Ok(BTreeMap::new()),
    }
}

/// Preenche a descrição e as pastas extras guardadas para a raiz do projeto.
#[allow(dead_code)]
pub(crate) fn carregar_contexto(store: &Store, projeto: &mut Project) -> Result<(), ErroApp> {
    let contexto = ler_contextos(store)?
        .remove(&projeto.root.display().to_string())
        .unwrap_or_default();
    projeto.description = contexto.description;
    projeto.directories = contexto.directories;
    Ok(())
}

fn gravar_contexto(store: &Store, projeto: &Project) -> Result<(), ErroApp> {
    let mut contextos = ler_contextos(store)?;
    contextos.insert(
        projeto.root.display().to_string(),
        Contexto {
            description: projeto.description.clone(),
            directories: projeto.directories.clone(),
        },
    );
    let json = serde_json::to_string(&contextos).map_err(erro_interno)?;
    store
        .set_setting(CHAVE_CONTEXTOS, &json)
        .map_err(erro_interno)
}

/// Lê os dados existentes para preencher a importação sem trocar o projeto ativo.
#[tauri::command]
pub fn inspect_project_setup(
    path: String,
    state: State<'_, AppState>,
) -> Result<ProjectInfoDto, ErroApp> {
    let mut projeto = Project::open(Path::new(&path))?;
    carregar_contexto(&*bloquear(&state.store)?, &mut projeto)?;
    Ok(crate::commands::info_do_projeto(&projeto))
}

/// Texto sobre o projeto para os agentes e as pastas extras que eles podem acessar.
#[allow(dead_code)]
pub(crate) fn contexto_para_agentes(projeto: &Project) -> (String, Vec<String>) {
    let mut texto = Vec::new();
    if let Some(descricao) = &projeto.description {
        texto.push(format!("Descrição do projeto: {descricao}"));
    }
    let diretorios: Vec<String> = projeto
        .directories
        .iter()
        .filter(|diretorio| diretorio.is_dir())
        .map(|diretorio| diretorio.display().to_string())
        .collect();
    if !diretorios.is_empty() {
        texto.push(format!(
            "Este projeto também inclui as pastas abaixo, fora da pasta de trabalho atual:\n- {}",
            diretorios.join("\n- ")
        ));
    }
    (texto.join("\n\n"), diretorios)
}

/// Parte de `dono/nome` aceita pelo GitHub e segura como nome de pasta.
pub(crate) fn nome_github_valido(nome: &str) -> bool {
    !nome.is_empty()
        && nome.len() <= 100
        && !matches!(nome, "." | "..")
        && !nome.starts_with('-')
        && nome
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
}

fn nome_do_repositorio(completo: &str) -> Result<&str, ErroApp> {
    completo
        .split_once('/')
        .filter(|(dono, nome)| nome_github_valido(dono) && nome_github_valido(nome))
        .map(|(_, nome)| nome)
        .ok_or_else(|| {
            ErroApp::new(
                "project.repository_invalid",
                format!("repositório inválido: {completo}"),
            )
            .param("name", completo)
        })
}

/// Nome de pasta a partir do nome do projeto: `Loja Web: v2` vira `Loja-Web-v2`.
fn nome_de_pasta(nome: &str) -> String {
    let pasta = nome
        .split(|c: char| !(c.is_alphanumeric() || "-_.".contains(c)))
        .filter(|parte| !parte.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    let pasta = pasta.trim_matches('.');
    if pasta.is_empty() {
        "projeto".to_owned()
    } else {
        pasta.to_owned()
    }
}

fn identificador_visual_valido(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 32
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// Pasta padrão dos projetos criados pelo Agork.
#[tauri::command]
pub fn default_projects_dir() -> Result<String, ErroApp> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(|home| PathBuf::from(home).join("Agork").display().to_string())
        .ok_or_else(|| ErroApp::new("home.missing", "HOME não está definido"))
}

/// Interrompe os clones em andamento; `save_project_setup` desfaz o que criou.
#[tauri::command]
pub fn cancel_project_setup() {
    CANCELAR.store(true, Ordering::SeqCst);
}

/// Cria um projeto ou grava as mudanças de um existente, clonando os repositórios escolhidos.
#[tauri::command]
pub async fn save_project_setup(
    app: AppHandle,
    state: State<'_, AppState>,
    input: ProjectSetupInput,
) -> Result<ProjectSetupResultDto, ErroApp> {
    CANCELAR.store(false, Ordering::SeqCst);
    let conexao = input.root.as_deref().unwrap_or(PROJETO_RASCUNHO);
    let token = get_api_key(&token_key_for_project(Some(conexao)))
        .ok()
        .map(|token| token.trim().to_owned())
        .filter(|token| !token.is_empty());
    let criando = input.root.is_none();

    let token_do_clone = token.clone();
    let (projeto, failures) = tauri::async_runtime::spawn_blocking(move || {
        montar_projeto(
            input,
            &CANCELAR,
            |repositorio, config| origem_do_clone(repositorio, config, token_do_clone.as_deref()),
            |done, total| {
                let _ = app.emit(EVENTO_PROGRESSO, Progresso { done, total });
            },
        )
    })
    .await
    .map_err(erro_interno)??;

    let mut copied_draft_credentials = false;
    if criando && token.is_some() {
        let raiz = projeto.root.display().to_string();
        let chave = token_key_for_project(Some(&raiz));
        // Copia também metadados e refresh token, preservando uma conta já existente.
        let origem = token_key_for_project(Some(PROJETO_RASCUNHO));
        copied_draft_credentials = crate::github::copy_github_credentials(&origem, &chave)?;
    }
    gravar_contexto(&*bloquear(&state.store)?, &projeto)?;
    let project = ativar_projeto(&state, projeto)?;
    if copied_draft_credentials {
        let origem = token_key_for_project(Some(PROJETO_RASCUNHO));
        // O projeto já possui a cópia persistida. Falha na limpeza mantém o rascunho recuperável.
        let _ = crate::github::clear_github_credentials_for_key(&origem);
    }
    Ok(ProjectSetupResultDto { project, failures })
}

/// URL e ambiente do Git para clonar um repositório.
struct OrigemDoClone {
    url: String,
    ambiente: Vec<(String, String)>,
}

fn origem_do_clone(
    repositorio: &str,
    config: Option<&ProjectGitConfig>,
    token: Option<&str>,
) -> OrigemDoClone {
    let ssh = config.is_some_and(|config| config.protocol.as_deref() == Some("ssh"));
    let mut extra = Vec::new();
    // O token vai pelo ambiente deste processo: não aparece nos argumentos nem no `.git/config`.
    if let (false, Some(token)) = (ssh, token) {
        let credencial =
            base64::engine::general_purpose::STANDARD.encode(format!("x-access-token:{token}"));
        extra.push((
            "http.https://github.com/.extraheader".to_owned(),
            format!("AUTHORIZATION: basic {credencial}"),
        ));
    }
    let mut ambiente = git_environment(config, &extra);
    // Sem terminal, um pedido de senha ou de confirmação de host travaria o clone.
    ambiente.push(("GIT_TERMINAL_PROMPT".to_owned(), "0".to_owned()));
    match ambiente.iter_mut().find(|(k, _)| k == "GIT_SSH_COMMAND") {
        Some((_, comando)) => comando.push_str(" -o BatchMode=yes"),
        None => ambiente.push((
            "GIT_SSH_COMMAND".to_owned(),
            "ssh -o BatchMode=yes".to_owned(),
        )),
    }
    OrigemDoClone {
        url: if ssh {
            format!("git@github.com:{repositorio}.git")
        } else {
            format!("https://github.com/{repositorio}.git")
        },
        ambiente,
    }
}

fn montar_projeto(
    input: ProjectSetupInput,
    cancelar: &AtomicBool,
    origem: impl Fn(&str, Option<&ProjectGitConfig>) -> OrigemDoClone + Sync,
    progresso: impl Fn(usize, usize) + Sync,
) -> Result<(Project, Vec<CloneFailureDto>), ErroApp> {
    let nome = input.name.trim().to_owned();
    if nome.is_empty() || nome.chars().any(char::is_control) {
        return Err(
            ErroApp::new("project.invalid_name", "informe o nome do projeto").param("name", nome),
        );
    }
    let descricao = input.description.trim().to_owned();
    if descricao.chars().count() > MAX_DESCRICAO {
        return Err(ErroApp::new(
            "project.description_too_long",
            "a descrição do projeto é longa demais",
        )
        .param("max", MAX_DESCRICAO));
    }
    if !identificador_visual_valido(&input.icon) || !identificador_visual_valido(&input.color) {
        return Err(ErroApp::new(
            "project.appearance_invalid",
            "ícone ou cor de projeto inválido",
        ));
    }
    let mut git_config = input.git_config;
    if let Some(config) = git_config.as_mut() {
        validar_configuracao_git(config)?;
    }
    let mut repositorios: Vec<(String, String)> = Vec::new();
    for completo in &input.repositories {
        let pasta = nome_do_repositorio(completo)?;
        if !repositorios
            .iter()
            .any(|(existente, _)| existente == completo)
        {
            repositorios.push((completo.clone(), pasta.to_owned()));
        }
    }
    // Dois donos podem ter repositórios com o mesmo nome.
    let nomes: Vec<String> = repositorios.iter().map(|(_, p)| p.to_lowercase()).collect();
    for (indice, (completo, pasta)) in repositorios.iter_mut().enumerate() {
        if nomes.iter().filter(|n| **n == nomes[indice]).count() > 1 {
            *pasta = completo.replace('/', "-");
        }
    }
    let mut pastas = Vec::new();
    for caminho in &input.directories {
        let caminho = Path::new(caminho);
        if !caminho.is_dir() {
            return Err(agork_core::ProjectError::NotADirectory(caminho.to_path_buf()).into());
        }
        let canonico = caminho.canonicalize().map_err(erro_interno)?;
        if !pastas.contains(&canonico) {
            pastas.push(canonico);
        }
    }

    let base = Path::new(input.base_dir.trim());
    let espaco = base.join(nome_de_pasta(&nome));
    let precisa_do_espaco = !repositorios.is_empty() || (input.root.is_none() && pastas.is_empty());
    let mut criado = CriadoAgora::default();
    if precisa_do_espaco {
        if !base.is_absolute() {
            return Err(agork_core::ProjectError::NotADirectory(base.to_path_buf()).into());
        }
        fs::create_dir_all(base).map_err(erro_de_criacao)?;
        match fs::create_dir(&espaco) {
            Ok(()) => criado.espaco = Some(espaco.clone()),
            Err(erro) if erro.kind() == std::io::ErrorKind::AlreadyExists => {
                // Sem outra raiz, o projeto seria a pasta de outro: melhor pedir outro nome.
                if input.root.is_none() && pastas.is_empty() {
                    return Err(agork_core::ProjectError::AlreadyExists(espaco).into());
                }
            }
            Err(erro) => return Err(erro_de_criacao(erro)),
        }
    }

    let (clonados, failures) = clonar_todos(
        &repositorios,
        &espaco,
        cancelar,
        &|repositorio| origem(repositorio, git_config.as_ref()),
        &progresso,
        &mut criado,
    );
    if cancelar.load(Ordering::SeqCst) {
        criado.desfazer();
        return Err(ErroApp::new(
            "project.setup_cancelled",
            "criação do projeto cancelada",
        ));
    }
    let sem_raiz = input.root.is_none() && pastas.is_empty();
    if sem_raiz && clonados.is_empty() {
        if let Some(falha) = failures.first() {
            criado.desfazer();
            return Err(ErroApp::new(
                "project.clone_failed",
                format!(
                    "não foi possível clonar {}: {}",
                    falha.repository, falha.message
                ),
            )
            .param("name", &falha.repository)
            .param("detail", &falha.message));
        }
    }

    let raiz = match (&input.root, pastas.first(), clonados.as_slice()) {
        (Some(raiz), _, _) => PathBuf::from(raiz),
        (None, Some(principal), _) => principal.clone(),
        (None, None, [unico]) if repositorios.len() == 1 => unico.clone(),
        _ => espaco,
    };
    let resultado = finalizar(
        &raiz,
        &nome,
        descricao,
        (input.icon, input.color),
        git_config,
        input.root.is_some(),
        pastas.into_iter().chain(clonados),
    );
    match resultado {
        Ok(projeto) => Ok((projeto, failures)),
        Err(erro) => {
            criado.desfazer();
            Err(erro)
        }
    }
}

fn finalizar(
    raiz: &Path,
    nome: &str,
    descricao: String,
    (icon, color): (String, String),
    git_config: Option<ProjectGitConfig>,
    editando: bool,
    contexto: impl Iterator<Item = PathBuf>,
) -> Result<Project, ErroApp> {
    let mut projeto = Project::open(raiz)?;
    fs::create_dir_all(
        projeto
            .root
            .join(agork_core::project::PROJECT_DIR)
            .join("skills"),
    )
    .map_err(erro_de_criacao)?;
    // Uma pasta que já tinha configuração Git a mantém quando nada foi escolhido na criação.
    if editando || git_config.is_some() {
        projeto.save_git_config(git_config)?;
    }
    projeto.save_appearance(Some(ProjectAppearance {
        icon,
        color,
        display_name: (nome != projeto.name).then(|| nome.to_owned()),
    }))?;
    projeto.description = (!descricao.is_empty()).then_some(descricao);
    for pasta in contexto {
        if !pasta.starts_with(&projeto.root) && !projeto.directories.contains(&pasta) {
            projeto.directories.push(pasta);
        }
    }
    Ok(projeto)
}

fn erro_de_criacao(erro: std::io::Error) -> ErroApp {
    ErroApp::from(agork_core::ProjectError::Io(erro))
}

/// Pastas que esta operação criou: só elas podem ser apagadas se algo falhar.
#[derive(Default)]
struct CriadoAgora {
    espaco: Option<PathBuf>,
    clones: Vec<PathBuf>,
}

impl CriadoAgora {
    fn desfazer(&self) {
        for clone in &self.clones {
            let _ = fs::remove_dir_all(clone);
        }
        if let Some(espaco) = &self.espaco {
            // Recusa pastas com conteúdo: nada que não seja nosso é apagado.
            let _ = fs::remove_dir(espaco);
        }
    }
}

/// Clona em paralelo e devolve os destinos na ordem pedida e as falhas.
fn clonar_todos(
    repositorios: &[(String, String)],
    espaco: &Path,
    cancelar: &AtomicBool,
    origem: &(impl Fn(&str) -> OrigemDoClone + Sync),
    progresso: &(impl Fn(usize, usize) + Sync),
    criado: &mut CriadoAgora,
) -> (Vec<PathBuf>, Vec<CloneFailureDto>) {
    let total = repositorios.len();
    if total == 0 {
        return (Vec::new(), Vec::new());
    }
    progresso(0, total);
    let fila: Mutex<VecDeque<usize>> = Mutex::new((0..total).collect());
    let resultados: Mutex<BTreeMap<usize, Result<PathBuf, String>>> = Mutex::new(BTreeMap::new());
    let prontos = AtomicUsize::new(0);
    std::thread::scope(|escopo| {
        for _ in 0..CLONES_SIMULTANEOS.min(total) {
            escopo.spawn(|| loop {
                let proximo = fila.lock().ok().and_then(|mut fila| fila.pop_front());
                let Some(indice) = proximo else { break };
                if cancelar.load(Ordering::SeqCst) {
                    break;
                }
                let (completo, pasta) = &repositorios[indice];
                let resultado = clonar(&origem(completo), &espaco.join(pasta), cancelar);
                if let Ok(mut resultados) = resultados.lock() {
                    resultados.insert(indice, resultado);
                }
                progresso(prontos.fetch_add(1, Ordering::SeqCst) + 1, total);
            });
        }
    });
    let mut falhas = Vec::new();
    for (indice, resultado) in resultados.into_inner().unwrap_or_default() {
        match resultado {
            Ok(destino) => criado.clones.push(destino),
            Err(message) => falhas.push(CloneFailureDto {
                repository: repositorios[indice].0.clone(),
                message,
            }),
        }
    }
    (criado.clones.clone(), falhas)
}

/// Clona um repositório em uma pasta nova. Em caso de falha, apaga a pasta que criou.
fn clonar(
    origem: &OrigemDoClone,
    destino: &Path,
    cancelar: &AtomicBool,
) -> Result<PathBuf, String> {
    let git = find_executable("git", Tool::Codex).map_err(|_| "git não está instalado")?;
    // Reservar a pasta antes garante que ela é nossa e que nada existente será sobrescrito.
    fs::create_dir(destino).map_err(|erro| match erro.kind() {
        std::io::ErrorKind::AlreadyExists => format!("a pasta já existe: {}", destino.display()),
        _ => erro.to_string(),
    })?;
    let resultado = executar_clone(&git, origem, destino, cancelar).and_then(|()| {
        ignorar_pasta_do_agork(destino);
        destino.canonicalize().map_err(|erro| erro.to_string())
    });
    if resultado.is_err() {
        let _ = fs::remove_dir_all(destino);
    }
    resultado
}

fn executar_clone(
    git: &Path,
    origem: &OrigemDoClone,
    destino: &Path,
    cancelar: &AtomicBool,
) -> Result<(), String> {
    let mut processo = Command::new(git)
        .args(["clone", "--quiet", "--", &origem.url])
        .arg(destino)
        .envs(origem.ambiente.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|erro| erro.to_string())?;
    let mut saida = processo.stderr.take();
    let leitor = std::thread::spawn(move || {
        let mut texto = Vec::new();
        if let Some(saida) = saida.as_mut() {
            let _ = saida.read_to_end(&mut texto);
        }
        String::from_utf8_lossy(&texto).trim().to_owned()
    });
    let status = loop {
        if cancelar.load(Ordering::SeqCst) {
            let _ = processo.kill();
            let _ = processo.wait();
            return Err("cancelado".to_owned());
        }
        match processo.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
            Err(erro) => return Err(erro.to_string()),
        }
    };
    if status.success() {
        return Ok(());
    }
    let texto = leitor.join().unwrap_or_default();
    Err(if texto.is_empty() {
        "o git terminou com erro".to_owned()
    } else {
        texto
    })
}

/// Evita que `.agork/` apareça como alteração no repositório clonado, sem mudar o `.gitignore`.
fn ignorar_pasta_do_agork(repositorio: &Path) {
    let info = repositorio.join(".git").join("info");
    let _ = fs::create_dir_all(&info);
    let arquivo = info.join("exclude");
    let mut texto = fs::read_to_string(&arquivo).unwrap_or_default();
    if !texto.is_empty() && !texto.ends_with('\n') {
        texto.push('\n');
    }
    texto.push_str("/.agork/\n");
    let _ = fs::write(arquivo, texto);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pasta_temporaria() -> PathBuf {
        let pasta = std::env::temp_dir().join(format!("agork-setup-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&pasta).expect("cria pasta");
        pasta.canonicalize().expect("canoniza")
    }

    fn git(pasta: &Path, args: &[&str]) {
        let status = Command::new("git")
            .current_dir(pasta)
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(args)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .expect("roda git");
        assert!(status.success(), "git {args:?}");
    }

    /// Cria `<pasta>/remotos/<dono>/<nome>` com um commit, para clonar sem rede.
    fn remoto(pasta: &Path, completo: &str) {
        let repositorio = pasta.join("remotos").join(completo);
        fs::create_dir_all(&repositorio).expect("cria remoto");
        git(&repositorio, &["init", "-q"]);
        fs::write(repositorio.join("README.md"), completo).expect("grava");
        git(&repositorio, &["add", "."]);
        git(&repositorio, &["commit", "-q", "-m", "inicial"]);
    }

    fn entrada(pasta: &Path, nome: &str) -> ProjectSetupInput {
        ProjectSetupInput {
            root: None,
            name: nome.to_owned(),
            description: "  Loja  ".to_owned(),
            icon: "rocket".to_owned(),
            color: "blue".to_owned(),
            git_config: None,
            base_dir: pasta.join("Agork").display().to_string(),
            directories: Vec::new(),
            repositories: Vec::new(),
        }
    }

    fn montar(
        pasta: &Path,
        input: ProjectSetupInput,
    ) -> Result<(Project, Vec<CloneFailureDto>), ErroApp> {
        let remotos = pasta.join("remotos");
        montar_projeto(
            input,
            &AtomicBool::new(false),
            |repositorio, _| OrigemDoClone {
                url: remotos.join(repositorio).display().to_string(),
                ambiente: Vec::new(),
            },
            |_, _| {},
        )
    }

    #[test]
    fn projeto_sem_contexto_cria_pasta_propria_e_recusa_nome_repetido() {
        let pasta = pasta_temporaria();
        let (projeto, _) = montar(&pasta, entrada(&pasta, "Loja Web: v2")).expect("cria");
        assert_eq!(projeto.root, pasta.join("Agork/Loja-Web-v2"));
        assert_eq!(projeto.description.as_deref(), Some("Loja"));
        assert_eq!(
            projeto.appearance.and_then(|a| a.display_name).as_deref(),
            Some("Loja Web: v2")
        );
        let erro = montar(&pasta, entrada(&pasta, "Loja Web: v2")).expect_err("repetido");
        assert_eq!(erro.code, "project.already_exists");
        fs::remove_dir_all(&pasta).ok();
    }

    #[test]
    fn primeira_pasta_e_a_raiz_e_as_demais_viram_contexto() {
        let pasta = pasta_temporaria();
        for nome in ["site", "api"] {
            fs::create_dir(pasta.join(nome)).expect("cria pasta");
        }
        remoto(&pasta, "org/infra");
        let mut input = entrada(&pasta, "Loja");
        input.directories = ["site", "api", "site"]
            .map(|nome| pasta.join(nome).display().to_string())
            .to_vec();
        input.repositories = vec!["org/infra".to_owned()];
        let (projeto, falhas) = montar(&pasta, input).expect("cria");
        assert!(falhas.is_empty());
        assert_eq!(projeto.root, pasta.join("site"));
        assert_eq!(
            projeto.directories,
            vec![pasta.join("api"), pasta.join("Agork/Loja/infra")]
        );
        let (texto, diretorios) = contexto_para_agentes(&projeto);
        assert!(texto.contains("Descrição do projeto: Loja"));
        assert_eq!(diretorios.len(), 2);
        fs::remove_dir_all(&pasta).ok();
    }

    #[test]
    fn importar_pasta_com_repositorio_preserva_raiz_e_configuracao() {
        let pasta = pasta_temporaria();
        let raiz = pasta.join("existente");
        fs::create_dir(&raiz).expect("cria pasta");
        let mut existente = Project::open(&raiz).expect("abre");
        existente
            .save_settings(agork_core::project::ProjectSettings {
                allow_local_disk_search: true,
                ..Default::default()
            })
            .expect("salva configurações");
        remoto(&pasta, "org/api");
        let mut input = entrada(&pasta, "Loja");
        input.directories = vec![raiz.display().to_string()];
        input.repositories = vec!["org/api".to_owned()];
        let (projeto, falhas) = montar(&pasta, input).expect("importa");
        assert!(falhas.is_empty());
        assert_eq!(projeto.root, raiz);
        assert!(projeto.settings.allow_local_disk_search);
        assert_eq!(projeto.directories, vec![pasta.join("Agork/Loja/api")]);
        fs::remove_dir_all(&pasta).ok();
    }

    #[test]
    fn um_repositorio_vira_a_raiz_sem_sujar_o_git() {
        let pasta = pasta_temporaria();
        remoto(&pasta, "org/site");
        let mut input = entrada(&pasta, "Loja");
        input.repositories = vec!["org/site".to_owned()];
        let (projeto, _) = montar(&pasta, input).expect("cria");
        assert_eq!(projeto.root, pasta.join("Agork/Loja/site"));
        let status = Command::new("git")
            .current_dir(&projeto.root)
            .args(["status", "--porcelain"])
            .output()
            .expect("git status");
        assert!(status.stdout.is_empty(), "o clone deve ficar limpo");
        fs::remove_dir_all(&pasta).ok();
    }

    #[test]
    fn varios_repositorios_ficam_na_mesma_raiz_e_falha_nao_impede_o_projeto() {
        let pasta = pasta_temporaria();
        for nome in ["org/site", "org/api", "outra/api"] {
            remoto(&pasta, nome);
        }
        let mut input = entrada(&pasta, "Loja");
        input.repositories = ["org/site", "org/api", "outra/api", "org/sumiu"]
            .map(str::to_owned)
            .to_vec();
        let (projeto, falhas) = montar(&pasta, input).expect("cria");
        assert_eq!(projeto.root, pasta.join("Agork/Loja"));
        assert!(projeto.directories.is_empty(), "os clones já estão na raiz");
        for nome in ["site", "org-api", "outra-api"] {
            assert!(
                projeto.root.join(nome).join("README.md").is_file(),
                "{nome}"
            );
        }
        assert_eq!(falhas.len(), 1);
        assert_eq!(falhas[0].repository, "org/sumiu");
        assert!(!projeto.root.join("sumiu").exists());
        fs::remove_dir_all(&pasta).ok();
    }

    #[test]
    fn nada_clonado_ou_cancelado_nao_deixa_restos() {
        let pasta = pasta_temporaria();
        remoto(&pasta, "org/site");
        let mut input = entrada(&pasta, "Loja");
        input.repositories = vec!["org/sumiu".to_owned()];
        let erro = montar(&pasta, input.clone()).expect_err("falha");
        assert_eq!(erro.code, "project.clone_failed");
        assert!(!pasta.join("Agork/Loja").exists());

        // Cancela depois do primeiro clone: ele também é desfeito.
        remoto(&pasta, "org/api");
        input.repositories = vec!["org/site".to_owned(), "org/api".to_owned()];
        let cancelar = AtomicBool::new(false);
        let remotos = pasta.join("remotos");
        let erro = montar_projeto(
            input,
            &cancelar,
            |repositorio, _| OrigemDoClone {
                url: remotos.join(repositorio).display().to_string(),
                ambiente: Vec::new(),
            },
            |prontos, _| cancelar.store(prontos > 0, Ordering::SeqCst),
        )
        .expect_err("cancelado");
        assert_eq!(erro.code, "project.setup_cancelled");
        assert!(!pasta.join("Agork/Loja").exists());
        fs::remove_dir_all(&pasta).ok();
    }

    #[test]
    fn editar_mantem_a_raiz_e_nao_sobrescreve_pasta_existente() {
        let pasta = pasta_temporaria();
        remoto(&pasta, "org/api");
        let (projeto, _) = montar(&pasta, entrada(&pasta, "Loja")).expect("cria");
        fs::create_dir(projeto.root.join("api")).expect("cria pasta");
        fs::write(projeto.root.join("api/meu.txt"), "meu").expect("grava");
        let mut input = entrada(&pasta, "Loja");
        input.root = Some(projeto.root.display().to_string());
        input.description = String::new();
        input.repositories = vec!["org/api".to_owned()];
        let (editado, falhas) = montar(&pasta, input).expect("edita");
        assert_eq!(editado.root, projeto.root);
        assert_eq!(editado.description, None);
        assert_eq!(falhas.len(), 1);
        assert_eq!(
            fs::read_to_string(projeto.root.join("api/meu.txt")).expect("lê"),
            "meu"
        );
        fs::remove_dir_all(&pasta).ok();
    }

    #[test]
    fn repositorio_com_nome_inseguro_e_recusado() {
        for nome in ["", "org", "org/..", "../x", "org/a/b", "-x/a", "org/a b"] {
            assert!(nome_do_repositorio(nome).is_err(), "{nome:?}");
        }
        assert_eq!(nome_do_repositorio("org/.github").ok(), Some(".github"));
    }

    #[test]
    fn contexto_sobrevive_no_banco_e_token_nao_vai_para_a_url() {
        let pasta = pasta_temporaria();
        let store = Store::open_in_memory().expect("abre banco");
        let (mut projeto, _) = montar(&pasta, entrada(&pasta, "Loja")).expect("cria");
        projeto.directories = vec![pasta.clone()];
        gravar_contexto(&store, &projeto).expect("grava");
        let mut reaberto = Project::open(&projeto.root).expect("abre");
        carregar_contexto(&store, &mut reaberto).expect("carrega");
        assert_eq!(reaberto, projeto);

        let https = origem_do_clone("org/site", None, Some("segredo"));
        assert_eq!(https.url, "https://github.com/org/site.git");
        assert!(https
            .ambiente
            .iter()
            .any(|(_, v)| v.starts_with("AUTHORIZATION: basic ")));
        let config = ProjectGitConfig {
            protocol: Some("ssh".to_owned()),
            ssh_key_paths: Vec::new(),
            ssh_host: Some("github-trabalho".to_owned()),
        };
        let ssh = origem_do_clone("org/site", Some(&config), Some("segredo"));
        assert_eq!(ssh.url, "git@github.com:org/site.git");
        assert!(!ssh
            .ambiente
            .iter()
            .any(|(_, v)| v.contains("AUTHORIZATION")));
        assert!(ssh
            .ambiente
            .iter()
            .any(|(_, v)| v == "url.git@github-trabalho:.insteadOf"));
        fs::remove_dir_all(&pasta).ok();
    }
}
