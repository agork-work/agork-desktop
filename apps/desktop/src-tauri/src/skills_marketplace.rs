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
    if let Ok(mut cache) = stars_cache().lock() {
        cache.insert(repo.to_string(), stars);
    }
    stars
}

async fn fetch_skills_sh(
    client: &reqwest::Client,
    query: Option<&str>,
    limit: usize,
) -> Vec<MarketplaceSkillDto> {
    let resp = match query {
        Some(q) if !q.trim().is_empty() => {
            client
                .get("https://skills.sh/api/search")
                .query(&[("q", q.trim()), ("limit", &limit.to_string())])
                .send()
                .await
        }
        _ => client.get("https://skills.sh/api/skills/all-time/0").send().await,
    };

    let Ok(resp) = resp else {
        return Vec::new();
    };
    if !resp.status().is_success() {
        return Vec::new();
    }
    let Ok(parsed) = resp.json::<SkillsShListResponse>().await else {
        return Vec::new();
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
        let stars = fetch_github_stars(client, &item.source).await;
        let url = if item.source.is_empty() {
            format!("https://skills.sh/{slug}")
        } else {
            format!("https://skills.sh/{}/{}", item.source, slug)
        };
        out.push(MarketplaceSkillDto {
            id: format!("skills.sh:{}:{}", item.source, slug),
            registry: "skills.sh".to_string(),
            name: if item.name.is_empty() { slug.clone() } else { item.name },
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
    out
}

async fn fetch_clawhub(
    client: &reqwest::Client,
    query: Option<&str>,
    limit: usize,
) -> Vec<MarketplaceSkillDto> {
    match query {
        Some(q) if !q.trim().is_empty() => {
            let Ok(resp) = client
                .get("https://clawhub.ai/api/v1/search")
                .query(&[("q", q.trim()), ("limit", &limit.to_string())])
                .send()
                .await
            else {
                return Vec::new();
            };
            if !resp.status().is_success() {
                return Vec::new();
            }
            let Ok(parsed) = resp.json::<ClawHubSearchResponse>().await else {
                return Vec::new();
            };
            parsed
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
                .collect()
        }
        _ => {
            let Ok(resp) = client
                .get("https://clawhub.ai/api/v1/skills")
                .query(&[("sort", "trending"), ("limit", &limit.to_string())])
                .send()
                .await
            else {
                return Vec::new();
            };
            if !resp.status().is_success() {
                return Vec::new();
            }
            let Ok(parsed) = resp.json::<ClawHubListResponse>().await else {
                return Vec::new();
            };
            parsed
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
                .collect()
        }
    }
}

#[tauri::command]
pub async fn list_marketplace_skills(
    source: Option<String>,
    query: Option<String>,
) -> Result<Vec<MarketplaceSkillDto>, ErroApp> {
    let client = http_client()?;
    let source_filter = source.as_deref().unwrap_or("all");
    let q = query
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let limit = if q.is_some() { 15 } else { 10 };

    let mut items = Vec::new();
    match source_filter {
        "skills.sh" => {
            items.extend(fetch_skills_sh(&client, q, limit).await);
        }
        "clawhub.ai" => {
            items.extend(fetch_clawhub(&client, q, limit).await);
        }
        _ => {
            let sh = fetch_skills_sh(&client, q, limit).await;
            let ch = fetch_clawhub(&client, q, limit).await;
            items.extend(sh);
            items.extend(ch);
            items.sort_by(|a, b| b.installs.cmp(&a.installs));
            if q.is_none() {
                items.truncate(10);
            }
        }
    }

    Ok(items)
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
            install_from_skills_sh(&repo_slug, &slug)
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
            format!("falha ao baixar SKILL.md do clawhub.ai (HTTP {})", resp.status()),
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

    let discovered = agork_core::skills::discover_skills(&temp_dir, None);
    let slug_lower = slug.to_lowercase();
    let matched = discovered
        .iter()
        .find(|s| {
            s.name.to_lowercase() == slug_lower
                || s.path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| n.to_lowercase() == slug_lower)
                    .unwrap_or(false)
        })
        .or_else(|| {
            if discovered.len() == 1 {
                discovered.first()
            } else {
                None
            }
        });

    let Some(skill) = matched else {
        let _ = fs::remove_dir_all(&temp_dir);
        return Err(ErroApp::new(
            "marketplace.skill_not_found",
            format!("skill `{slug}` não encontrada no repositório `{repo}`"),
        ));
    };

    let skill_md_path = skill.path.join("SKILL.md");
    let content = fs::read_to_string(&skill_md_path)
        .map_err(|err| ErroApp::new("marketplace.read_failed", err.to_string()))?;
    let parsed = agork_core::skills::parse_skill_md(&content).map_err(ErroApp::from)?;

    let skills_root = crate::commands::pasta_skills_global_pub()?;
    fs::create_dir_all(&skills_root)
        .map_err(|err| ErroApp::new("marketplace.io", err.to_string()))?;

    let folder_name = skill
        .path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(slug)
        .to_string();
    let dest = skills_root.join(&folder_name);
    if dest.exists() {
        let _ = fs::remove_dir_all(&temp_dir);
        return Err(ErroApp::new(
            "skill.already_exists",
            format!("a skill `{folder_name}` já existe"),
        )
        .param("name", &folder_name));
    }

    copy_dir_recursive(&skill.path, &dest)
        .map_err(|err| ErroApp::new("marketplace.copy_failed", err.to_string()))?;
    let _ = fs::remove_dir_all(&temp_dir);

    Ok(SkillFileDto {
        name: parsed.name,
        description: parsed.description,
        path: format!("@skills/{folder_name}/SKILL.md"),
    })
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let target: PathBuf = dst.join(entry.file_name());
        if file_type.is_dir() {
            copy_dir_recursive(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}
