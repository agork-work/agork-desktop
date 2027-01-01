//! Marketplace de skills: consulta `skills.sh` e `clawhub.ai`, enriquece estrelas do
//! GitHub com cache em memória e instala skills selecionadas em `~/.agork/skills/`.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::commands::SkillFileDto;
use crate::erro::ErroApp;

const USER_AGENT: &str = "agork-desktop/1.0";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarketplaceSkillDto {
    pub id: String,
    pub registry: String,
    pub name: String,
    pub slug: String,
    pub description: String,
    pub developer: String,
    pub repo: Option<String>,
    pub installs: u64,
    pub github_stars: Option<u64>,
    pub url: String,
    pub official: bool,
}

static GITHUB_STARS_CACHE: OnceLock<Mutex<HashMap<String, Option<u64>>>> = OnceLock::new();

fn stars_cache() -> &'static Mutex<HashMap<String, Option<u64>>> {
    GITHUB_STARS_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn http_client() -> Result<reqwest::Client, ErroApp> {
    reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(Duration::from_secs(12))
        .build()
        .map_err(|err| ErroApp::new("marketplace.http_client", err.to_string()))
}

// ---------- skills.sh DTOs ----------

#[derive(Debug, Deserialize)]
struct SkillsShListResponse {
    #[serde(default)]
    skills: Vec<SkillsShItem>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SkillsShItem {
    #[serde(default)]
    source: String,
    #[serde(default)]
    skill_id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    installs: u64,
    #[serde(default)]
    is_official: bool,
}

// ---------- clawhub.ai DTOs ----------

#[derive(Debug, Deserialize)]
struct ClawHubListResponse {
    #[serde(default)]
    items: Vec<ClawHubListItem>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClawHubListItem {
    #[serde(default)]
    owner_handle: String,
    #[serde(default)]
    slug: String,
    #[serde(default)]
    display_name: String,
    #[serde(default)]
    summary: Option<String>,
    #[serde(default)]
    stats: ClawHubStats,
}

#[derive(Debug, Default, Deserialize)]
struct ClawHubStats {
    #[serde(default)]
    downloads: u64,
    #[serde(default)]
    installs: u64,
    #[serde(default)]
    stars: u64,
}

#[derive(Debug, Deserialize)]
struct ClawHubSearchResponse {
    #[serde(default)]
    results: Vec<ClawHubSearchResult>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClawHubSearchResult {
    #[serde(default)]
    display_name: String,
    #[serde(default)]
    downloads: u64,
    #[serde(default)]
    canonical_url: Option<String>,
    #[serde(default)]
    install: Option<ClawHubInstallRef>,
    #[serde(default)]
    native: Option<ClawHubNative>,
}

#[derive(Debug, Deserialize)]
struct ClawHubInstallRef {
    #[serde(default)]
    reference: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClawHubNative {
    #[serde(default)]
    owner_handle: String,
    #[serde(default)]
    skill: Option<ClawHubNativeSkill>,
}

#[derive(Debug, Deserialize)]
struct ClawHubNativeSkill {
    #[serde(default)]
    slug: String,
    #[serde(default)]
    summary: Option<String>,
    #[serde(default)]
    stats: Option<ClawHubStats>,
}

#[derive(Debug, Deserialize)]
struct GitHubRepoInfo {
    stargazers_count: Option<u64>,
}

async fn fetch_github_stars(client: &reqwest::Client, repo: &str) -> Option<u64> {
    if repo.is_empty() || !repo.contains('/') {
        return None;
    }
    if let Ok(cache) = stars_cache().lock() {
        if let Some(cached) = cache.get(repo) {
            return *cached;
        }
    }
    let url = format!("https://api.github.com/repos/{repo}");
    let stars = match client
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
    {
        Ok(resp) if resp.status().is_success() => resp
            .json::<GitHubRepoInfo>()
            .await
            .ok()
            .and_then(|info| info.stargazers_count),
        _ => None,
    };
    if stars.is_some() {
        if let Ok(mut cache) = stars_cache().lock() {
            cache.insert(repo.to_string(), stars);
        }
    }
    stars
}

async fn fetch_skills_sh(
    client: &reqwest::Client,
    query: Option<&str>,
    limit: usize,
) -> Result<Vec<MarketplaceSkillDto>, ()> {
    let resp = match query {
        Some(q) if !q.trim().is_empty() => {
            client
                .get("https://skills.sh/api/search")
                .query(&[("q", q.trim()), ("limit", &limit.to_string())])
                .send()
                .await
        }
        _ => {
            client
                .get("https://skills.sh/api/skills/all-time/0")
                .send()
                .await
        }
    };

    let Ok(resp) = resp else {
        return Err(());
    };
    if !resp.status().is_success() {
        return Err(());
    }
    let Ok(parsed) = resp.json::<SkillsShListResponse>().await else {
        return Err(());
    };

    let mut out = Vec::new();
    for item in parsed.skills.into_iter().take(limit) {
        let slug = if item.skill_id.is_empty() {
            item.name.clone()
        } else {
            item.skill_id.clone()
        };
        if slug.is_empty() {
            continue;
        }
        let developer = item
            .source
            .split('/')
            .next()
            .unwrap_or("community")
            .to_string();
        let stars = None;
        let url = if item.source.is_empty() {
            format!("https://skills.sh/{slug}")
        } else {
            format!("https://skills.sh/{}/{}", item.source, slug)
        };
        out.push(MarketplaceSkillDto {
            id: format!("skills.sh:{}:{}", item.source, slug),
            registry: "skills.sh".to_string(),
            name: if item.name.is_empty() {
                slug.clone()
            } else {
                item.name
            },
            slug,
            description: format!("Skill do repositório {} no skills.sh.", item.source),
            developer,
            repo: if item.source.is_empty() {
                None
            } else {
                Some(item.source)
            },
            installs: item.installs,
            github_stars: stars,
            url,
            official: item.is_official,
        });
    }
    // As estrelas são enriquecimento opcional; consulte os repositórios em paralelo.
    let mut tasks = HashMap::new();
    for item in &out {
        if let Some(repo) = &item.repo {
            tasks.entry(repo.clone()).or_insert_with(|| {
                let client = client.clone();
                let repo = repo.clone();
                tauri::async_runtime::spawn(async move { fetch_github_stars(&client, &repo).await })
            });
        }
    }
    let mut stars = HashMap::new();
    for (repo, task) in tasks {
        stars.insert(repo, task.await.unwrap_or_default());
    }
    for item in &mut out {
        item.github_stars = item
            .repo
            .as_ref()
            .and_then(|repo| stars.get(repo).copied().flatten());
    }
    Ok(out)
}

async fn fetch_clawhub(
    client: &reqwest::Client,
    query: Option<&str>,
    limit: usize,
) -> Result<Vec<MarketplaceSkillDto>, ()> {
    match query {
        Some(q) if !q.trim().is_empty() => {
            let Ok(resp) = client
                .get("https://clawhub.ai/api/v1/search")
                .query(&[("q", q.trim()), ("limit", &limit.to_string())])
                .send()
                .await
            else {
                return Err(());
            };
            if !resp.status().is_success() {
                return Err(());
            }
            let Ok(parsed) = resp.json::<ClawHubSearchResponse>().await else {
                return Err(());
            };
            Ok(parsed
                .results
                .into_iter()
                .take(limit)
                .filter_map(|item| {
                    let native_owner = item
                        .native
                        .as_ref()
                        .map(|n| n.owner_handle.clone())
                        .unwrap_or_default();
                    let native_slug = item
                        .native
                        .as_ref()
                        .and_then(|n| n.skill.as_ref())
                        .map(|s| s.slug.clone())
                        .unwrap_or_default();
                    let ref_str = item
                        .install
                        .as_ref()
                        .map(|i| i.reference.as_str())
                        .unwrap_or("");
                    let mut ref_parts = ref_str.splitn(2, '/');
                    let ref_owner = ref_parts.next().unwrap_or("").to_string();
                    let ref_slug = ref_parts.next().unwrap_or("").to_string();

                    let developer = if !native_owner.is_empty() {
                        native_owner
                    } else {
                        ref_owner
                    };
                    let slug = if !native_slug.is_empty() {
                        native_slug
                    } else {
                        ref_slug
                    };
                    if slug.is_empty() || developer.is_empty() {
                        return None;
                    }
                    let summary = item
                        .native
                        .as_ref()
                        .and_then(|n| n.skill.as_ref())
                        .and_then(|s| s.summary.clone())
                        .unwrap_or_default();
                    let stats = item
                        .native
                        .as_ref()
                        .and_then(|n| n.skill.as_ref())
                        .and_then(|s| s.stats.as_ref());
                    let installs = stats
                        .map(|s| s.installs.max(s.downloads))
                        .unwrap_or(item.downloads);
                    let stars = stats.map(|s| s.stars);
                    let url = item
                        .canonical_url
                        .map(|u| {
                            if u.starts_with("http") {
                                u
                            } else {
                                format!("https://clawhub.ai{u}")
                            }
                        })
                        .unwrap_or_else(|| format!("https://clawhub.ai/{developer}/skills/{slug}"));
                    Some(MarketplaceSkillDto {
                        id: format!("clawhub.ai:{developer}/{slug}"),
                        registry: "clawhub.ai".to_string(),
                        name: if item.display_name.is_empty() {
                            slug.clone()
                        } else {
                            item.display_name
                        },
                        slug,
                        description: summary,
                        developer,
                        repo: None,
                        installs,
                        github_stars: stars,
                        url,
                        official: false,
                    })
                })
                .collect())
        }
        _ => {
            let Ok(resp) = client
                .get("https://clawhub.ai/api/v1/skills")
                .query(&[("sort", "trending"), ("limit", &limit.to_string())])
                .send()
                .await
            else {
                return Err(());
            };
            if !resp.status().is_success() {
                return Err(());
            }
            let Ok(parsed) = resp.json::<ClawHubListResponse>().await else {
                return Err(());
            };
            Ok(parsed
                .items
                .into_iter()
                .take(limit)
                .filter_map(|item| {
                    if item.slug.is_empty() || item.owner_handle.is_empty() {
                        return None;
                    }
                    let installs = item.stats.installs.max(item.stats.downloads);
                    let url = format!(
                        "https://clawhub.ai/{}/skills/{}",
                        item.owner_handle, item.slug
                    );
                    Some(MarketplaceSkillDto {
                        id: format!("clawhub.ai:{}/{}", item.owner_handle, item.slug),
                        registry: "clawhub.ai".to_string(),
                        name: if item.display_name.is_empty() {
                            item.slug.clone()
                        } else {
                            item.display_name
                        },
                        slug: item.slug,
                        description: item.summary.unwrap_or_default(),
                        developer: item.owner_handle,
                        repo: None,
                        installs,
                        github_stars: Some(item.stats.stars),
                        url,
                        official: false,
                    })
                })
                .collect())
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MarketplaceReport {
    items: Vec<MarketplaceSkillDto>,
    failed_sources: Vec<String>,
}

fn marketplace_report(
    sources: Vec<(&str, Result<Vec<MarketplaceSkillDto>, ()>)>,
    limit: Option<usize>,
) -> MarketplaceReport {
    let mut items = Vec::new();
    let mut failed_sources = Vec::new();
    for (source, result) in sources {
        match result {
            Ok(found) => items.extend(found),
            Err(()) => failed_sources.push(source.to_string()),
        }
    }
    items.sort_by_key(|item| std::cmp::Reverse(item.installs));
    if let Some(limit) = limit {
        items.truncate(limit);
    }
    MarketplaceReport {
        items,
        failed_sources,
    }
}

#[tauri::command]
pub async fn list_marketplace_skills(
    source: Option<String>,
    query: Option<String>,
) -> Result<MarketplaceReport, ErroApp> {
    let client = http_client()?;
    let source_filter = source.as_deref().unwrap_or("all");
    let query = query
        .as_deref()
        .map(str::trim)
        .filter(|q| !q.is_empty())
        .map(str::to_owned);
    let limit = if query.is_some() { 15 } else { 10 };
    let sources = match source_filter {
        "skills.sh" => vec![(
            "skills.sh",
            fetch_skills_sh(&client, query.as_deref(), limit).await,
        )],
        "clawhub.ai" => vec![(
            "clawhub.ai",
            fetch_clawhub(&client, query.as_deref(), limit).await,
        )],
        _ => {
            let c1 = client.clone();
            let q1 = query.clone();
            let sh = tauri::async_runtime::spawn(async move {
                fetch_skills_sh(&c1, q1.as_deref(), limit).await
            });
            let c2 = client.clone();
            let q2 = query.clone();
            let ch = tauri::async_runtime::spawn(async move {
                fetch_clawhub(&c2, q2.as_deref(), limit).await
            });
            vec![
                ("skills.sh", sh.await.unwrap_or(Err(()))),
                ("clawhub.ai", ch.await.unwrap_or(Err(()))),
            ]
        }
    };
    Ok(marketplace_report(sources, query.is_none().then_some(10)))
}

#[tauri::command]
pub async fn install_marketplace_skill(
    registry: String,
    slug: String,
    developer: String,
    repo: Option<String>,
) -> Result<SkillFileDto, ErroApp> {
    match registry.as_str() {
        "clawhub.ai" => install_from_clawhub(&slug, &developer).await,
        "skills.sh" => {
            let repo_slug = repo.ok_or_else(|| {
                ErroApp::new(
                    "marketplace.missing_repo",
                    "repositório GitHub ausente para instalar skill do skills.sh",
                )
            })?;
            tauri::async_runtime::spawn_blocking(move || install_from_skills_sh(&repo_slug, &slug))
                .await
                .map_err(|err| ErroApp::new("marketplace.task_failed", err.to_string()))?
        }
        other => Err(ErroApp::new(
            "marketplace.unsupported_registry",
            format!("registry não suportado: {other}"),
        )),
    }
}

async fn install_from_clawhub(slug: &str, developer: &str) -> Result<SkillFileDto, ErroApp> {
    let client = http_client()?;
    let url = format!("https://clawhub.ai/api/v1/skills/{slug}/file");
    let resp = client
        .get(&url)
        .query(&[("path", "SKILL.md"), ("owner", developer)])
        .send()
        .await
        .map_err(|err| ErroApp::new("marketplace.download_failed", err.to_string()))?;

    if !resp.status().is_success() {
        return Err(ErroApp::new(
            "marketplace.download_failed",
            format!(
                "falha ao baixar SKILL.md do clawhub.ai (HTTP {})",
                resp.status()
            ),
        ));
    }
    let content = resp
        .text()
        .await
        .map_err(|err| ErroApp::new("marketplace.download_failed", err.to_string()))?;

    crate::commands::import_skill_content(content)
}

fn install_from_skills_sh(repo: &str, slug: &str) -> Result<SkillFileDto, ErroApp> {
    let repo = repo.trim();
    if repo.is_empty() || repo.starts_with('-') || !repo.contains('/') {
        return Err(ErroApp::new(
            "marketplace.invalid_repo",
            format!("repositório inválido: {repo}"),
        ));
    }
    let repo_url = format!("https://github.com/{repo}.git");
    let temp_dir = std::env::temp_dir().join(format!("agork-mp-{}", Uuid::new_v4()));
    let output = Command::new("git")
        .env("GIT_TERMINAL_PROMPT", "0")
        .args(["clone", "--depth", "1", &repo_url])
        .arg(&temp_dir)
        .output()
        .map_err(|err| ErroApp::new("marketplace.git_failed", err.to_string()))?;

    if !output.status.success() {
        let _ = fs::remove_dir_all(&temp_dir);
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(ErroApp::new(
            "marketplace.git_failed",
            format!("git clone falhou: {stderr}"),
        ));
    }

    let candidates = find_skill_dirs_recursive(&temp_dir, 5);
    let slug_lower = slug.to_lowercase();
    let slug_norm = normalize_skill_key(slug);
    let mut parsed_candidates = Vec::new();
    for dir in candidates {
        let skill_md_path = dir.join("SKILL.md");
        if let Ok(content) = fs::read_to_string(&skill_md_path) {
            if let Ok(parsed) = agork_core::skills::parse_skill_md(&content) {
                parsed_candidates.push((dir, parsed));
            }
        }
    }

    let matched = parsed_candidates
        .iter()
        .find(|(dir, parsed)| {
            let name_lower = parsed.name.to_lowercase();
            let dir_name = dir
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default()
                .to_lowercase();
            name_lower == slug_lower
                || normalize_skill_key(&parsed.name) == slug_norm
                || (dir != &temp_dir
                    && (dir_name == slug_lower || normalize_skill_key(&dir_name) == slug_norm))
        })
        .or_else(|| {
            if parsed_candidates.len() == 1 {
                parsed_candidates.first()
            } else {
                None
            }
        });

    let Some((skill_dir, parsed)) = matched else {
        let _ = fs::remove_dir_all(&temp_dir);
        return Err(ErroApp::new(
            "marketplace.skill_not_found",
            format!("skill `{slug}` não encontrada no repositório `{repo}`"),
        ));
    };

    let skills_root = crate::commands::pasta_skills_global_pub()?;
    fs::create_dir_all(&skills_root)
        .map_err(|err| ErroApp::new("marketplace.io", err.to_string()))?;

    let folder_name = if skill_dir == &temp_dir {
        slug.to_string()
    } else {
        skill_dir
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(slug)
            .to_string()
    };
    let dest = skills_root.join(&folder_name);
    if dest.exists() {
        let _ = fs::remove_dir_all(&temp_dir);
        return Err(ErroApp::new(
            "skill.already_exists",
            format!("a skill `{folder_name}` já existe"),
        )
        .param("name", &folder_name));
    }

    copy_dir_recursive(skill_dir, &dest)
        .map_err(|err| ErroApp::new("marketplace.copy_failed", err.to_string()))?;
    let _ = fs::remove_dir_all(&temp_dir);

    Ok(SkillFileDto {
        name: parsed.name.clone(),
        description: parsed.description.clone(),
        path: format!("@skills/{folder_name}/SKILL.md"),
    })
}

fn normalize_skill_key(value: &str) -> String {
    value
        .trim()
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .split('-')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

fn find_skill_dirs_recursive(root: &Path, max_depth: usize) -> Vec<PathBuf> {
    let mut found = Vec::new();
    collect_skill_dirs(root, max_depth, &mut found);
    found
}

fn collect_skill_dirs(dir: &Path, depth_left: usize, out: &mut Vec<PathBuf>) {
    if dir.join("SKILL.md").is_file() {
        out.push(dir.to_path_buf());
    }
    if depth_left == 0 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut subdirs: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.is_dir()
                && !matches!(
                    p.file_name().and_then(|n| n.to_str()),
                    Some(".git" | "node_modules" | "target" | "dist" | "build")
                )
        })
        .collect();
    subdirs.sort();
    for sub in subdirs {
        collect_skill_dirs(&sub, depth_left - 1, out);
    }
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let name = entry.file_name();
        if matches!(name.to_str(), Some(".git" | "node_modules")) {
            continue;
        }
        let file_type = entry.file_type()?;
        let target: PathBuf = dst.join(&name);
        if file_type.is_dir() {
            copy_dir_recursive(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn falha_parcial_identifica_fonte_sem_confundir_busca_vazia() {
        let report = marketplace_report(
            vec![("skills.sh", Ok(vec![])), ("clawhub.ai", Err(()))],
            None,
        );
        assert!(report.items.is_empty());
        assert_eq!(report.failed_sources, vec!["clawhub.ai"]);
    }

    #[test]
    fn resultado_disponivel_e_preservado_quando_outra_fonte_falha() {
        let item = MarketplaceSkillDto {
            id: "id".into(),
            registry: "skills.sh".into(),
            name: "skill".into(),
            slug: "skill".into(),
            description: String::new(),
            developer: "dev".into(),
            repo: None,
            installs: 10,
            github_stars: None,
            url: String::new(),
            official: false,
        };
        let report = marketplace_report(
            vec![("skills.sh", Ok(vec![item])), ("clawhub.ai", Err(()))],
            Some(10),
        );
        assert_eq!(report.items.len(), 1);
        assert_eq!(report.failed_sources, vec!["clawhub.ai"]);
    }
}
