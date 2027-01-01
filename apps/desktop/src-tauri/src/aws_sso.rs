//! Suporte nativo a AWS SSO: descoberta de perfis em `~/.aws/config`,
//! checagem de sessão (`aws sts get-caller-identity`) e login (`aws sso login`).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::erro::ErroApp;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AwsProfileInfo {
    pub name: String,
    pub region: Option<String>,
    pub sso_account_id: Option<String>,
    pub sso_role_name: Option<String>,
    pub sso_session: Option<String>,
    pub is_sso: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AwsSsoStatus {
    pub profile: String,
    pub active: bool,
    pub account: Option<String>,
    pub arn: Option<String>,
    pub error: Option<String>,
}

fn aws_config_path() -> Option<PathBuf> {
    if let Ok(custom) = std::env::var("AWS_CONFIG_FILE") {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed));
        }
    }
    let home = std::env::var("HOME")
        .ok()
        .or_else(|| std::env::var("USERPROFILE").ok())?;
    Some(PathBuf::from(home).join(".aws").join("config"))
}

pub fn parse_aws_config(content: &str) -> Vec<AwsProfileInfo> {
    let mut profiles = Vec::new();
    let mut current: Option<AwsProfileInfo> = None;

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            if let Some(profile) = current.take() {
                profiles.push(profile);
            }
            let header = line[1..line.len() - 1].trim();
            let name = if header == "default" {
                Some("default".to_string())
            } else if let Some(rest) = header.strip_prefix("profile ") {
                let n = rest.trim();
                if n.is_empty() {
                    None
                } else {
                    Some(n.to_string())
                }
            } else {
                None
            };
            current = name.map(|n| AwsProfileInfo {
                name: n,
                region: None,
                sso_account_id: None,
                sso_role_name: None,
                sso_session: None,
                is_sso: false,
            });
            continue;
        }

        let Some(profile) = current.as_mut() else {
            continue;
        };
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim().to_ascii_lowercase();
        let val = v.trim().to_string();
        if val.is_empty() {
            continue;
        }
        match key.as_str() {
            "region" => profile.region = Some(val),
            "sso_account_id" => {
                profile.sso_account_id = Some(val);
                profile.is_sso = true;
            }
            "sso_role_name" => {
                profile.sso_role_name = Some(val);
                profile.is_sso = true;
            }
            "sso_session" => {
                profile.sso_session = Some(val);
                profile.is_sso = true;
            }
            "sso_start_url" => {
                profile.is_sso = true;
            }
            _ => {}
        }
    }

    if let Some(profile) = current.take() {
        profiles.push(profile);
    }

    profiles.sort_by(|a, b| a.name.cmp(&b.name));
    profiles
}

#[tauri::command]
pub fn aws_list_profiles() -> Vec<AwsProfileInfo> {
    let Some(path) = aws_config_path() else {
        return Vec::new();
    };
    let Ok(content) = fs::read_to_string(path) else {
        return Vec::new();
    };
    parse_aws_config(&content)
}

fn resolve_cli(bin: &str) -> std::path::PathBuf {
    let candidates = ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin"];
    for dir in candidates {
        let p = std::path::Path::new(dir).join(bin);
        if p.is_file() {
            return p;
        }
    }
    std::path::PathBuf::from(bin)
}

fn cli_command(bin: &str) -> Command {
    let mut cmd = Command::new(resolve_cli(bin));
    let current_path = std::env::var("PATH").unwrap_or_default();
    let extra = "/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin";
    let merged = if current_path.is_empty() {
        extra.to_string()
    } else {
        format!("{current_path}:{extra}")
    };
    cmd.env("PATH", merged);
    cmd
}

