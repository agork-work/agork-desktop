use std::process::Command;

use agork_store::{delete_api_key, get_api_key, set_api_key};
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::erro::ErroApp;
use crate::state::{bloquear, AppState};

const SECRET_TOKEN_KEY: &str = "github_agork_token";
const SECRET_CLIENT_ID_KEY: &str = "github_agork_client_id";
const GH_CLI_ACCOUNT_KEY: &str = "gh_cli_account";
const DEFAULT_OAUTH_CLIENT_ID: &str = "Ov23liHC7SVqJe2Yj18r";
const GITHUB_OAUTH_SCOPES: &str = "repo workflow read:user read:org project read:project";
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

fn meta_key(token_key: &str) -> String {
    format!("{token_key}:meta")
}

fn refresh_key(token_key: &str) -> String {
    format!("{token_key}:refresh")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedGitHubAccount {
    login: String,
    name: Option<String>,
    avatar_url: Option<String>,
}

fn read_non_empty_secret(key: &str) -> Option<String> {
    get_api_key(key)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn resolve_token_and_key(effective_path: Option<&str>) -> Option<(String, String)> {
    let project_key = token_key_for_project(effective_path);
    if let Some(token) = read_non_empty_secret(&project_key) {
        return Some((token, project_key));
    }
    if project_key != SECRET_TOKEN_KEY {
        if let Some(token) = read_non_empty_secret(SECRET_TOKEN_KEY) {
            return Some((token, SECRET_TOKEN_KEY.to_string()));
        }
    }
    None
}

fn gh_account_key_for_project(project_path: Option<&str>) -> String {
    let Some(raw) = project_path else {
        return GH_CLI_ACCOUNT_KEY.to_string();
    };
    let normalized = raw.trim().trim_end_matches(['/', '\\']);
    if normalized.is_empty() {
        return GH_CLI_ACCOUNT_KEY.to_string();
    }
    format!(
        "{GH_CLI_ACCOUNT_KEY}:proj:{:016x}",
        fnv1a_64(normalized.as_bytes())
    )
}

fn parse_gh_auth_status_accounts(output: &str) -> Vec<String> {
    let mut accounts = Vec::new();
    for line in output.lines() {
        if let Some(pos) = line.find("account ") {
            let rest = &line[pos + "account ".len()..];
            if let Some(account) = rest.split_whitespace().next() {
                let clean = account.trim_matches(|c: char| c == '(' || c == ')' || c == ',');
                if !clean.is_empty() && !accounts.iter().any(|a| a == clean) {
                    accounts.push(clean.to_string());
                }
            }
        }
    }
    accounts
}

fn gh_token_for_account(account: &str) -> Option<String> {
    let out = Command::new("gh")
        .args(["auth", "token", "--user", account.trim()])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let token = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if token.is_empty() {
        None
    } else {
        Some(token)
    }
}

#[tauri::command]
pub fn gh_list_accounts() -> Result<Vec<String>, ErroApp> {
    let out = Command::new("gh")
        .args(["auth", "status"])
        .output()
        .map_err(|e| ErroApp::new("github", format!("gh CLI não encontrado: {e}")))?;
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(parse_gh_auth_status_accounts(&combined))
}

#[tauri::command]
pub fn gh_get_project_account(
    state: State<'_, AppState>,
    project_path: Option<String>,
) -> Result<Option<String>, ErroApp> {
    let effective_path = resolve_project_path(&state, project_path);
    let key = gh_account_key_for_project(effective_path.as_deref());
    Ok(read_non_empty_secret(&key))
}

#[tauri::command]
pub fn gh_set_project_account(
    state: State<'_, AppState>,
    project_path: Option<String>,
    account: Option<String>,
) -> Result<Option<String>, ErroApp> {
    let effective_path = resolve_project_path(&state, project_path);
    let key = gh_account_key_for_project(effective_path.as_deref());
    let cleaned = account
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    match cleaned {
        Some(acc) => {
            set_api_key(&key, &acc)
                .map_err(|e| ErroApp::interno(format!("falha ao salvar conta gh: {e}")))?;
            Ok(Some(acc))
        }
        None => {
            delete_api_key(&key)
                .map_err(|e| ErroApp::interno(format!("falha ao remover conta gh: {e}")))?;
            Ok(None)
        }
    }
}

/// Retorna o token GitHub persistido para o projeto (priorizando a conta `gh` configurada
/// via `gh auth token --user <conta>`, com fallback para o token do Agork GitHub App),
/// para injeção segura no ambiente de execução dos agentes.
pub fn resolve_project_github_token(project_path: Option<&str>) -> Option<String> {
    let gh_key = gh_account_key_for_project(project_path);
    if let Some(account) = read_non_empty_secret(&gh_key) {
        if let Some(token) = gh_token_for_account(&account) {
            return Some(token);
        }
    }
    resolve_token_and_key(project_path).map(|(token, _)| token)
}

fn read_cached_account(token_key: &str) -> Option<CachedGitHubAccount> {
    let raw = read_non_empty_secret(&meta_key(token_key)).or_else(|| {
        if token_key != SECRET_TOKEN_KEY {
            read_non_empty_secret(&meta_key(SECRET_TOKEN_KEY))
        } else {
            None
        }
    })?;
    serde_json::from_str::<CachedGitHubAccount>(&raw).ok()
}

fn persist_github_credentials(
    effective_path: Option<&str>,
    token: &str,
    refresh_token: Option<&str>,
    user: &GhUserResponse,
) -> Result<(), ErroApp> {
    let token_key = token_key_for_project(effective_path);
    let cached = CachedGitHubAccount {
        login: user.login.clone(),
        name: user.name.clone(),
        avatar_url: user.avatar_url.clone(),
    };
    let cached_json = serde_json::to_string(&cached)
        .map_err(|e| ErroApp::interno(format!("falha ao serializar conta GitHub: {e}")))?;

    set_api_key(&token_key, token)
        .map_err(|e| ErroApp::interno(format!("falha ao salvar token: {e}")))?;
    let _ = set_api_key(&meta_key(&token_key), &cached_json);
    if let Some(rt) = refresh_token.map(str::trim).filter(|s| !s.is_empty()) {
        let _ = set_api_key(&refresh_key(&token_key), rt);
    }

    // Garante persistência global padrão quando a primeira conexão ocorre dentro de um projeto,
    // evitando que o app apareça desconectado ao reiniciar sem projeto aberto ou em outro projeto.
    if token_key != SECRET_TOKEN_KEY && read_non_empty_secret(SECRET_TOKEN_KEY).is_none() {
        let _ = set_api_key(SECRET_TOKEN_KEY, token);
        let _ = set_api_key(&meta_key(SECRET_TOKEN_KEY), &cached_json);
        if let Some(rt) = refresh_token.map(str::trim).filter(|s| !s.is_empty()) {
            let _ = set_api_key(&refresh_key(SECRET_TOKEN_KEY), rt);
        }
    }

    Ok(())
}

fn clear_github_credentials_for_key(key: &str) -> Result<(), ErroApp> {
    delete_api_key(key)
        .map_err(|e| ErroApp::interno(format!("falha ao desconectar GitHub: {e}")))?;
    let _ = delete_api_key(&meta_key(key));
    let _ = delete_api_key(&refresh_key(key));
    Ok(())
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
    /// Diferencia falta de internet ("offline") de token inválido ("invalid_token") (#104).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<String>,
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
    refresh_token: Option<String>,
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

enum FetchUserError {
    Unauthorized,
    Transient(String),
}

async fn fetch_user_detailed(token: &str) -> Result<GhUserResponse, FetchUserError> {
    let client = http_client().map_err(|e| FetchUserError::Transient(e.message))?;
    let resp = client
        .get("https://api.github.com/user")
        .header("Accept", "application/vnd.github+json")
        .bearer_auth(token)
        .send()
        .await
        .map_err(|e| FetchUserError::Transient(format!("erro de conexão com o GitHub: {e}")))?;

    if resp.status().as_u16() == 401 {
        return Err(FetchUserError::Unauthorized);
    }
    if !resp.status().is_success() {
        return Err(FetchUserError::Transient(format!(
            "GitHub retornou HTTP {}.",
            resp.status().as_u16()
        )));
    }
    resp.json::<GhUserResponse>()
        .await
        .map_err(|e| FetchUserError::Transient(format!("resposta inválida do GitHub: {e}")))
}

async fn fetch_user(token: &str) -> Result<GhUserResponse, ErroApp> {
    match fetch_user_detailed(token).await {
        Ok(user) => Ok(user),
        Err(FetchUserError::Unauthorized) => Err(ErroApp::new(
            "github",
            "Token do GitHub inválido ou expirado (HTTP 401).".to_string(),
        )),
        Err(FetchUserError::Transient(msg)) => Err(ErroApp::interno(msg)),
    }
}

async fn refresh_oauth_token(refresh_token: &str) -> Option<(String, Option<String>)> {
    let client = http_client().ok()?;
    let resp = client
        .post("https://github.com/login/oauth/access_token")
        .header("Accept", "application/json")
        .form(&[
            ("client_id", DEFAULT_OAUTH_CLIENT_ID),
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token.trim()),
        ])
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let data = resp.json::<GhTokenResponse>().await.ok()?;
    let access = data
        .access_token
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())?;
    let next_refresh = data
        .refresh_token
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    Some((access, next_refresh))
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
    let Some((token, token_key)) = resolve_token_and_key(effective_path.as_deref()) else {
        return Ok(GitHubAppStatusDto {
            connected: false,
            login: None,
            name: None,
            avatar_url: None,
            client_id,
            error_kind: None,
            error_message: None,
        });
    };

    match fetch_user_detailed(&token).await {
        Ok(user) => {
            let cached = CachedGitHubAccount {
                login: user.login.clone(),
                name: user.name.clone(),
                avatar_url: user.avatar_url.clone(),
            };
            if let Ok(json) = serde_json::to_string(&cached) {
                let _ = set_api_key(&meta_key(&token_key), &json);
            }
            Ok(GitHubAppStatusDto {
                connected: true,
                login: Some(user.login),
                name: user.name,
                avatar_url: user.avatar_url,
                client_id,
                error_kind: None,
                error_message: None,
            })
        }
        Err(FetchUserError::Unauthorized) => {
            // Se houver refresh_token salvo (GitHub App OAuth com expiração), renova automaticamente.
            if let Some(rt) = read_non_empty_secret(&refresh_key(&token_key)) {
                if let Some((new_token, next_refresh)) = refresh_oauth_token(&rt).await {
                    if let Ok(user) = fetch_user_detailed(&new_token).await {
                        let effective_for_save = if token_key == SECRET_TOKEN_KEY {
                            None
                        } else {
                            effective_path.as_deref()
                        };
                        let _ = persist_github_credentials(
                            effective_for_save,
                            &new_token,
                            next_refresh.as_deref().or(Some(rt.as_str())),
                            &user,
                        );
                        return Ok(GitHubAppStatusDto {
                            connected: true,
                            login: Some(user.login),
                            name: user.name,
                            avatar_url: user.avatar_url,
                            client_id,
                            error_kind: None,
                            error_message: None,
                        });
                    }
                }
            }
            Ok(GitHubAppStatusDto {
                connected: false,
                login: None,
                name: None,
                avatar_url: None,
                client_id,
                error_kind: Some("invalid_token".to_string()),
                error_message: Some("Token do GitHub inválido ou expirado (HTTP 401).".to_string()),
            })
        }
        Err(FetchUserError::Transient(msg)) => {
            // Erro transitório (sem rede, timeout, 5xx): mantém a sessão conectada com os metadados em cache e sinaliza offline (#104).
            let cached = read_cached_account(&token_key);
            Ok(GitHubAppStatusDto {
                connected: true,
                login: cached.as_ref().map(|c| c.login.clone()),
                name: cached.as_ref().and_then(|c| c.name.clone()),
                avatar_url: cached.and_then(|c| c.avatar_url),
                client_id,
                error_kind: Some("offline".to_string()),
                error_message: Some(msg),
            })
        }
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
    persist_github_credentials(effective_path.as_deref(), trimmed, None, &user)?;
    Ok(GitHubAppStatusDto {
        connected: true,
        login: Some(user.login),
        name: user.name,
        avatar_url: user.avatar_url,
        client_id: saved_client_id(),
        error_kind: None,
        error_message: None,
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
        let trimmed = token.trim();
        let user = fetch_user(trimmed).await?;
        let effective_path = resolve_project_path(&state, project_path);
        persist_github_credentials(
            effective_path.as_deref(),
            trimmed,
            data.refresh_token.as_deref(),
            &user,
        )?;
        let account = GitHubAppStatusDto {
            connected: true,
            login: Some(user.login),
            name: user.name,
            avatar_url: user.avatar_url,
            client_id: saved_client_id(),
            error_kind: None,
            error_message: None,
        };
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
    let had_project_token = read_non_empty_secret(&token_key).is_some();
    clear_github_credentials_for_key(&token_key)?;
    if token_key != SECRET_TOKEN_KEY && !had_project_token {
        clear_github_credentials_for_key(SECRET_TOKEN_KEY)?;
    }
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
    let (token, _) = resolve_token_and_key(project_root.as_deref()).ok_or_else(|| {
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

    // Executa as 5 consultas em paralelo (#104).
    let (c1, t1, u1) = (client.clone(), token.clone(), base.clone());
    let repo_task = tauri::async_runtime::spawn(async move {
        c1.get(&u1)
            .header("Accept", "application/vnd.github+json")
            .bearer_auth(&t1)
            .send()
            .await
    });
    let (c2, t2, u2) = (
        client.clone(),
        token.clone(),
        format!("{base}/issues?state=all&per_page=50"),
    );
    let issues_task = tauri::async_runtime::spawn(async move {
        c2.get(&u2)
            .header("Accept", "application/vnd.github+json")
            .bearer_auth(&t2)
            .send()
            .await
    });
    let (c3, t3, u3) = (
        client.clone(),
        token.clone(),
        format!("{base}/pulls?state=open&per_page=30"),
    );
    let pulls_task = tauri::async_runtime::spawn(async move {
        c3.get(&u3)
            .header("Accept", "application/vnd.github+json")
            .bearer_auth(&t3)
            .send()
            .await
    });
    let (c4, t4, u4) = (
        client.clone(),
        token.clone(),
        format!("{base}/tags?per_page=1"),
    );
    let tags_task = tauri::async_runtime::spawn(async move {
        c4.get(&u4)
            .header("Accept", "application/vnd.github+json")
            .bearer_auth(&t4)
            .send()
            .await
    });
    let (c5, t5, u5) = (
        client.clone(),
        token.clone(),
        format!("{base}/actions/runs?per_page=25"),
    );
    let runs_task = tauri::async_runtime::spawn(async move {
        c5.get(&u5)
            .header("Accept", "application/vnd.github+json")
            .bearer_auth(&t5)
            .send()
            .await
    });

    let repo_resp = repo_task
        .await
        .map_err(|e| ErroApp::interno(format!("erro interno ao consultar repositório: {e}")))?;
    let issues_resp = issues_task.await.ok();
    let pulls_resp = pulls_task.await.ok();
    let tags_resp = tags_task.await.ok();
    let runs_resp = runs_task.await.ok();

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

    let mut errors: Vec<String> = Vec::new();

    let latest_tag = match tags_resp {
        Some(Ok(r)) if r.status().is_success() => r
            .json::<Vec<GhTagResponse>>()
            .await
            .ok()
            .and_then(|mut list| list.drain(..).next().map(|t| t.name)),
        _ => None,
    };

    let issues = match issues_resp {
        Some(Ok(r)) if r.status().is_success() => match r.json::<Vec<GhIssueResponse>>().await {
            Ok(list) => list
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
            Err(e) => {
                errors.push(format!("Falha ao interpretar issues: {e}"));
                Vec::new()
            }
        },
        Some(Ok(r)) => {
            errors.push(format!(
                "Falha ao carregar issues (HTTP {}).",
                r.status().as_u16()
            ));
            Vec::new()
        }
        Some(Err(e)) => {
            errors.push(format!("Falha ao carregar issues: {e}"));
            Vec::new()
        }
        None => {
            errors.push("Falha interna ao carregar issues.".to_string());
            Vec::new()
        }
    };

    let pull_requests = match pulls_resp {
        Some(Ok(r)) if r.status().is_success() => match r.json::<Vec<GhPullResponse>>().await {
            Ok(list) => list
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
            Err(e) => {
                errors.push(format!("Falha ao interpretar pull requests: {e}"));
                Vec::new()
            }
        },
        Some(Ok(r)) => {
            errors.push(format!(
                "Falha ao carregar pull requests (HTTP {}).",
                r.status().as_u16()
            ));
            Vec::new()
        }
        Some(Err(e)) => {
            errors.push(format!("Falha ao carregar pull requests: {e}"));
            Vec::new()
        }
        None => {
            errors.push("Falha interna ao carregar pull requests.".to_string());
            Vec::new()
        }
    };

    let runs = match runs_resp {
        Some(Ok(r)) if r.status().is_success() => match r.json::<GhWorkflowRunsResponse>().await {
            Ok(res) => res
                .workflow_runs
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
                .collect(),
            Err(e) => {
                errors.push(format!("Falha ao interpretar execuções do Actions: {e}"));
                Vec::new()
            }
        },
        Some(Ok(r)) => {
            errors.push(format!(
                "Falha ao carregar execuções do Actions (HTTP {}).",
                r.status().as_u16()
            ));
            Vec::new()
        }
        Some(Err(e)) => {
            errors.push(format!("Falha ao carregar execuções do Actions: {e}"));
            Vec::new()
        }
        None => {
            errors.push("Falha interna ao carregar execuções do Actions.".to_string());
            Vec::new()
        }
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
        errors,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn github_token_persists_with_global_fallback_and_cached_meta() {
        let temp = std::env::temp_dir().join(format!(
            "agork-github-secrets-test-{}.json",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&temp);
        std::env::set_var("AGORK_SECRETS_PATH", &temp);

        let user = GhUserResponse {
            login: "agork-tester".to_string(),
            name: Some("Agork Tester".to_string()),
            avatar_url: Some("https://example.com/avatar.png".to_string()),
        };

        // Salvar dentro de um projeto também semeia o fallback global.
        persist_github_credentials(Some("/tmp/proj-a"), "ghu_token_a", Some("ghr_ref_a"), &user)
            .expect("salva credenciais do projeto");

        // Ao reiniciar sem projeto aberto (None) ou em outro projeto (/tmp/proj-b),
        // resolve_token_and_key continua encontrando o token persistido.
        let (tok_none, key_none) = resolve_token_and_key(None).expect("fallback global");
        assert_eq!(tok_none, "ghu_token_a");
        assert_eq!(key_none, SECRET_TOKEN_KEY);

        let (tok_other, key_other) =
            resolve_token_and_key(Some("/tmp/proj-b")).expect("fallback em outro projeto");
        assert_eq!(tok_other, "ghu_token_a");
        assert_eq!(key_other, SECRET_TOKEN_KEY);

        let cached = read_cached_account(&key_other).expect("metadados em cache");
        assert_eq!(cached.login, "agork-tester");
        assert_eq!(cached.name.as_deref(), Some("Agork Tester"));

        // Limpar remove token, metadados e refresh token.
        clear_github_credentials_for_key(SECRET_TOKEN_KEY).expect("limpa global");
        assert!(read_non_empty_secret(SECRET_TOKEN_KEY).is_none());
        assert!(read_non_empty_secret(&meta_key(SECRET_TOKEN_KEY)).is_none());
        assert!(read_non_empty_secret(&refresh_key(SECRET_TOKEN_KEY)).is_none());

        let _ = std::fs::remove_file(&temp);
        std::env::remove_var("AGORK_SECRETS_PATH");
    }
}
