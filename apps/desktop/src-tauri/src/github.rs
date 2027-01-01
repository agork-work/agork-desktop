use std::process::Command;

use agork_store::{delete_api_key, get_api_key, set_api_key};
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::erro::ErroApp;
use crate::state::{bloquear, AppState};

const SECRET_TOKEN_KEY: &str = "github_agork_token";
const SECRET_CLIENT_ID_KEY: &str = "github_agork_client_id";
const DEFAULT_OAUTH_CLIENT_ID: &str = "Ov23liHC7SVqJe2Yj18r";
const GITHUB_OAUTH_SCOPES: &str = "repo read:user read:org project read:project";
const USER_AGENT: &str = "Agork-Desktop/0.1";

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

pub(crate) fn token_key_for_project(project_path: Option<&str>) -> String {
    let Some(raw) = project_path else {
        return SECRET_TOKEN_KEY.to_string();
    };
    let normalized = raw.trim().trim_end_matches(['/', '\\']);
    if normalized.is_empty() {
        return SECRET_TOKEN_KEY.to_string();
    }
    format!(
        "{SECRET_TOKEN_KEY}:proj:{:016x}",
        fnv1a_64(normalized.as_bytes())
    )
}

fn active_project_path(state: &AppState) -> Option<String> {
    let guard = bloquear(&state.project).ok()?;
    guard.as_ref().map(|p| p.root.to_string_lossy().to_string())
}