fn check_aws_sso_status_sync(profile: &str) -> AwsSsoStatus {
    let profile_trimmed = profile.trim();
    if profile_trimmed.is_empty() {
        return AwsSsoStatus {
            profile: String::new(),
            active: false,
            account: None,
            arn: None,
            error: Some("perfil AWS vazio".to_string()),
        };
    }

    let output = cli_command("aws")
        .args([
            "sts",
            "get-caller-identity",
            "--profile",
            profile_trimmed,
            "--output",
            "json",
        ])
        .output();

    match output {
        Ok(out) if out.status.success() => {
            let parsed: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
            AwsSsoStatus {
                profile: profile_trimmed.to_string(),
                active: true,
                account: parsed
                    .get("Account")
                    .and_then(|v| v.as_str())
                    .map(ToString::to_string),
                arn: parsed
                    .get("Arn")
                    .and_then(|v| v.as_str())
                    .map(ToString::to_string),
                error: None,
            }
        }
        Ok(out) => {
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            AwsSsoStatus {
                profile: profile_trimmed.to_string(),
                active: false,
                account: None,
                arn: None,
                error: Some(if stderr.is_empty() {
                    "sessão AWS SSO expirada ou não autenticada".to_string()
                } else {
                    stderr
                }),
            }
        }
        Err(err) => AwsSsoStatus {
            profile: profile_trimmed.to_string(),
            active: false,
            account: None,
            arn: None,
            error: Some(format!("AWS CLI não encontrada ou indisponível: {err}")),
        },
    }
}

#[tauri::command]
pub async fn aws_sso_status(profile: String) -> Result<AwsSsoStatus, ErroApp> {
    tauri::async_runtime::spawn_blocking(move || check_aws_sso_status_sync(&profile))
        .await
        .map_err(|e| ErroApp::new("aws.sso_status_failed", e.to_string()))
}

#[tauri::command]
pub async fn aws_sso_login(profile: String) -> Result<AwsSsoStatus, ErroApp> {
    let profile_trimmed = profile.trim().to_string();
    if profile_trimmed.is_empty() {
        return Err(ErroApp::new(
            "aws.invalid_profile",
            "informe um perfil AWS para iniciar o login SSO",
        ));
    }
    tauri::async_runtime::spawn_blocking(move || {
        let output = cli_command("aws")
            .args(["sso", "login", "--profile", &profile_trimmed])
            .output()
            .map_err(|e| {
                ErroApp::new(
                    "aws.cli_missing",
                    format!("não foi possível executar `aws sso login`: {e}"),
                )
            })?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(ErroApp::new(
                "aws.sso_login_failed",
                if stderr.is_empty() {
                    "falha ao autenticar via AWS SSO".to_string()
                } else {
                    stderr
                },
            ));
        }
        Ok(check_aws_sso_status_sync(&profile_trimmed))
    })
    .await
    .map_err(|e| ErroApp::new("aws.sso_login_failed", e.to_string()))?
}

#[tauri::command]
pub async fn aws_eks_update_kubeconfig(
    env_id: String,
    profile: String,
    cluster: String,
    region: Option<String>,
) -> Result<String, ErroApp> {
    if env_id.trim().is_empty() {
        return Err(ErroApp::new(
            "aws.eks_missing_environment",
            "informe o ambiente",
        ));
    }
    let profile_trimmed = profile.trim().to_string();
    let cluster_trimmed = cluster.trim().to_string();
    if cluster_trimmed.is_empty() {
        return Err(ErroApp::new(
            "aws.eks_missing_cluster",
            "informe o nome do cluster EKS para atualizar o kubeconfig",
        ));
    }
    let region_trimmed = region
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);

    tauri::async_runtime::spawn_blocking(move || {
        let path = env_kubeconfig_path(&env_id).ok_or_else(|| {
            ErroApp::new("aws.eks_path_missing", "diretório pessoal não definido")
        })?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| ErroApp::new("aws.eks_path_failed", e.to_string()))?;
        }
        let mut cmd = eks_update_command(
            &path,
            &cluster_trimmed,
            Some(&profile_trimmed),
            region_trimmed.as_deref(),
        );
        let output = cmd.output().map_err(|e| {
            ErroApp::new(
                "aws.cli_missing",
                format!("não foi possível executar `aws eks update-kubeconfig`: {e}"),
            )
        })?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(ErroApp::new(
                "aws.eks_update_failed",
                if stderr.is_empty() {
                    "falha ao atualizar kubeconfig do EKS".to_string()
                } else {
                    stderr
                },
            ));
        }
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        Ok(if stdout.is_empty() {
            format!("kubeconfig atualizado para o cluster '{cluster_trimmed}'")
        } else {
            stdout
        })
    })
    .await
    .map_err(|e| ErroApp::new("aws.eks_update_failed", e.to_string()))?
}

