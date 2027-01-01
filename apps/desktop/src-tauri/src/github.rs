use std::collections::BTreeMap;
use std::process::Command;

use agork_store::{delete_api_key, get_api_key, set_api_key, set_api_keys, SecretError};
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
    resolve_token_and_key_checked(effective_path).ok().flatten()
}

fn resolve_token_and_key_checked(
    effective_path: Option<&str>,
) -> Result<Option<(String, String)>, SecretError> {
    let project_key = token_key_for_project(effective_path);
    let mut keys = vec![project_key];
    if keys[0] != SECRET_TOKEN_KEY {
        keys.push(SECRET_TOKEN_KEY.to_string());
    }
    for key in keys {
        match get_api_key(&key) {
            Ok(token) if !token.trim().is_empty() => {
                return Ok(Some((token.trim().to_string(), key)))
            }
            Ok(_) | Err(SecretError::NotFound) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(None)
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
    resolve_selected_gh_token(read_non_empty_secret(&gh_key), gh_token_for_account, || {
        resolve_token_and_key(project_path).map(|(token, _)| token)
    })
}

fn resolve_selected_gh_token(
    account: Option<String>,
    lookup: impl FnOnce(&str) -> Option<String>,
    fallback: impl FnOnce() -> Option<String>,
) -> Option<String> {
    account.as_deref().and_then(lookup).or_else(fallback)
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

    let mut updates = BTreeMap::from([
        (token_key.clone(), token.to_string()),
        (meta_key(&token_key), cached_json.clone()),
    ]);
    let mut remove = Vec::new();
    if let Some(rt) = refresh_token.map(str::trim).filter(|s| !s.is_empty()) {
        updates.insert(refresh_key(&token_key), rt.to_string());
    } else {
        remove.push(refresh_key(&token_key));
    }

    // Mantém o fallback global apenas quando ainda não há uma conta global.
    if token_key != SECRET_TOKEN_KEY {
        match get_api_key(SECRET_TOKEN_KEY) {
            Ok(_) => {}
            Err(SecretError::NotFound) => {
                updates.insert(SECRET_TOKEN_KEY.to_string(), token.to_string());
                updates.insert(meta_key(SECRET_TOKEN_KEY), cached_json);
                if let Some(rt) = refresh_token.map(str::trim).filter(|s| !s.is_empty()) {
                    updates.insert(refresh_key(SECRET_TOKEN_KEY), rt.to_string());
                } else {
                    remove.push(refresh_key(SECRET_TOKEN_KEY));
                }
            }
            Err(error) => {
                return Err(ErroApp::interno(format!(
                    "falha ao ler conta GitHub: {error}"
                )))
            }
        }
    }
    set_api_keys(&updates, &remove)
        .map_err(|e| ErroApp::interno(format!("falha ao salvar credenciais GitHub: {e}")))?;

    Ok(())
}

pub(crate) fn copy_github_credentials(source: &str, target: &str) -> Result<bool, ErroApp> {
    if source == target {
        return Ok(false);
    }
    match get_api_key(target) {
        Ok(_) => return Ok(false),
        Err(SecretError::NotFound) => {}
        Err(error) => return Err(ErroApp::interno(error.to_string())),
    }
    let token = match get_api_key(source) {
        Ok(token) => token,
        Err(SecretError::NotFound) => return Ok(false),
        Err(error) => return Err(ErroApp::interno(error.to_string())),
    };
    let mut updates = BTreeMap::from([(target.to_string(), token)]);
    let mut remove = Vec::new();
    for (source_key, target_key) in [
        (meta_key(source), meta_key(target)),
        (refresh_key(source), refresh_key(target)),
    ] {
        match get_api_key(&source_key) {
            Ok(value) => {
                updates.insert(target_key, value);
            }
            Err(SecretError::NotFound) => remove.push(target_key),
            Err(error) => return Err(ErroApp::interno(error.to_string())),
        }
    }
    set_api_keys(&updates, &remove).map_err(|error| ErroApp::interno(error.to_string()))?;
    Ok(true)
}

pub(crate) fn clear_github_credentials_for_key(key: &str) -> Result<(), ErroApp> {
    set_api_keys(
        &BTreeMap::new(),
        &[key.to_string(), meta_key(key), refresh_key(key)],
    )
    .map_err(|e| ErroApp::interno(format!("falha ao desconectar GitHub: {e}")))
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
    pub created_at: Option<String>,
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
    pub head_sha: Option<String>,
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
    head_sha: Option<String>,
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
    created_at: Option<String>,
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
    #[serde(default)]
    sha: Option<String>,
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
    Offline(String),
    Transient(String),
}

fn erro_status_usuario(status: reqwest::StatusCode) -> Option<FetchUserError> {
    if status == reqwest::StatusCode::UNAUTHORIZED {
        Some(FetchUserError::Unauthorized)
    } else if !status.is_success() {
        Some(FetchUserError::Transient(format!(
            "GitHub retornou HTTP {}.",
            status.as_u16()
        )))
    } else {
        None
    }
}

async fn fetch_user_detailed(token: &str) -> Result<GhUserResponse, FetchUserError> {
    let client = http_client().map_err(|e| FetchUserError::Transient(e.message))?;
    let resp = client
        .get("https://api.github.com/user")
        .header("Accept", "application/vnd.github+json")
        .bearer_auth(token)
        .send()
        .await
        .map_err(|e| {
            let message = format!("erro de conexão com o GitHub: {e}");
            if e.is_connect() || e.is_timeout() {
                FetchUserError::Offline(message)
            } else {
                FetchUserError::Transient(message)
            }
        })?;

    if let Some(error) = erro_status_usuario(resp.status()) {
        return Err(error);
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
        Err(FetchUserError::Offline(msg) | FetchUserError::Transient(msg)) => {
            Err(ErroApp::interno(msg))
        }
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

fn trusted_github_slug(remote: &str) -> Option<(String, String)> {
    let remote = remote.trim().trim_end_matches('/').trim_end_matches(".git");
    let path = if let Some(path) = remote.strip_prefix("git@github.com:") {
        path.to_owned()
    } else {
        let url = reqwest::Url::parse(remote).ok()?;
        if url.host_str()? != "github.com"
            || !matches!(url.scheme(), "https" | "ssh")
            || url.port().is_some()
        {
            return None;
        }
        url.path().trim_start_matches('/').to_owned()
    };
    let parts: Vec<_> = path.split('/').collect();
    if parts.len() != 2
        || parts.iter().any(|p| {
            p.is_empty()
                || !p
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        })
    {
        return None;
    }
    Some((parts[0].into(), parts[1].into()))
}

fn trusted_remote(dir: &std::path::Path) -> Option<(String, String)> {
    let output = Command::new("git")
        .args(["remote", "get-url", "origin"])
        .current_dir(dir)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    trusted_github_slug(&String::from_utf8_lossy(&output.stdout))
}

fn allowed_pull_repo(owner: &str, repo: &str, remotes: &[(String, String)]) -> bool {
    remotes
        .iter()
        .any(|(o, r)| o.eq_ignore_ascii_case(owner) && r.eq_ignore_ascii_case(repo))
}

fn remote_pull_host(remote: &str) -> Option<String> {
    let remote = remote.trim();
    let host = if let Some((host, path)) = remote
        .split_once(':')
        .filter(|(h, _)| h.contains('@') && !h.contains('/'))
    {
        if path.trim_matches('/').split('/').count() != 2 {
            return None;
        }
        host.rsplit('@').next()?.to_ascii_lowercase()
    } else {
        let url = reqwest::Url::parse(remote).ok()?;
        if !matches!(url.scheme(), "https" | "ssh")
            || url.path().trim_matches('/').split('/').count() != 2
        {
            return None;
        }
        url.host_str()?.to_ascii_lowercase()
    };
    if matches!(host.as_str(), "gitlab.com" | "bitbucket.org") || host.is_empty() {
        return None;
    }
    Some(host)
}

#[tauri::command]
pub async fn github_project_pull_hosts(state: State<'_, AppState>) -> Result<Vec<String>, ErroApp> {
    let project =
        active_project_path(&state).ok_or_else(|| ErroApp::interno("Nenhum projeto aberto."))?;
    let directories = bloquear(&state.project)?
        .as_ref()
        .map(|p| p.directories.clone())
        .unwrap_or_default();
    tauri::async_runtime::spawn_blocking(move || {
        let mut hosts = std::collections::BTreeSet::new();
        for base in std::iter::once(std::path::PathBuf::from(project)).chain(directories) {
            let Ok(canonical_base) = base.canonicalize() else {
                continue;
            };
            let mut repos = Vec::new();
            scan_git_repos(&base, &base, 3, &mut repos);
            for repo in repos {
                let Ok(path) = base.join(repo.path).canonicalize() else {
                    continue;
                };
                if !path.starts_with(&canonical_base) {
                    continue;
                }
                let Ok(output) = Command::new("git")
                    .args(["remote", "get-url", "origin"])
                    .current_dir(path)
                    .output()
                else {
                    continue;
                };
                if output.status.success() {
                    if let Some(host) = remote_pull_host(&String::from_utf8_lossy(&output.stdout)) {
                        hosts.insert(host);
                    }
                }
            }
        }
        hosts.into_iter().collect()
    })
    .await
    .map_err(ErroApp::interno)
}

async fn authorized_pull_token(
    state: &AppState,
    owner: &str,
    repo: &str,
) -> Result<String, ErroApp> {
    let project =
        active_project_path(state).ok_or_else(|| ErroApp::interno("Nenhum projeto aberto."))?;
    let directories = bloquear(&state.project)?
        .as_ref()
        .map(|p| p.directories.clone())
        .unwrap_or_default();
    let root = std::path::PathBuf::from(&project);
    let remotes = tauri::async_runtime::spawn_blocking(move || {
        let mut found = Vec::new();
        for base in std::iter::once(root).chain(directories) {
            let Ok(canonical_base) = base.canonicalize() else {
                continue;
            };
            let mut repos = Vec::new();
            scan_git_repos(&base, &base, 3, &mut repos);
            for repo in repos {
                let Ok(path) = base.join(repo.path).canonicalize() else {
                    continue;
                };
                if path.starts_with(&canonical_base) {
                    if let Some(remote) = trusted_remote(&path) {
                        found.push(remote);
                    }
                }
            }
        }
        found
    })
    .await
    .map_err(ErroApp::interno)?;
    if !allowed_pull_repo(owner, repo, &remotes) {
        return Err(ErroApp::interno("O repositório não pertence ao projeto."));
    }
    let (token, _) = resolve_token_and_key(Some(&project))
        .ok_or_else(|| ErroApp::interno("GitHub não conectado."))?;
    Ok(token)
}

#[tauri::command]
pub async fn github_pull_request(
    state: State<'_, AppState>,
    owner: String,
    repo: String,
    number: u64,
) -> Result<GitHubPullRequestDto, ErroApp> {
    if number == 0 {
        return Err(ErroApp::interno("Número de PR inválido."));
    }
    let token = authorized_pull_token(&state, &owner, &repo).await?;
    let response = http_client()?
        .get(format!(
            "https://api.github.com/repos/{owner}/{repo}/pulls/{number}"
        ))
        .header("Accept", "application/vnd.github+json")
        .bearer_auth(token)
        .send()
        .await
        .map_err(ErroApp::interno)?
        .error_for_status()
        .map_err(ErroApp::interno)?
        .json::<GhPullResponse>()
        .await
        .map_err(ErroApp::interno)?;
    Ok(GitHubPullRequestDto {
        number: response.number,
        title: response.title,
        state: response.state,
        url: response.html_url,
        updated_at: response.updated_at,
        created_at: response.created_at,
        author: response.user.map(|u| GitHubAuthorDto { login: u.login }),
        head_ref_name: response.head.ref_name,
        base_ref_name: response.base.ref_name,
        is_draft: response.draft.unwrap_or(false),
        merged_at: response.merged_at,
    })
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

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedIssuesRepo {
    owner: String,
    repo: String,
    count: Option<u64>,
    error: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedIssuesReport {
    connected: bool,
    repositories: Vec<ResolvedIssuesRepo>,
}

fn resolved_count(value: &serde_json::Value) -> Option<u64> {
    if value
        .get("incomplete_results")
        .and_then(serde_json::Value::as_bool)
        == Some(true)
    {
        return None;
    }
    value.get("total_count").and_then(serde_json::Value::as_u64)
}

fn unique_github_repos(repos: Vec<(String, String)>) -> Vec<(String, String)> {
    let mut seen = std::collections::HashSet::new();
    repos
        .into_iter()
        .filter(|(owner, repo)| {
            seen.insert((owner.to_ascii_lowercase(), repo.to_ascii_lowercase()))
        })
        .collect()
}

#[tauri::command]
pub async fn github_resolved_issues_count(
    state: State<'_, AppState>,
    paths: Vec<String>,
    refresh: Option<bool>,
) -> Result<ResolvedIssuesReport, ErroApp> {
    let root = active_project_path(&state)
        .ok_or_else(|| ErroApp::new("github", "Nenhum projeto aberto."))?;
    let Some((token, _)) = resolve_token_and_key(Some(&root)) else {
        return Ok(ResolvedIssuesReport {
            connected: false,
            repositories: vec![],
        });
    };
    let project = bloquear(&state.project)?
        .clone()
        .ok_or_else(|| ErroApp::new("github", "Nenhum projeto aberto."))?;
    let dirs = paths
        .iter()
        .filter_map(|path| resolve_repo_dir(&state, Some(path)).ok())
        .filter_map(|path| path.canonicalize().ok())
        .filter(|path| project.contains(path))
        .collect::<Vec<_>>();
    let repos = tauri::async_runtime::spawn_blocking(move || {
        unique_github_repos(
            dirs.iter()
                .filter_map(|dir| detect_project_github_repo(dir).ok())
                .collect(),
        )
    })
    .await
    .map_err(ErroApp::interno)?;
    type Cache = std::collections::HashMap<String, (std::time::Instant, u64)>;
    static CACHE: std::sync::OnceLock<std::sync::Mutex<Cache>> = std::sync::OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    let client = http_client()?;
    let mut repositories = Vec::new();
    for (owner, repo) in repos {
        let key = format!(
            "{root}:{}:{}",
            fnv1a_64(token.as_bytes()),
            format!("{owner}/{repo}").to_ascii_lowercase()
        );
        let cached = if refresh.unwrap_or(false) {
            None
        } else {
            cache.lock().ok().and_then(|c| {
                c.get(&key)
                    .filter(|(at, _)| at.elapsed() < std::time::Duration::from_secs(300))
                    .map(|(_, n)| *n)
            })
        };
        let result = if let Some(count) = cached {
            Ok(count)
        } else {
            let query = format!("repo:{owner}/{repo} is:issue is:closed reason:completed");
            match client
                .get("https://api.github.com/search/issues")
                .header("Accept", "application/vnd.github+json")
                .bearer_auth(&token)
                .query(&[("q", query.as_str()), ("per_page", "1")])
                .send()
                .await
            {
                Ok(response) if response.status().is_success() => {
                    match response.json::<serde_json::Value>().await {
                        Ok(value) => resolved_count(&value)
                            .ok_or_else(|| "Resposta inválida do GitHub.".to_string()),
                        Err(_) => Err("Resposta inválida do GitHub.".to_string()),
                    }
                }
                Ok(response) => Err(format!("GitHub HTTP {}.", response.status())),
                Err(_) => Err("Não foi possível conectar ao GitHub.".to_string()),
            }
        };
        if let Ok(count) = result {
            if let Ok(mut cache) = cache.lock() {
                cache.insert(key, (std::time::Instant::now(), count));
            }
            repositories.push(ResolvedIssuesRepo {
                owner,
                repo,
                count: Some(count),
                error: None,
            });
        } else {
            repositories.push(ResolvedIssuesRepo {
                owner,
                repo,
                count: None,
                error: result.err(),
            });
        }
    }
    Ok(ResolvedIssuesReport {
        connected: true,
        repositories,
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
    let resolved = resolve_token_and_key_checked(effective_path.as_deref()).map_err(|_| {
        ErroApp::new(
            "github.storage",
            "Não foi possível ler as credenciais locais do GitHub.",
        )
    })?;
    let Some((token, token_key)) = resolved else {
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
                        persist_github_credentials(
                            effective_for_save,
                            &new_token,
                            next_refresh.as_deref().or(Some(rt.as_str())),
                            &user,
                        )?;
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
        Err(error @ (FetchUserError::Offline(_) | FetchUserError::Transient(_))) => {
            let (kind, msg) = match error {
                FetchUserError::Offline(msg) => ("offline", msg),
                FetchUserError::Transient(msg) => ("unavailable", msg),
                FetchUserError::Unauthorized => unreachable!(),
            };
            // Falhas transitórias preservam a conta em cache até uma nova verificação.
            let cached = read_cached_account(&token_key);
            Ok(GitHubAppStatusDto {
                connected: true,
                login: cached.as_ref().map(|c| c.login.clone()),
                name: cached.as_ref().and_then(|c| c.name.clone()),
                avatar_url: cached.and_then(|c| c.avatar_url),
                client_id,
                error_kind: Some(kind.to_owned()),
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
                    created_at: pr.created_at,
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
                    head_sha: run.head_sha,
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
/// Trava os testes que mudam `AGORK_SECRETS_PATH`: a variável é global do processo.
pub(crate) static SEGREDOS_DE_TESTE: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conta_gh_do_projeto_tem_prioridade_e_fallback() {
        let selected = resolve_selected_gh_token(
            Some("conta-projeto".into()),
            |account| (account == "conta-projeto").then(|| "gh-sintetico".into()),
            || panic!("fallback não deve ser consultado"),
        );
        assert_eq!(selected.as_deref(), Some("gh-sintetico"));
        let fallback = resolve_selected_gh_token(
            Some("conta-indisponivel".into()),
            |_| None,
            || Some("app-sintetico".into()),
        );
        assert_eq!(fallback.as_deref(), Some("app-sintetico"));
        assert_ne!(
            gh_account_key_for_project(Some("/projeto-a")),
            gh_account_key_for_project(Some("/projeto-b"))
        );
        assert_eq!(
            gh_account_key_for_project(Some("/projeto-a/")),
            gh_account_key_for_project(Some("/projeto-a"))
        );
    }

    #[test]
    fn resolved_issues_count_and_repositories_are_validated() {
        assert_eq!(
            resolved_count(&serde_json::json!({"total_count": 1234, "items": []})),
            Some(1234)
        );
        assert_eq!(
            resolved_count(&serde_json::json!({"message": "rate limited"})),
            None
        );
        let repos = unique_github_repos(vec![
            ("Org".into(), "Repo".into()),
            ("org".into(), "repo".into()),
            ("org".into(), "other".into()),
        ]);
        assert_eq!(repos.len(), 2);
    }

    #[test]
    fn pull_request_only_allows_project_github_remotes() {
        assert_eq!(
            trusted_github_slug("git@github.com:Org/Repo.git"),
            Some(("Org".into(), "Repo".into()))
        );
        assert_eq!(
            trusted_github_slug("https://github.com/Org/Repo.git"),
            Some(("Org".into(), "Repo".into()))
        );
        assert!(trusted_github_slug("https://github.com.evil.test/Org/Repo").is_none());
        assert!(trusted_github_slug("https://gitlab.com/Org/Repo").is_none());
        let remotes = vec![("Org".into(), "Repo".into())];
        assert!(allowed_pull_repo("org", "repo", &remotes));
        assert!(!allowed_pull_repo("org", "other", &remotes));
        assert!(!allowed_pull_repo("other", "repo", &remotes));
        assert_eq!(
            remote_pull_host("git@enterprise.example:org/repo.git"),
            Some("enterprise.example".into())
        );
        assert!(remote_pull_host("https://gitlab.com/org/repo.git").is_none());
    }

    #[test]
    fn pull_request_response_reads_all_states_and_creation_time() {
        for (state, draft, merged) in [
            ("open", false, None),
            ("open", true, None),
            ("closed", false, Some("2026-01-02T00:00:00Z")),
            ("closed", false, None),
        ] {
            let value = serde_json::json!({
                "number": 134, "title": "Fix", "state": state, "html_url": "https://github.com/o/r/pull/134",
                "created_at": "2026-01-01T00:00:00Z", "draft": draft, "merged_at": merged,
                "head": {"ref": "fix"}, "base": {"ref": "main"}
            });
            let pr: GhPullResponse = serde_json::from_value(value).unwrap();
            assert_eq!(pr.state, state);
            assert_eq!(pr.draft, Some(draft));
            assert_eq!(pr.merged_at.as_deref(), merged);
            assert!(pr.created_at.is_some());
        }
    }

    #[test]
    fn status_do_usuario_diferencia_token_invalido_e_servico_indisponivel() {
        assert!(erro_status_usuario(reqwest::StatusCode::OK).is_none());
        assert!(matches!(
            erro_status_usuario(reqwest::StatusCode::UNAUTHORIZED),
            Some(FetchUserError::Unauthorized)
        ));
        for status in [
            reqwest::StatusCode::FORBIDDEN,
            reqwest::StatusCode::INTERNAL_SERVER_ERROR,
        ] {
            assert!(matches!(
                erro_status_usuario(status),
                Some(FetchUserError::Transient(_))
            ));
        }
    }

    #[test]
    fn github_token_persists_with_global_fallback_and_cached_meta() {
        let _segredos = crate::github::SEGREDOS_DE_TESTE
            .lock()
            .unwrap_or_else(|e| e.into_inner());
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

    #[test]
    fn credenciais_github_reabrem_em_outro_processo() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("secrets.enc");
        for stage in ["gravar", "reabrir", "corrompido"] {
            if stage == "corrompido" {
                std::fs::write(&path, "arquivo inválido").unwrap();
            }
            let status = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--ignored",
                    "--exact",
                    "github::tests::credenciais_github_auxiliar",
                ])
                .env("AGORK_SECRETS_PATH", &path)
                .env("AGORK_GITHUB_TEST_STAGE", stage)
                .status()
                .unwrap();
            assert!(status.success());
        }
    }

    #[test]
    #[ignore = "executado em processo isolado pelo teste de persistência"]
    fn credenciais_github_auxiliar() {
        let Ok(stage) = std::env::var("AGORK_GITHUB_TEST_STAGE") else {
            return;
        };
        let source = token_key_for_project(Some("rascunho"));
        let target = token_key_for_project(Some("projeto"));
        if stage == "gravar" {
            let user = GhUserResponse {
                login: "conta-sintetica".into(),
                name: None,
                avatar_url: None,
            };
            persist_github_credentials(
                Some("rascunho"),
                "token-sintetico",
                Some("refresh-sintetico"),
                &user,
            )
            .unwrap();
            assert!(copy_github_credentials(&source, &target).unwrap());
            assert!(!copy_github_credentials(&source, &target).unwrap());
            clear_github_credentials_for_key(&source).unwrap();
        } else if stage == "reabrir" {
            assert_eq!(get_api_key(&target).unwrap(), "token-sintetico");
            assert_eq!(
                get_api_key(&refresh_key(&target)).unwrap(),
                "refresh-sintetico"
            );
            assert_eq!(
                read_cached_account(&target).unwrap().login,
                "conta-sintetica"
            );
            assert_eq!(get_api_key(SECRET_TOKEN_KEY).unwrap(), "token-sintetico");
            assert!(matches!(get_api_key(&source), Err(SecretError::NotFound)));
        } else {
            assert!(resolve_token_and_key_checked(Some("projeto")).is_err());
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PullCheckItem {
    name: String,
    state: String,
    url: Option<String>,
    duration_ms: Option<i64>,
    reason: Option<String>,
    job_id: Option<u64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PullChecks {
    head_sha: String,
    open: bool,
    access: bool,
    total: usize,
    passed: usize,
    failed: usize,
    pending: usize,
    not_run: usize,
    items: Vec<PullCheckItem>,
}

#[derive(Deserialize)]
struct GhChecksPage {
    check_runs: Vec<GhCheckRun>,
}
#[derive(Deserialize)]
struct GhCheckRun {
    name: String,
    status: String,
    conclusion: Option<String>,
    details_url: Option<String>,
    started_at: Option<String>,
    completed_at: Option<String>,
}
#[derive(Deserialize)]
struct GhStatusesPage {
    statuses: Vec<GhCommitStatus>,
}
#[derive(Deserialize)]
struct GhCommitStatus {
    context: String,
    state: String,
    target_url: Option<String>,
    description: Option<String>,
}

fn has_next_page(link: Option<&str>) -> bool {
    link.is_some_and(|h| h.contains("rel=\"next\""))
}

fn check_state(status: &str, conclusion: Option<&str>) -> &'static str {
    if status != "completed" {
        return "pending";
    }
    match conclusion {
        Some("success") => "passed",
        Some("failure" | "timed_out" | "error") => "failed",
        Some(
            "skipped" | "cancelled" | "neutral" | "stale" | "startup_failure" | "action_required",
        ) => "notRun",
        _ => "notRun",
    }
}

fn actions_job_id(url: &str) -> Option<u64> {
    let parsed = reqwest::Url::parse(url).ok()?;
    if parsed.scheme() != "https" || parsed.host_str()? != "github.com" {
        return None;
    }
    let parts: Vec<_> = parsed.path_segments()?.collect();
    if parts.len() == 7 && parts[2] == "actions" && parts[3] == "runs" && parts[5] == "job" {
        parts[6].parse().ok()
    } else {
        None
    }
}

fn convert_check(check: GhCheckRun) -> PullCheckItem {
    let duration_ms = check
        .started_at
        .as_deref()
        .and_then(|a| chrono::DateTime::parse_from_rfc3339(a).ok())
        .zip(
            check
                .completed_at
                .as_deref()
                .and_then(|a| chrono::DateTime::parse_from_rfc3339(a).ok()),
        )
        .map(|(a, b)| (b - a).num_milliseconds().max(0));
    let job_id = check.details_url.as_deref().and_then(actions_job_id);
    PullCheckItem {
        name: check.name,
        state: check_state(&check.status, check.conclusion.as_deref()).into(),
        url: check.details_url,
        duration_ms,
        reason: check.conclusion,
        job_id,
    }
}

fn convert_status(status: GhCommitStatus) -> PullCheckItem {
    let state = match status.state.as_str() {
        "success" => "passed",
        "failure" | "error" => "failed",
        _ => "pending",
    };
    PullCheckItem {
        name: status.context,
        state: state.into(),
        url: status.target_url,
        duration_ms: None,
        reason: status.description,
        job_id: None,
    }
}

fn summarize_checks(
    head_sha: String,
    open: bool,
    access: bool,
    items: Vec<PullCheckItem>,
) -> PullChecks {
    let count = |state: &str| items.iter().filter(|i| i.state == state).count();
    PullChecks {
        head_sha,
        open,
        access,
        total: items.len(),
        passed: count("passed"),
        failed: count("failed"),
        pending: count("pending"),
        not_run: count("notRun"),
        items,
    }
}

#[tauri::command]
pub async fn github_pull_request_checks(
    state: State<'_, AppState>,
    owner: String,
    repo: String,
    number: u64,
) -> Result<PullChecks, ErroApp> {
    if number == 0 {
        return Err(ErroApp::interno("Número de PR inválido."));
    }
    let token = authorized_pull_token(&state, &owner, &repo).await?;
    let client = http_client()?;
    let base = format!("https://api.github.com/repos/{owner}/{repo}");
    let pr = client
        .get(format!("{base}/pulls/{number}"))
        .bearer_auth(&token)
        .send()
        .await
        .map_err(ErroApp::interno)?
        .error_for_status()
        .map_err(ErroApp::interno)?
        .json::<GhPullResponse>()
        .await
        .map_err(ErroApp::interno)?;
    let open = pr.state == "open";
    let sha = pr
        .head
        .sha
        .ok_or_else(|| ErroApp::interno("PR sem SHA de origem."))?;
    if !matches!(sha.len(), 40 | 64) || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(ErroApp::interno("SHA inválido."));
    }
    let mut items = Vec::new();
    for source in ["check-runs", "status"] {
        for page in 1..=100 {
            let response = client
                .get(format!(
                    "{base}/commits/{sha}/{source}?per_page=100&page={page}"
                ))
                .header("Accept", "application/vnd.github+json")
                .bearer_auth(&token)
                .send()
                .await
                .map_err(ErroApp::interno)?;
            if response.status() == reqwest::StatusCode::FORBIDDEN {
                return Ok(summarize_checks(sha, open, false, Vec::new()));
            }
            let response = response.error_for_status().map_err(ErroApp::interno)?;
            let next = has_next_page(
                response
                    .headers()
                    .get(reqwest::header::LINK)
                    .and_then(|h| h.to_str().ok()),
            );
            if source == "check-runs" {
                let data = response
                    .json::<GhChecksPage>()
                    .await
                    .map_err(ErroApp::interno)?;
                items.extend(data.check_runs.into_iter().map(convert_check));
            } else {
                let data = response
                    .json::<GhStatusesPage>()
                    .await
                    .map_err(ErroApp::interno)?;
                items.extend(data.statuses.into_iter().map(convert_status));
            }
            if !next {
                break;
            }
            if page == 100 {
                return Err(ErroApp::interno("Limite de páginas do CI excedido."));
            }
        }
    }
    Ok(summarize_checks(sha, open, true, items))
}

#[tauri::command]
pub async fn github_pull_check_log(
    state: State<'_, AppState>,
    owner: String,
    repo: String,
    job_id: u64,
) -> Result<String, ErroApp> {
    if job_id == 0 {
        return Err(ErroApp::interno("Job inválido."));
    }
    let token = authorized_pull_token(&state, &owner, &repo).await?;
    let mut response = http_client()?
        .get(format!(
            "https://api.github.com/repos/{owner}/{repo}/actions/jobs/{job_id}/logs"
        ))
        .bearer_auth(token)
        .send()
        .await
        .map_err(ErroApp::interno)?
        .error_for_status()
        .map_err(ErroApp::interno)?;
    let mut tail = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(ErroApp::interno)? {
        tail.extend_from_slice(&chunk);
        if tail.len() > 24000 {
            tail.drain(..tail.len() - 24000);
        }
    }
    let text = String::from_utf8_lossy(&tail);
    Ok(agork_adapters::tool_sanitize::redact_common_secrets(&text)
        .chars()
        .rev()
        .take(6000)
        .collect::<String>()
        .chars()
        .rev()
        .collect())
}

#[cfg(test)]
mod pull_checks_tests {
    use super::*;

    #[test]
    fn checks_and_statuses_are_classified_without_marking_skips_as_failures() {
        let checks: GhChecksPage = serde_json::from_value(serde_json::json!({
            "check_runs": [
                {"name":"lint","status":"completed","conclusion":"success","started_at":"2026-01-01T00:00:00Z","completed_at":"2026-01-01T00:00:02Z"},
                {"name":"test","status":"completed","conclusion":"failure"},
                {"name":"build","status":"in_progress"},
                {"name":"skip","status":"completed","conclusion":"skipped"},
                {"name":"cancel","status":"completed","conclusion":"cancelled"},
                {"name":"runner","status":"completed","conclusion":"startup_failure"}
            ]
        })).unwrap();
        let mut items: Vec<_> = checks.check_runs.into_iter().map(convert_check).collect();
        assert_eq!(items[0].duration_ms, Some(2000));
        let statuses: GhStatusesPage = serde_json::from_value(serde_json::json!({
            "statuses":[{"context":"external","state":"error"},{"context":"other","state":"pending"}]
        })).unwrap();
        items.extend(statuses.statuses.into_iter().map(convert_status));
        let summary = summarize_checks("abc".into(), true, true, items);
        assert_eq!(
            (
                summary.total,
                summary.passed,
                summary.failed,
                summary.pending,
                summary.not_run
            ),
            (8, 1, 2, 2, 3)
        );
    }

    #[test]
    fn pagination_and_access_and_job_urls() {
        assert!(has_next_page(Some("<https://api.github.com/x?page=2>; rel=\"next\", <https://api.github.com/x?page=3>; rel=\"last\"")));
        assert!(!has_next_page(Some(
            "<https://api.github.com/x?page=1>; rel=\"prev\""
        )));
        assert!(!has_next_page(None));
        let denied = summarize_checks("abc".into(), true, false, Vec::new());
        assert!(!denied.access);
        assert_eq!(denied.failed, 0);
        assert_eq!(
            actions_job_id("https://github.com/org/repo/actions/runs/123/job/456"),
            Some(456)
        );
        assert_eq!(
            actions_job_id("https://evil.example/org/repo/actions/runs/123/job/456"),
            None
        );
        assert_eq!(
            actions_job_id("http://github.com/org/repo/actions/runs/123/job/456"),
            None
        );
    }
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