fn resolve_project_path(state: &AppState, project_path: Option<String>) -> Option<String> {
    project_path
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| active_project_path(state))
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHubAppStatusDto {
    pub connected: bool,
    pub login: Option<String>,
    pub name: Option<String>,
    pub avatar_url: Option<String>,
    pub client_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHubDeviceFlowStartDto {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub expires_in: u64,
    pub interval: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHubDeviceFlowPollDto {
    pub status: String,
    pub message: Option<String>,
    pub account: Option<GitHubAppStatusDto>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHubRepositoryDto {
    pub name_with_owner: String,
    pub url: String,
    pub language: Option<String>,
    pub pushed_at: Option<String>,
    pub latest_tag: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHubAuthorDto {
    pub login: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHubLabelDto {
    pub name: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHubIssueDto {
    pub number: u64,
    pub title: String,
    pub state: String,
    pub url: String,
    pub updated_at: Option<String>,
    pub author: Option<GitHubAuthorDto>,
    pub labels: Vec<GitHubLabelDto>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHubPullRequestDto {
    pub number: u64,
    pub title: String,
    pub state: String,
    pub url: String,
    pub updated_at: Option<String>,
    pub author: Option<GitHubAuthorDto>,
    pub head_ref_name: String,
    pub base_ref_name: String,
    pub is_draft: bool,
    pub merged_at: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitSubRepoDto {
    pub path: String,
    pub name: String,
    pub branch: Option<String>,
    pub remote_repo: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHubWorkflowRunDto {
    pub id: u64,
    pub name: String,
    pub display_title: Option<String>,
    pub status: String,
    pub conclusion: Option<String>,
    pub head_branch: Option<String>,
    pub event: Option<String>,
    pub url: String,
    pub updated_at: Option<String>,
    pub run_number: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHubDashboardDto {
    pub repository: GitHubRepositoryDto,
    pub branch: Option<String>,
    pub commits_count: Option<u64>,
    pub issues: Vec<GitHubIssueDto>,
    pub runs: Vec<GitHubWorkflowRunDto>,
    pub pull_requests: Vec<GitHubPullRequestDto>,
}

#[derive(Debug, Deserialize)]
struct GhWorkflowRunsResponse {
    workflow_runs: Vec<GhWorkflowRunItem>,
}

#[derive(Debug, Deserialize)]
struct GhWorkflowRunItem {
    id: u64,
    name: Option<String>,
    display_title: Option<String>,
    status: Option<String>,
    conclusion: Option<String>,
    head_branch: Option<String>,
    event: Option<String>,
    html_url: String,
    updated_at: Option<String>,
    run_number: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct GhUserResponse {
    login: String,
    name: Option<String>,
    avatar_url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GhDeviceCodeResponse {
    device_code: String,
    user_code: String,
    verification_uri: String,
    expires_in: u64,
    interval: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct GhTokenResponse {
    access_token: Option<String>,
    error: Option<String>,
    error_description: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GhRepoResponse {
    full_name: String,
    html_url: String,
    language: Option<String>,
    pushed_at: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GhIssueResponse {
    number: u64,
    title: String,
    state: String,
    html_url: String,
    updated_at: Option<String>,
    user: Option<GhSimpleUser>,
    labels: Option<Vec<GhSimpleLabel>>,
    pull_request: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
struct GhPullResponse {
    number: u64,
    title: String,
    state: String,
    html_url: String,
    updated_at: Option<String>,
    user: Option<GhSimpleUser>,
    head: GhRef,
    base: GhRef,
    draft: Option<bool>,
    merged_at: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GhSimpleUser {
    login: String,
}

#[derive(Debug, Deserialize)]
struct GhSimpleLabel {
    name: String,
}

#[derive(Debug, Deserialize)]
struct GhRef {
    #[serde(rename = "ref")]
    ref_name: String,
}

#[derive(Debug, Deserialize)]
struct GhTagResponse {
    name: String,
}

fn http_client() -> Result<reqwest::Client, ErroApp> {
    reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .build()
        .map_err(|e| ErroApp::interno(format!("falha ao iniciar cliente HTTP: {e}")))
}

async fn fetch_user(token: &str) -> Result<GhUserResponse, ErroApp> {
    let client = http_client()?;
    let resp = client
        .get("https://api.github.com/user")
        .header("Accept", "application/vnd.github+json")
        .bearer_auth(token)
        .send()
        .await
        .map_err(|e| ErroApp::interno(format!("erro de conexão com o GitHub: {e}")))?;

    if !resp.status().is_success() {
        return Err(ErroApp::new(
            "github",
            format!(
                "Token do GitHub inválido ou expirado (HTTP {}).",
                resp.status().as_u16()
            ),
        ));
    }
    resp.json::<GhUserResponse>()
        .await
        .map_err(|e| ErroApp::interno(format!("resposta inválida do GitHub: {e}")))
}

fn saved_client_id() -> Option<String> {
    Some(DEFAULT_OAUTH_CLIENT_ID.to_string())
}

fn parse_github_owner_repo(remote_url: &str) -> Option<(String, String)> {
    let trimmed = remote_url.trim().trim_end_matches(".git");
    if let Some((host_part, path_part)) = trimmed.split_once(':') {
        if host_part.to_ascii_lowercase().contains("github") && !host_part.contains("://") {
            let mut parts = path_part.trim_start_matches('/').splitn(3, '/');
            let owner = parts.next()?.trim();
            let repo = parts.next()?.trim();
            if !owner.is_empty() && !repo.is_empty() {
                return Some((owner.to_string(), repo.to_string()));
            }
        }
    }
    if let Some(pos) = trimmed.to_ascii_lowercase().find("github") {
        let after = &trimmed[pos..];
        if let Some((_, rest)) = after.split_once('/') {
            let mut parts = rest.splitn(3, '/');
            let owner = parts.next()?.trim();
            let repo = parts.next()?.trim();
            if !owner.is_empty() && !repo.is_empty() {
                return Some((owner.to_string(), repo.to_string()));
            }
        }
    }
    None
}

pub(crate) fn resolve_repo_dir(
    state: &AppState,
    subrepo_path: Option<&str>,
) -> Result<std::path::PathBuf, ErroApp> {
    let root = {
        let guard = bloquear(&state.project)?;
        guard
            .as_ref()
            .map(|p| p.root.clone())
            .ok_or_else(|| ErroApp::new("github", "Nenhum projeto aberto."))?
    };
    let Some(rel) = subrepo_path
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != ".")
    else {
        return Ok(root);
    };
    let contexto = bloquear(&state.project)?.as_ref().is_some_and(|projeto| {
        std::path::Path::new(rel)
            .canonicalize()
            .is_ok_and(|caminho| caminho.is_absolute() && projeto.contains(&caminho))
    });
    if contexto && std::path::Path::new(rel).is_absolute() {
        return Ok(rel.into());
    }
    if rel.contains("..") || std::path::Path::new(rel).is_absolute() {
        return Err(ErroApp::new(
            "github",
            "Caminho de sub-repositório inválido.",
        ));
    }
    Ok(root.join(rel))
}

fn read_git_branch(dir: &std::path::Path) -> Option<String> {
    let out = Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .current_dir(dir)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let b = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if b.is_empty() {
        None
    } else {
        Some(b)
    }
}

fn read_git_commits_count(dir: &std::path::Path) -> Option<u64> {
    let out = Command::new("git")
        .args(["rev-list", "--count", "HEAD"])
        .current_dir(dir)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse::<u64>()
        .ok()
}

fn read_git_github_remote(dir: &std::path::Path) -> Option<(String, String)> {
    let out = Command::new("git")
        .args(["remote", "get-url", "origin"])
        .current_dir(dir)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let url = String::from_utf8_lossy(&out.stdout);
    parse_github_owner_repo(&url)
}

fn detect_project_github_repo(dir: &std::path::Path) -> Result<(String, String), ErroApp> {
    let output = Command::new("git")
        .args(["remote", "get-url", "origin"])
        .current_dir(dir)
        .output()
        .map_err(|e| ErroApp::interno(format!("falha ao ler remote origin: {e}")))?;
    if !output.status.success() {
        return Err(ErroApp::new(
            "github",
            "Este repositório não possui remote 'origin' configurado.",
        ));
    }
    let url = String::from_utf8_lossy(&output.stdout);
    parse_github_owner_repo(&url).ok_or_else(|| {
        ErroApp::new(
            "github",
            format!(
                "O remote 'origin' não aponta para um repositório GitHub ({}).",
                url.trim()
            ),
        )
    })
}

fn scan_git_repos(
    root: &std::path::Path,
    current: &std::path::Path,
    depth: usize,
    out: &mut Vec<GitSubRepoDto>,
) {
    if current.join(".git").exists() {
        let rel = current
            .strip_prefix(root)
            .ok()
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();
        let path = if rel.is_empty() {
            ".".to_string()
        } else {
            rel.clone()
        };
        let name = current
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("repo")
            .to_string();
        let remote_repo = read_git_github_remote(current).map(|(o, r)| format!("{o}/{r}"));
        out.push(GitSubRepoDto {
            path,
            name,
            branch: read_git_branch(current),
            remote_repo,
        });
    }
    if depth == 0 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(current) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_dir() {
            continue;
        }
        let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.starts_with('.')
            || matches!(
                name,
                "node_modules" | "target" | "dist" | "build" | "vendor" | "archive" | "__pycache__"
            )
        {
            continue;
        }
        scan_git_repos(root, &p, depth - 1, out);
    }
}

#[tauri::command]
pub async fn github_list_subrepos(
    state: State<'_, AppState>,
) -> Result<Vec<GitSubRepoDto>, ErroApp> {
    let root = resolve_repo_dir(&state, None)?;
    let directories = bloquear(&state.project)?
        .as_ref()
        .map(|projeto| projeto.directories.clone())
        .unwrap_or_default();
    // Um contexto com a org inteira roda o Git dezenas de vezes: fora da thread da janela.
    tauri::async_runtime::spawn_blocking(move || {
        let mut repos = Vec::new();
        scan_git_repos(&root, &root, 3, &mut repos);
        repos.sort_by(|a, b| a.path.cmp(&b.path));
        for directory in directories {
            let mut extras = Vec::new();
            scan_git_repos(&directory, &directory, 3, &mut extras);
            for repo in &mut extras {
                let path = if repo.path == "." {
                    directory.clone()
                } else {
                    directory.join(&repo.path)
                };
                repo.path = path.display().to_string();
            }
            extras.sort_by(|a, b| a.path.cmp(&b.path));
            repos.extend(extras);
        }
        repos
    })
    .await
    .map_err(ErroApp::interno)
}

/// O que a coluna lateral mostra de cada repositório além da branch.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitRepoStatusDto {
    pub path: String,
    /// A última execução de pipeline da branch atual terminou em falha.
    pub pipeline_broken: bool,
    /// PR aberto da branch atual.
    pub branch_pr: Option<u64>,
    pub open_prs: usize,
}

fn pipeline_quebrado(runs: &serde_json::Value) -> bool {
    matches!(
        runs["workflow_runs"][0]["conclusion"].as_str(),
        Some("failure" | "timed_out" | "startup_failure" | "action_required")
    )
}

/// Total de PRs abertos e o número do que sai da branch informada.
fn prs_abertos(pulls: &serde_json::Value, branch: Option<&str>) -> (usize, Option<u64>) {
    let Some(lista) = pulls.as_array() else {
        return (0, None);
    };
    let da_branch = branch.and_then(|branch| {
        lista
            .iter()
            .find(|pr| pr["head"]["ref"].as_str() == Some(branch))
            .and_then(|pr| pr["number"].as_u64())
    });
    (lista.len(), da_branch)
}

/// Acima disso as consultas passariam do limite da API em uso normal.
const MAX_REPOS_COM_STATUS: usize = 30;

/// Situação no GitHub dos repositórios listados por `github_list_subrepos`. Sem conta
/// conectada, ou para um repositório que não responde, não devolve nada: a coluna mostra
/// só a branch.
#[tauri::command]
pub async fn github_repos_status(
    state: State<'_, AppState>,
    paths: Vec<String>,
) -> Result<Vec<GitRepoStatusDto>, ErroApp> {
    let token_key = token_key_for_project(active_project_path(&state).as_deref());
    let Some(token) = get_api_key(&token_key)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    else {
        return Ok(Vec::new());
    };
    let client = http_client()?;
    let mut resultado = Vec::new();
    for path in paths.into_iter().take(MAX_REPOS_COM_STATUS) {
        let Ok(dir) = resolve_repo_dir(&state, Some(&path)) else {
            continue;
        };
        let Ok((owner, repo)) = detect_project_github_repo(&dir) else {
            continue;
        };
        let branch = read_git_branch(&dir);
        let base = format!("https://api.github.com/repos/{owner}/{repo}");
        let get = |url: String| {
            client
                .get(url)
                .header("Accept", "application/vnd.github+json")
                .bearer_auth(&token)
        };
        let mut runs = get(format!("{base}/actions/runs")).query(&[("per_page", "1")]);
        if let Some(branch) = branch.as_deref() {
            runs = runs.query(&[("branch", branch)]);
        }
        let runs = json_ou_nulo(runs.send().await).await;
        let pulls = json_ou_nulo(
            get(format!("{base}/pulls?state=open&per_page=100"))
                .send()
                .await,
        )
        .await;
        let (open_prs, branch_pr) = prs_abertos(&pulls, branch.as_deref());
        resultado.push(GitRepoStatusDto {
            path,
            pipeline_broken: pipeline_quebrado(&runs),
            branch_pr,
            open_prs,
        });
    }
    Ok(resultado)
}

async fn json_ou_nulo(resposta: Result<reqwest::Response, reqwest::Error>) -> serde_json::Value {
    match resposta {
        Ok(r) if r.status().is_success() => r.json().await.unwrap_or_default(),
        _ => serde_json::Value::Null,
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHubOwnerDto {
    pub login: String,
    /// `"user"` ou `"organization"`.
    pub kind: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHubOwnerRepoDto {
    pub full_name: String,
    pub private: bool,
    pub archived: bool,
    pub size_kb: u64,
    pub description: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GhOwnerRepo {
    full_name: String,
    #[serde(default)]
    private: bool,
    #[serde(default)]
    archived: bool,
    #[serde(default)]
    size: u64,
    description: Option<String>,
}

fn project_token(state: &AppState, project_path: Option<String>) -> Result<String, ErroApp> {
    let path = resolve_project_path(state, project_path);
    get_api_key(&token_key_for_project(path.as_deref()))
        .ok()
        .map(|token| token.trim().to_owned())
        .filter(|token| !token.is_empty())
        .ok_or_else(|| {
            ErroApp::new(
                "github.not_connected",
                "Conecte uma conta do GitHub para ver os repositórios.",
            )
        })
}

const PER_PAGE: usize = 100;
/// Trava contra laço infinito; 100 páginas são 10 mil repositórios.
const MAX_PAGES: usize = 100;

async fn fetch_pages<T: serde::de::DeserializeOwned>(
    token: &str,
    url: &str,
    query: &[(&str, &str)],
) -> Result<Vec<T>, ErroApp> {
    let client = http_client()?;
    let mut items = Vec::new();
    for page in 1..=MAX_PAGES {
        let resp = client
            .get(url)
            .query(query)
            .query(&[("per_page", PER_PAGE), ("page", page)])
            .header("Accept", "application/vnd.github+json")
            .bearer_auth(token)
            .send()
            .await
            .map_err(|e| ErroApp::interno(format!("erro de conexão com o GitHub: {e}")))?;
        let status = resp.status();
        if status.as_u16() == 403 {
            return Err(ErroApp::new(
                "github.forbidden",
                "O GitHub recusou o acesso. A organização pode exigir que você autorize o Agork.",
            ));
        }
        if !status.is_success() {
            return Err(ErroApp::new(
                "github.request_failed",
                format!("O GitHub respondeu com erro (HTTP {}).", status.as_u16()),
            )
            .param("status", status.as_u16()));
        }
        let batch = resp
            .json::<Vec<T>>()
            .await
            .map_err(|e| ErroApp::interno(format!("resposta inválida do GitHub: {e}")))?;
        let last = batch.len() < PER_PAGE;
        items.extend(batch);
        if last {
            break;
        }
    }
    Ok(items)
}

/// A conta conectada e as organizações dela.
#[tauri::command]
pub async fn github_list_owners(
    state: State<'_, AppState>,
    project_path: Option<String>,
) -> Result<Vec<GitHubOwnerDto>, ErroApp> {
    let token = project_token(&state, project_path)?;
    let user = fetch_user(&token).await?;
    let orgs: Vec<GhSimpleUser> =
        fetch_pages(&token, "https://api.github.com/user/orgs", &[]).await?;
    let mut owners = vec![GitHubOwnerDto {
        login: user.login,
        kind: "user".to_owned(),
    }];
    owners.extend(orgs.into_iter().map(|org| GitHubOwnerDto {
        login: org.login,
        kind: "organization".to_owned(),
    }));
    Ok(owners)
}

/// Todos os repositórios de uma organização, ou os da própria conta.
#[tauri::command]
pub async fn github_list_owner_repos(
    state: State<'_, AppState>,
    project_path: Option<String>,
    owner: String,
    kind: String,
) -> Result<Vec<GitHubOwnerRepoDto>, ErroApp> {
    let token = project_token(&state, project_path)?;
    let repos: Vec<GhOwnerRepo> = if kind == "organization" {
        if !crate::project_setup::nome_github_valido(&owner) {
            return Err(ErroApp::new(
                "github.owner_invalid",
                "organização do GitHub inválida",
            ));
        }
        fetch_pages(
            &token,
            &format!("https://api.github.com/orgs/{owner}/repos"),
            &[("type", "all"), ("sort", "full_name")],
        )
        .await?
    } else {
        fetch_pages(
            &token,
            "https://api.github.com/user/repos",
            &[("affiliation", "owner,collaborator"), ("sort", "full_name")],
        )
        .await?
    };
    Ok(repos
        .into_iter()
        .map(|repo| GitHubOwnerRepoDto {
            full_name: repo.full_name,
            private: repo.private,
            archived: repo.archived,
            size_kb: repo.size,
            description: repo.description,
        })
        .collect())
}

#[tauri::command]
pub async fn github_app_status(
    state: State<'_, AppState>,
    project_path: Option<String>,
) -> Result<GitHubAppStatusDto, ErroApp> {
    let client_id = saved_client_id();
    let effective_path = resolve_project_path(&state, project_path);
    let token_key = token_key_for_project(effective_path.as_deref());
    let Ok(token) = get_api_key(&token_key) else {
        return Ok(GitHubAppStatusDto {
            connected: false,
            login: None,
            name: None,
            avatar_url: None,
            client_id,
        });
    };
    let token = token.trim();
    if token.is_empty() {
        return Ok(GitHubAppStatusDto {
            connected: false,
            login: None,
            name: None,
            avatar_url: None,
            client_id,
        });
    }
    match fetch_user(token).await {
        Ok(user) => Ok(GitHubAppStatusDto {
            connected: true,
            login: Some(user.login),
            name: user.name,
            avatar_url: user.avatar_url,
            client_id,
        }),
        Err(_) => Ok(GitHubAppStatusDto {
            connected: false,
            login: None,
            name: None,
            avatar_url: None,
            client_id,
        }),
    }
}

#[tauri::command]
pub async fn github_app_save_token(
    state: State<'_, AppState>,
    token: String,
    project_path: Option<String>,
) -> Result<GitHubAppStatusDto, ErroApp> {
    let trimmed = token.trim();
    if trimmed.is_empty() {
        return Err(ErroApp::new(
            "github",
            "Informe um token válido do GitHub.".to_string(),
        ));
    }
    let user = fetch_user(trimmed).await?;
    let effective_path = resolve_project_path(&state, project_path);
    let token_key = token_key_for_project(effective_path.as_deref());
    set_api_key(&token_key, trimmed)
        .map_err(|e| ErroApp::interno(format!("falha ao salvar token: {e}")))?;
    Ok(GitHubAppStatusDto {
        connected: true,
        login: Some(user.login),
        name: user.name,
        avatar_url: user.avatar_url,
        client_id: saved_client_id(),
    })
}

#[tauri::command]
pub async fn github_app_start_device_flow(
    client_id: String,
) -> Result<GitHubDeviceFlowStartDto, ErroApp> {
    let trimmed = if client_id.trim().is_empty() {
        DEFAULT_OAUTH_CLIENT_ID
    } else {
        client_id.trim()
    };
    let client = http_client()?;
    let resp = client
        .post("https://github.com/login/device/code")
        .header("Accept", "application/json")
        .form(&[("client_id", trimmed), ("scope", GITHUB_OAUTH_SCOPES)])
        .send()
        .await
        .map_err(|e| ErroApp::interno(format!("erro ao iniciar Device Flow: {e}")))?;

    if !resp.status().is_success() {
        return Err(ErroApp::new("github", format!(
            "GitHub rejeitou o Client ID (HTTP {}). Verifique se o Device Flow está ativado no GitHub App.",
            resp.status().as_u16()
        )));
    }
    let data = resp
        .json::<GhDeviceCodeResponse>()
        .await
        .map_err(|e| ErroApp::interno(format!("resposta inválida do Device Flow: {e}")))?;
    Ok(GitHubDeviceFlowStartDto {
        device_code: data.device_code,
        user_code: data.user_code,
        verification_uri: data.verification_uri,
        expires_in: data.expires_in,
        interval: data.interval.unwrap_or(5),
    })
}

#[tauri::command]
pub async fn github_app_poll_device_flow(
    state: State<'_, AppState>,
    client_id: String,
    device_code: String,
    project_path: Option<String>,
) -> Result<GitHubDeviceFlowPollDto, ErroApp> {
    let resolved_client_id = if client_id.trim().is_empty() {
        DEFAULT_OAUTH_CLIENT_ID
    } else {
        client_id.trim()
    };
    let client = http_client()?;
    let resp = client
        .post("https://github.com/login/oauth/access_token")
        .header("Accept", "application/json")
        .form(&[
            ("client_id", resolved_client_id),
            ("device_code", device_code.trim()),
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
        ])
        .send()
        .await
        .map_err(|e| ErroApp::interno(format!("erro ao consultar autorização: {e}")))?;

    let data = resp
        .json::<GhTokenResponse>()
        .await
        .map_err(|e| ErroApp::interno(format!("resposta inválida do GitHub OAuth: {e}")))?;

    if let Some(token) = data.access_token {
        let account = github_app_save_token(state, token, project_path).await?;
        return Ok(GitHubDeviceFlowPollDto {
            status: "authorized".to_string(),
            message: None,
            account: Some(account),
        });
    }

    match data.error.as_deref() {
        Some("authorization_pending") => Ok(GitHubDeviceFlowPollDto {
            status: "pending".to_string(),
            message: None,
            account: None,
        }),
        Some("slow_down") => Ok(GitHubDeviceFlowPollDto {
            status: "slow_down".to_string(),
            message: None,
            account: None,
        }),
        Some("expired_token") => Ok(GitHubDeviceFlowPollDto {
            status: "expired".to_string(),
            message: Some("O código expirou. Inicie novamente.".to_string()),
            account: None,
        }),
        Some(other) => Ok(GitHubDeviceFlowPollDto {
            status: "error".to_string(),
            message: Some(data.error_description.unwrap_or_else(|| other.to_string())),
            account: None,
        }),
        None => Ok(GitHubDeviceFlowPollDto {
            status: "pending".to_string(),
            message: None,
            account: None,
        }),
    }
}

#[tauri::command]
pub fn github_app_disconnect(
    state: State<'_, AppState>,
    project_path: Option<String>,
) -> Result<(), ErroApp> {
    let effective_path = resolve_project_path(&state, project_path);
    let token_key = token_key_for_project(effective_path.as_deref());
    delete_api_key(&token_key)
        .map_err(|e| ErroApp::interno(format!("falha ao desconectar GitHub: {e}")))?;
    Ok(())
}

#[derive(Debug, Deserialize)]
struct GhManifestConversionResponse {
    client_id: String,
    html_url: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHubAppCreatedDto {
    pub client_id: String,
    pub app_url: Option<String>,
}

#[tauri::command]
pub async fn github_app_create_via_manifest() -> Result<GitHubAppCreatedDto, ErroApp> {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::time::{Duration, Instant};

    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| ErroApp::interno(format!("falha ao abrir porta local: {e}")))?;
    let port = listener
        .local_addr()
        .map_err(|e| ErroApp::interno(format!("falha ao obter porta local: {e}")))?
        .port();
    listener
        .set_nonblocking(true)
        .map_err(|e| ErroApp::interno(format!("falha ao configurar listener: {e}")))?;

    let start_url = format!("http://127.0.0.1:{port}/start");
    let callback_url = format!("http://127.0.0.1:{port}/callback");
    let manifest = serde_json::json!({
        "name": "Agork Desktop",
        "url": "https://github.com/gilsonmontanhajr/agork",
        "redirect_url": callback_url,
        "callback_url": callback_url,
        "public": false,
        "request_oauth_on_install": true,
        "default_permissions": {
            "contents": "write",
            "issues": "write",
            "pull_requests": "write",
            "metadata": "read",
            "repository_projects": "write",
            "organization_projects": "write"
        },
        "default_events": []
    });
    let manifest_escaped = manifest
        .to_string()
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");

    let start_html = format!(
        "<!doctype html><html><body style='font-family:system-ui;padding:32px'>\
         <p>Redirecionando para o GitHub para criar o Agork Desktop App…</p>\
         <form id='f' action='https://github.com/settings/apps/new' method='post'>\
         <input type='hidden' name='manifest' value=\"{manifest_escaped}\" />\
         <noscript><button type='submit'>Continuar para o GitHub</button></noscript>\
         </form><script>document.getElementById('f').submit();</script></body></html>"
    );

    #[cfg(target_os = "macos")]
    let _ = Command::new("open").arg(&start_url).spawn();
    #[cfg(target_os = "linux")]
    let _ = Command::new("xdg-open").arg(&start_url).spawn();
    #[cfg(target_os = "windows")]
    let _ = Command::new("cmd")
        .args(["/C", "start", "", &start_url])
        .spawn();

    let code = tauri::async_runtime::spawn_blocking(move || -> Result<String, ErroApp> {
        let deadline = Instant::now() + Duration::from_secs(300);
        loop {
            if Instant::now() >= deadline {
                return Err(ErroApp::new(
                    "github",
                    "Tempo esgotado aguardando a criação do GitHub App no navegador.",
                ));
            }
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                    let mut buf = [0u8; 4096];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let first_line = req.lines().next().unwrap_or("");
                    let path = first_line.split_whitespace().nth(1).unwrap_or("/");

                    if path.starts_with("/start") {
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            start_html.len(),
                            start_html
                        );
                        let _ = stream.write_all(resp.as_bytes());
                        let _ = stream.flush();
                    } else if path.starts_with("/callback") {
                        let query = path.split_once('?').map(|x| x.1).unwrap_or("");
                        let code_val = query.split('&').find_map(|pair| {
                            let mut kv = pair.splitn(2, '=');
                            if kv.next() == Some("code") {
                                kv.next().map(|v| v.to_string())
                            } else {
                                None
                            }
                        });
                        let done_html = "<!doctype html><html><body style='font-family:system-ui;padding:32px'><h2>GitHub App criado!</h2><p>Você já pode fechar esta aba e voltar ao Agork.</p></body></html>";
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            done_html.len(),
                            done_html
                        );
                        let _ = stream.write_all(resp.as_bytes());
                        let _ = stream.flush();
                        if let Some(c) = code_val {
                            return Ok(c);
                        }
                        return Err(ErroApp::new(
                            "github",
                            "O GitHub não retornou o código do manifesto.",
                        ));
                    } else {
                        let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nConnection: close\r\n\r\n");
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(120));
                }
                Err(e) => {
                    return Err(ErroApp::interno(format!("erro no servidor local: {e}")));
                }
            }
        }
    })
    .await
    .map_err(|e| ErroApp::interno(format!("falha interna ao aguardar callback: {e}")))??;

    let client = http_client()?;
    let resp = client
        .post(format!(
            "https://api.github.com/app-manifests/{code}/conversions"
        ))
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| ErroApp::interno(format!("erro ao converter manifesto do GitHub App: {e}")))?;

    if !resp.status().is_success() {
        return Err(ErroApp::new(
            "github",
            format!(
                "Falha ao concluir criação do GitHub App (HTTP {}).",
                resp.status().as_u16()
            ),
        ));
    }

    let data = resp
        .json::<GhManifestConversionResponse>()
        .await
        .map_err(|e| ErroApp::interno(format!("resposta inválida da conversão: {e}")))?;

    let _ = set_api_key(SECRET_CLIENT_ID_KEY, data.client_id.trim());
    Ok(GitHubAppCreatedDto {
        client_id: data.client_id,
        app_url: data.html_url,
    })
}

#[tauri::command]
pub async fn github_app_dashboard(
    state: State<'_, AppState>,
    subrepo_path: Option<String>,
) -> Result<GitHubDashboardDto, ErroApp> {
    let project_root = active_project_path(&state);
    let token_key = token_key_for_project(project_root.as_deref());
    let token = get_api_key(&token_key)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ErroApp::new(
                "github",
                "GitHub não conectado para este projeto. Conecte uma conta do GitHub para este projeto.",
            )
        })?;

    let repo_dir = resolve_repo_dir(&state, subrepo_path.as_deref())?;
    let branch = read_git_branch(&repo_dir);
    let commits_count = read_git_commits_count(&repo_dir);
    let (owner, repo) = detect_project_github_repo(&repo_dir)?;
    let client = http_client()?;
    let base = format!("https://api.github.com/repos/{owner}/{repo}");

    let repo_resp = client
        .get(&base)
        .header("Accept", "application/vnd.github+json")
        .bearer_auth(&token)
        .send()
        .await;
    let issues_resp = client
        .get(format!("{base}/issues?state=all&per_page=50"))
        .header("Accept", "application/vnd.github+json")
        .bearer_auth(&token)
        .send()
        .await;
    let pulls_resp = client
        .get(format!("{base}/pulls?state=open&per_page=30"))
        .header("Accept", "application/vnd.github+json")
        .bearer_auth(&token)
        .send()
        .await;
    let tags_resp = client
        .get(format!("{base}/tags?per_page=1"))
        .header("Accept", "application/vnd.github+json")
        .bearer_auth(&token)
        .send()
        .await;
    let runs_resp = client
        .get(format!("{base}/actions/runs?per_page=25"))
        .header("Accept", "application/vnd.github+json")
        .bearer_auth(&token)
        .send()
        .await;

    let repo_resp =
        repo_resp.map_err(|e| ErroApp::interno(format!("erro ao consultar repositório: {e}")))?;
    if !repo_resp.status().is_success() {
        let code = repo_resp.status().as_u16();
        if code == 403 {
            return Err(ErroApp::new(
                "github",
                format!(
                    "A organização '{owner}' bloqueia apps OAuth até serem aprovados (HTTP 403). Clique em 'Autorizar organização no GitHub', clique em Grant ao lado de '{owner}' e depois clique em Atualizar."
                ),
            ));
        }
        return Err(ErroApp::new(
            "github",
            format!("Não foi possível acessar {owner}/{repo} no GitHub (HTTP {code})."),
        ));
    }
    let repo_data = repo_resp
        .json::<GhRepoResponse>()
        .await
        .map_err(|e| ErroApp::interno(format!("resposta inválida do repositório: {e}")))?;

    let latest_tag = match tags_resp {
        Ok(r) if r.status().is_success() => r
            .json::<Vec<GhTagResponse>>()
            .await
            .ok()
            .and_then(|mut list| list.drain(..).next().map(|t| t.name)),
        _ => None,
    };

    let issues = match issues_resp {
        Ok(r) if r.status().is_success() => r
            .json::<Vec<GhIssueResponse>>()
            .await
            .unwrap_or_default()
            .into_iter()
            .filter(|item| item.pull_request.is_none())
            .map(|item| GitHubIssueDto {
                number: item.number,
                title: item.title,
                state: item.state,
                url: item.html_url,
                updated_at: item.updated_at,
                author: item.user.map(|u| GitHubAuthorDto { login: u.login }),
                labels: item
                    .labels
                    .unwrap_or_default()
                    .into_iter()
                    .map(|l| GitHubLabelDto { name: l.name })
                    .collect(),
            })
            .collect(),
        _ => Vec::new(),
    };

    let pull_requests = match pulls_resp {
        Ok(r) if r.status().is_success() => r
            .json::<Vec<GhPullResponse>>()
            .await
            .unwrap_or_default()
            .into_iter()
            .map(|pr| GitHubPullRequestDto {
                number: pr.number,
                title: pr.title,
                state: pr.state,
                url: pr.html_url,
                updated_at: pr.updated_at,
                author: pr.user.map(|u| GitHubAuthorDto { login: u.login }),
                head_ref_name: pr.head.ref_name,
                base_ref_name: pr.base.ref_name,
                is_draft: pr.draft.unwrap_or(false),
                merged_at: pr.merged_at,
            })
            .collect(),
        _ => Vec::new(),
    };

    let runs = match runs_resp {
        Ok(r) if r.status().is_success() => r
            .json::<GhWorkflowRunsResponse>()
            .await
            .map(|res| {
                res.workflow_runs
                    .into_iter()
                    .map(|run| GitHubWorkflowRunDto {
                        id: run.id,
                        name: run.name.unwrap_or_else(|| "Workflow".to_string()),
                        display_title: run.display_title,
                        status: run.status.unwrap_or_else(|| "unknown".to_string()),
                        conclusion: run.conclusion,
                        head_branch: run.head_branch,
                        event: run.event,
                        url: run.html_url,
                        updated_at: run.updated_at,
                        run_number: run.run_number,
                    })
                    .collect()
            })
            .unwrap_or_default(),
        _ => Vec::new(),
    };

    Ok(GitHubDashboardDto {
        repository: GitHubRepositoryDto {
            name_with_owner: repo_data.full_name,
            url: repo_data.html_url,
            language: repo_data.language,
            pushed_at: repo_data.pushed_at,
            latest_tag,
        },
        branch,
        commits_count,
        issues,
        runs,
        pull_requests,
    })
}

#[cfg(test)]
mod status_dos_repositorios {
    use super::*;
    use serde_json::json;

    #[test]
    fn le_pipeline_e_pr_da_branch() {
        let falhou = json!({"workflow_runs": [{"conclusion": "failure"}]});
        let rodando = json!({"workflow_runs": [{"conclusion": null}]});
        assert!(pipeline_quebrado(&falhou));
        assert!(!pipeline_quebrado(&rodando));
        assert!(!pipeline_quebrado(&serde_json::Value::Null));

        let pulls = json!([
            {"number": 3, "head": {"ref": "outra"}},
            {"number": 7, "head": {"ref": "feat"}},
        ]);
        assert_eq!(prs_abertos(&pulls, Some("feat")), (2, Some(7)));
        assert_eq!(prs_abertos(&pulls, Some("main")), (2, None));
        assert_eq!(prs_abertos(&serde_json::Value::Null, None), (0, None));
    }
}