fn eks_update_command(
    path: &Path,
    cluster: &str,
    profile: Option<&str>,
    region: Option<&str>,
) -> Command {
    let mut cmd = cli_command("aws");
    cmd.args([
        "eks",
        "update-kubeconfig",
        "--name",
        cluster,
        "--alias",
        cluster,
    ]);
    cmd.arg("--kubeconfig").arg(path);
    if let Some(profile) = profile.map(str::trim).filter(|s| !s.is_empty()) {
        cmd.args(["--profile", profile]);
    }
    if let Some(region) = region.map(str::trim).filter(|s| !s.is_empty()) {
        cmd.args(["--region", region]);
    }
    cmd
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EksDetectResult {
    pub detected_clusters: Vec<String>,
    pub configured_cluster: Option<String>,
    pub kube_context: Option<String>,
    pub kubeconfig_path: Option<String>,
    pub message: String,
}

/// Retorna o caminho do kubeconfig isolado por ambiente (`~/.agork/kubeconfigs/<env_id>.yaml`).
pub fn env_kubeconfig_path(env_id: &str) -> Option<PathBuf> {
    if env_id.trim().is_empty() {
        return None;
    }
    let home = std::env::var("HOME")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| {
            std::env::var("USERPROFILE")
                .ok()
                .filter(|value| !value.trim().is_empty())
        })?;
    let sanitized: String = env_id
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    Some(
        PathBuf::from(home)
            .join(".agork")
            .join("kubeconfigs")
            .join(format!("{sanitized}.yaml")),
    )
}

fn list_eks_clusters_sync(
    profile: Option<&str>,
    region: Option<&str>,
) -> Result<Vec<String>, String> {
    let mut cmd = cli_command("aws");
    cmd.args(["eks", "list-clusters", "--output", "json"]);
    if let Some(p) = profile.map(str::trim).filter(|s| !s.is_empty()) {
        cmd.args(["--profile", p]);
    }
    if let Some(r) = region.map(str::trim).filter(|s| !s.is_empty()) {
        cmd.args(["--region", r]);
    }
    let output = cmd
        .output()
        .map_err(|e| format!("AWS CLI indisponível para listar clusters EKS: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            "não foi possível listar clusters EKS".to_string()
        } else {
            stderr
        });
    }
    let parsed: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap_or_default();
    let clusters = parsed
        .get("clusters")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|item| item.as_str().map(str::trim))
                .filter(|s| !s.is_empty())
                .map(ToString::to_string)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    Ok(clusters)
}

pub fn detect_and_configure_eks_sync(
    profile: Option<&str>,
    region: Option<&str>,
    preferred_cluster: Option<&str>,
    env_id: &str,
) -> EksDetectResult {
    let profile_trimmed = profile.map(str::trim).filter(|s| !s.is_empty());
    let region_trimmed = region.map(str::trim).filter(|s| !s.is_empty());
    let preferred_trimmed = preferred_cluster.map(str::trim).filter(|s| !s.is_empty());

    let listed = list_eks_clusters_sync(profile_trimmed, region_trimmed);
    let mut detected_clusters = match listed {
        Ok(list) => list,
        Err(err) => {
            if let Some(pref) = preferred_trimmed {
                vec![pref.to_string()]
            } else {
                return EksDetectResult {
                    detected_clusters: Vec::new(),
                    configured_cluster: None,
                    kube_context: None,
                    kubeconfig_path: None,
                    message: format!("Nenhum cluster EKS detectado ({err})."),
                };
            }
        }
    };

    if let Some(pref) = preferred_trimmed {
        if !detected_clusters.iter().any(|c| c == pref) {
            detected_clusters.insert(0, pref.to_string());
        }
    }

    if detected_clusters.is_empty() {
        return EksDetectResult {
            detected_clusters: Vec::new(),
            configured_cluster: None,
            kube_context: None,
            kubeconfig_path: None,
            message: "Nenhum cluster EKS encontrado na conta/região configurada.".to_string(),
        };
    }

    let target_cluster = preferred_trimmed
        .map(ToString::to_string)
        .unwrap_or_else(|| detected_clusters[0].clone());

    let Some(isolated_path) = env_kubeconfig_path(env_id) else {
        return EksDetectResult {
            detected_clusters,
            configured_cluster: None,
            kube_context: None,
            kubeconfig_path: None,
            message: "Diretório pessoal indisponível para o kubeconfig isolado.".into(),
        };
    };
    if let Some(parent) = isolated_path.parent() {
        if let Err(error) = fs::create_dir_all(parent) {
            return EksDetectResult {
                detected_clusters,
                configured_cluster: None,
                kube_context: None,
                kubeconfig_path: None,
                message: format!("Falha ao criar diretório do kubeconfig isolado: {error}"),
            };
        }
    }

    // O AWS CLI altera current-context no arquivo informado. O alvo fica por último.
    let mut ordered_clusters: Vec<&str> = detected_clusters
        .iter()
        .filter(|c| c.as_str() != target_cluster.as_str())
        .map(String::as_str)
        .collect();
    ordered_clusters.push(&target_cluster);
    let mut target_configured = false;
    let mut last_err: Option<String> = None;
    for cluster_name in ordered_clusters {
        let mut cmd = eks_update_command(
            &isolated_path,
            cluster_name,
            profile_trimmed,
            region_trimmed,
        );
        match cmd.output() {
            Ok(out) if out.status.success() => {
                if cluster_name == target_cluster {
                    target_configured = true;
                }
            }
            Ok(out) => {
                let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                if !stderr.is_empty() {
                    last_err = Some(stderr);
                }
            }
            Err(error) => last_err = Some(error.to_string()),
        }
    }
    if !target_configured {
        return EksDetectResult {
            detected_clusters,
            configured_cluster: None,
            kube_context: None,
            kubeconfig_path: None,
            message: format!(
                "Cluster EKS '{}' detectado, mas não foi possível configurar o kubeconfig isolado{}.",
                target_cluster,
                last_err.map(|e| format!(": {e}")).unwrap_or_default()
            ),
        };
    }
    let kubeconfig_path_str = isolated_path
        .is_file()
        .then(|| isolated_path.to_string_lossy().to_string());

    let message = if detected_clusters.len() > 1 {
        format!(
            "Clusters EKS detectados ({}) e configurados. Contexto padrão: '{}'.",
            detected_clusters.join(", "),
            target_cluster
        )
    } else {
        format!(
            "Cluster EKS '{}' detectado e contexto kubeconfig configurado automaticamente.",
            target_cluster
        )
    };

    EksDetectResult {
        detected_clusters,
        configured_cluster: Some(target_cluster.clone()),
        kube_context: Some(target_cluster),
        kubeconfig_path: kubeconfig_path_str,
        message,
    }
}

#[tauri::command]
pub async fn aws_eks_detect_and_configure(
    profile: Option<String>,
    region: Option<String>,
    cluster: Option<String>,
    env_id: String,
) -> Result<EksDetectResult, ErroApp> {
    tauri::async_runtime::spawn_blocking(move || {
        detect_and_configure_eks_sync(
            profile.as_deref(),
            region.as_deref(),
            cluster.as_deref(),
            &env_id,
        )
    })
    .await
    .map_err(|e| ErroApp::new("aws.eks_detect_failed", e.to_string()))
}

/// Lista contextos configurados do `doctl` (DigitalOcean) a partir de `~/.config/doctl/config.yaml`.
#[tauri::command]
pub fn do_list_contexts() -> Vec<String> {
    let Some(home) = std::env::var("HOME")
        .ok()
        .or_else(|| std::env::var("USERPROFILE").ok())
    else {
        return Vec::new();
    };
    let candidates = [
        PathBuf::from(&home)
            .join(".config")
            .join("doctl")
            .join("config.yaml"),
        PathBuf::from(&home)
            .join("Library")
            .join("Application Support")
            .join("doctl")
            .join("config.yaml"),
    ];
    let Some(content) = candidates.iter().find_map(|p| fs::read_to_string(p).ok()) else {
        return Vec::new();
    };
    parse_doctl_contexts(&content)
}

fn parse_doctl_contexts(content: &str) -> Vec<String> {
    let mut contexts = Vec::new();
    let mut in_auth_contexts = false;
    for raw_line in content.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if !raw_line.starts_with(' ') && !raw_line.starts_with('\t') {
            in_auth_contexts = trimmed.starts_with("auth-contexts:");
            if let Some(rest) = trimmed.strip_prefix("context:") {
                let ctx = rest.trim().trim_matches(['"', '\'']);
                if !ctx.is_empty() && !contexts.iter().any(|c| c == ctx) {
                    contexts.push(ctx.to_string());
                }
            }
            continue;
        }
        if in_auth_contexts {
            if let Some((k, _)) = trimmed.split_once(':') {
                let name = k.trim().trim_matches(['"', '\'']);
                if !name.is_empty() && !contexts.iter().any(|c| c == name) {
                    contexts.push(name.to_string());
                }
            }
        }
    }
    contexts.sort();
    contexts
}

/// Lista contextos do Kubernetes configurados no `~/.kube/config` via `kubectl`.
#[tauri::command]
pub fn kube_list_contexts() -> Vec<String> {
    let Ok(out) = Command::new("kubectl")
        .args(["config", "get-contexts", "-o", "name"])
        .output()
    else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(ToString::to_string)
        .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudAuthStatus {
    pub active: bool,
    pub identity: Option<String>,
    pub detail: Option<String>,
    pub error: Option<String>,
}

fn check_cloud_sso_status_sync(account: &agork_core::CloudAccount) -> CloudAuthStatus {
    use agork_core::CloudProvider;
    let profile = account
        .profile
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let account_id = account
        .account_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    match account.provider {
        CloudProvider::Aws => {
            let Some(p) = profile else {
                return CloudAuthStatus {
                    active: false,
                    identity: None,
                    detail: None,
                    error: Some("Informe o perfil AWS para verificar SSO".to_string()),
                };
            };
            let st = check_aws_sso_status_sync(p);
            CloudAuthStatus {
                active: st.active,
                identity: st.arn.or(st.account),
                detail: Some(format!("profile={p}")),
                error: st.error,
            }
        }
        CloudProvider::Digitalocean => {
            let mut cmd = cli_command("doctl");
            cmd.args(["account", "get", "--output", "json"]);
            if let Some(ctx) = profile {
                cmd.args(["--context", ctx]);
            }
            match cmd.output() {
                Ok(out) if out.status.success() => {
                    let parsed: serde_json::Value =
                        serde_json::from_slice(&out.stdout).unwrap_or_default();
                    let email = parsed
                        .get("email")
                        .and_then(|v| v.as_str())
                        .map(ToString::to_string);
                    CloudAuthStatus {
                        active: true,
                        identity: email,
                        detail: profile.map(|c| format!("context={c}")),
                        error: None,
                    }
                }
                Ok(out) => CloudAuthStatus {
                    active: false,
                    identity: None,
                    detail: None,
                    error: Some(String::from_utf8_lossy(&out.stderr).trim().to_string()),
                },
                Err(e) => CloudAuthStatus {
                    active: false,
                    identity: None,
                    detail: None,
                    error: Some(format!("doctl não encontrado: {e}")),
                },
            }
        }
        CloudProvider::Linode => {
            let mut cmd = cli_command("linode-cli");
            cmd.args(["account", "view", "--json"]);
            if let Some(user) = profile {
                cmd.args(["--as-user", user]);
            }
            match cmd.output() {
                Ok(out) if out.status.success() => CloudAuthStatus {
                    active: true,
                    identity: profile
                        .map(ToString::to_string)
                        .or_else(|| Some("Linode CLI ativo".to_string())),
                    detail: None,
                    error: None,
                },
                Ok(out) => CloudAuthStatus {
                    active: false,
                    identity: None,
                    detail: None,
                    error: Some(String::from_utf8_lossy(&out.stderr).trim().to_string()),
                },
                Err(e) => CloudAuthStatus {
                    active: false,
                    identity: None,
                    detail: None,
                    error: Some(format!("linode-cli não encontrado: {e}")),
                },
            }
        }
        CloudProvider::Cloudflare => {
            let mut cmd = cli_command("wrangler");
            cmd.arg("whoami");
            match cmd.output() {
                Ok(out) if out.status.success() => {
                    let stdout = String::from_utf8_lossy(&out.stdout);
                    let active = !stdout.to_lowercase().contains("not authenticated");
                    CloudAuthStatus {
                        active,
                        identity: if active {
                            Some("wrangler autenticado".to_string())
                        } else {
                            None
                        },
                        detail: account_id.map(|id| format!("account={id}")),
                        error: if active {
                            None
                        } else {
                            Some("Sessão Wrangler não autenticada".to_string())
                        },
                    }
                }
                Ok(out) => CloudAuthStatus {
                    active: false,
                    identity: None,
                    detail: None,
                    error: Some(String::from_utf8_lossy(&out.stderr).trim().to_string()),
                },
                Err(e) => CloudAuthStatus {
                    active: false,
                    identity: None,
                    detail: None,
                    error: Some(format!("wrangler não encontrado: {e}")),
                },
            }
        }
        CloudProvider::Gcp => {
            let mut cmd = cli_command("gcloud");
            cmd.args([
                "auth",
                "list",
                "--filter=status:ACTIVE",
                "--format=value(account)",
            ]);
            if let Some(cfg) = profile {
                cmd.env("CLOUDSDK_ACTIVE_CONFIG_NAME", cfg);
            }
            match cmd.output() {
                Ok(out) if out.status.success() => {
                    let acct = String::from_utf8_lossy(&out.stdout)
                        .lines()
                        .next()
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    let active = !acct.is_empty();
                    CloudAuthStatus {
                        active,
                        identity: if active { Some(acct) } else { None },
                        detail: account_id.map(|p| format!("project={p}")),
                        error: if active {
                            None
                        } else {
                            Some("Nenhuma conta gcloud ativa".to_string())
                        },
                    }
                }
                Ok(out) => CloudAuthStatus {
                    active: false,
                    identity: None,
                    detail: None,
                    error: Some(String::from_utf8_lossy(&out.stderr).trim().to_string()),
                },
                Err(e) => CloudAuthStatus {
                    active: false,
                    identity: None,
                    detail: None,
                    error: Some(format!("gcloud não encontrado: {e}")),
                },
            }
        }
        CloudProvider::Azure => {
            let mut cmd = cli_command("az");
            cmd.args(["account", "show", "--output", "json"]);
            match cmd.output() {
                Ok(out) if out.status.success() => {
                    let parsed: serde_json::Value =
                        serde_json::from_slice(&out.stdout).unwrap_or_default();
                    let user = parsed
                        .pointer("/user/name")
                        .and_then(|v| v.as_str())
                        .map(ToString::to_string);
                    let sub = parsed
                        .get("name")
                        .and_then(|v| v.as_str())
                        .map(ToString::to_string);
                    CloudAuthStatus {
                        active: true,
                        identity: user,
                        detail: sub,
                        error: None,
                    }
                }
                Ok(out) => CloudAuthStatus {
                    active: false,
                    identity: None,
                    detail: None,
                    error: Some(String::from_utf8_lossy(&out.stderr).trim().to_string()),
                },
                Err(e) => CloudAuthStatus {
                    active: false,
                    identity: None,
                    detail: None,
                    error: Some(format!("az CLI não encontrado: {e}")),
                },
            }
        }
        CloudProvider::Cloudamqp => {
            CloudAuthStatus {
                active: !account.secret_bindings.is_empty(),
                identity: account
                    .sso_url
                    .clone()
                    .or_else(|| account_id.map(ToString::to_string)),
                detail: Some("CloudAMQP".to_string()),
                error: if account.secret_bindings.is_empty() {
                    Some("Vincule CLOUDAMQP_APIKEY/CLOUDAMQP_URL no Vault ou faça login SSO no console".to_string())
                } else {
                    None
                },
            }
        }
    }
}

#[tauri::command]
pub async fn cloud_sso_status(
    account: agork_core::CloudAccount,
) -> Result<CloudAuthStatus, ErroApp> {
    tauri::async_runtime::spawn_blocking(move || check_cloud_sso_status_sync(&account))
        .await
        .map_err(|e| ErroApp::new("cloud.sso_status_failed", e.to_string()))
}

#[tauri::command]
pub async fn cloud_sso_login(
    account: agork_core::CloudAccount,
) -> Result<CloudAuthStatus, ErroApp> {
    use agork_core::CloudProvider;
    tauri::async_runtime::spawn_blocking(move || {
        let profile = account
            .profile
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let sso_url = account
            .sso_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let account_id = account
            .account_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());

        let result = match account.provider {
            CloudProvider::Aws => {
                let p = profile.ok_or_else(|| {
                    ErroApp::new(
                        "cloud.missing_profile",
                        "Informe o perfil AWS para login SSO",
                    )
                })?;
                cli_command("aws")
                    .args(["sso", "login", "--profile", p])
                    .output()
            }
            CloudProvider::Digitalocean => {
                let mut cmd = cli_command("doctl");
                cmd.args(["auth", "init"]);
                if let Some(ctx) = profile {
                    cmd.args(["--context", ctx]);
                }
                cmd.output()
            }
            CloudProvider::Linode => {
                let url = sso_url.unwrap_or("https://cloud.linode.com/profile/tokens");
                cli_command("open").arg(url).output()
            }
            CloudProvider::Cloudflare => cli_command("wrangler").arg("login").output(),
            CloudProvider::Gcp => {
                if let Some(cfg) = profile {
                    let _ = cli_command("gcloud")
                        .args(["config", "configurations", "activate", cfg])
                        .output();
                }
                let mut cmd = cli_command("gcloud");
                cmd.args(["auth", "login"]);
                if let Some(proj) = account_id {
                    cmd.args(["--project", proj]);
                }
                cmd.output()
            }
            CloudProvider::Azure => {
                let mut cmd = cli_command("az");
                cmd.arg("login");
                if let Some(tenant) = sso_url.or(profile) {
                    cmd.args(["--tenant", tenant]);
                }
                cmd.output()
            }
            CloudProvider::Cloudamqp => {
                let url = sso_url.unwrap_or("https://customer.cloudamqp.com/login");
                cli_command("open").arg(url).output()
            }
        };

        let out = result.map_err(|e| {
            ErroApp::new(
                "cloud.sso_cli_missing",
                format!("Falha ao executar CLI de login SSO: {e}"),
            )
        })?;
        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(ErroApp::new(
                "cloud.sso_login_failed",
                if stderr.is_empty() {
                    "Falha ao autenticar via SSO".to_string()
                } else {
                    stderr
                },
            ));
        }
        Ok(check_cloud_sso_status_sync(&account))
    })
    .await
    .map_err(|e| ErroApp::new("cloud.sso_login_failed", e.to_string()))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eks_update_usa_exclusivamente_kubeconfig_isolado() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("ambiente.yaml");
        let command = eks_update_command(&path, "cluster", Some("perfil"), Some("regiao"));
        let args: Vec<_> = command.get_args().collect();
        let index = args.iter().position(|arg| *arg == "--kubeconfig").unwrap();
        assert_eq!(args[index + 1], path.as_os_str());
        assert!(args.contains(&std::ffi::OsStr::new("--profile")));
        assert!(args.contains(&std::ffi::OsStr::new("--region")));
        assert!(env_kubeconfig_path(" ").is_none());
    }

    #[test]
    fn parse_aws_config_le_perfis_sso_e_ignora_secoes_sso_session() {
        let sample = "\
[default]
region = us-east-1

[sso-session minha-empresa]
sso_start_url = https://empresa.awsapps.com/start
sso_region = us-east-1

[profile empresa-prod]
sso_session = minha-empresa
sso_account_id = 123456789012
sso_role_name = AdministratorAccess
region = sa-east-1
";
        let profiles = parse_aws_config(sample);
        assert_eq!(profiles.len(), 2);
        assert_eq!(profiles[0].name, "default");
        assert!(!profiles[0].is_sso);
        assert_eq!(profiles[1].name, "empresa-prod");
        assert!(profiles[1].is_sso);
        assert_eq!(profiles[1].region.as_deref(), Some("sa-east-1"));
        assert_eq!(profiles[1].sso_account_id.as_deref(), Some("123456789012"));
        assert_eq!(
            profiles[1].sso_role_name.as_deref(),
            Some("AdministratorAccess")
        );
    }
}
