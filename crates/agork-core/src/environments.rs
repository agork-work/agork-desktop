//! Perfis de ambiente configuráveis por projeto (ex.: dev, homolog, qa, prod, sandbox).
//!
//! Cada ambiente declara sua política de segurança, variáveis de contexto, referências a
//! segredos no cofre local (Vault), servidores MCP ativos e comandos de verificação.

use std::collections::{BTreeMap, HashSet};
use std::fmt;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EnvironmentSafetyPolicy {
    ReadOnly,
    #[default]
    RequireApproval,
    AllowWrites,
}

impl EnvironmentSafetyPolicy {
    pub fn instruction(&self) -> &'static str {
        match self {
            EnvironmentSafetyPolicy::ReadOnly => {
                "Somente leitura (read-only): não execute comandos mutáveis ou destrutivos (apply, delete, drop, update, alterações de DNS/infra)."
            }
            EnvironmentSafetyPolicy::RequireApproval => {
                "Exige aprovação: antes de qualquer ação mutável ou destrutiva em infra/banco/DNS, apresente o plano/diff/dry-run e aguarde confirmação."
            }
            EnvironmentSafetyPolicy::AllowWrites => {
                "Escrita permitida: pode executar alterações neste ambiente seguindo as diretrizes do projeto."
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CloudProvider {
    Aws,
    Digitalocean,
    Linode,
    Cloudflare,
    Gcp,
    Azure,
    Cloudamqp,
}

impl CloudProvider {
    pub fn display_name(&self) -> &'static str {
        match self {
            CloudProvider::Aws => "AWS",
            CloudProvider::Digitalocean => "DigitalOcean",
            CloudProvider::Linode => "Linode",
            CloudProvider::Cloudflare => "Cloudflare",
            CloudProvider::Gcp => "Google Cloud",
            CloudProvider::Azure => "Azure Cloud",
            CloudProvider::Cloudamqp => "CloudAMQP",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CloudAuthMode {
    #[default]
    Sso,
    Credentials,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudAccount {
    pub id: String,
    pub label: String,
    pub provider: CloudProvider,
    #[serde(default)]
    pub auth_mode: CloudAuthMode,
    #[serde(default)]
    pub is_default: bool,
    /// Perfil/contexto CLI (ex.: AWS profile, doctl context, gcloud config, az tenant/profile, linode user).
    #[serde(default)]
    pub profile: Option<String>,
    /// Identificador da conta/projeto/subscription (ex.: Cloudflare Account ID, GCP Project, Azure Subscription).
    #[serde(default)]
    pub account_id: Option<String>,
    /// Região padrão da conta (opcional).
    #[serde(default)]
    pub region: Option<String>,
    /// Cluster Kubernetes gerenciado (EKS, DOKS, GKE, AKS, LKE).
    #[serde(default)]
    pub cluster: Option<String>,
    /// Contexto kubectl associado à conta.
    #[serde(default)]
    pub kube_context: Option<String>,
    /// URL/Tenant opcional para login SSO (ex.: CloudAMQP SSO, Azure Tenant, AWS Start URL).
    #[serde(default)]
    pub sso_url: Option<String>,
    /// Mapeamento `ENV_VAR -> chave_no_vault` para modo sem SSO ou credenciais complementares.
    #[serde(default)]
    pub secret_bindings: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvironmentProfile {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_color")]
    pub color: String,
    #[serde(default)]
    pub safety_policy: EnvironmentSafetyPolicy,
    /// Contas de Cloud Providers vinculadas a este ambiente (suporta múltiplas contas por provider).
    #[serde(default)]
    pub cloud_accounts: Vec<CloudAccount>,
    /// Legado: perfil AWS SSO/CLI de `~/.aws/config` injetado como `AWS_PROFILE`.
    #[serde(default)]
    pub aws_profile: Option<String>,
    /// Legado: região AWS opcional.
    #[serde(default)]
    pub aws_region: Option<String>,
    /// Legado: nome do cluster EKS opcional.
    #[serde(default)]
    pub eks_cluster: Option<String>,
    /// Legado: contexto do `doctl` (DigitalOcean).
    #[serde(default)]
    pub digitalocean_context: Option<String>,
    /// Contexto do Kubernetes (`~/.kube/config`, ex.: EKS ou DOKS) ativado automaticamente.
    #[serde(default)]
    pub kube_context: Option<String>,
    /// Variáveis não sensíveis injetadas no processo (ex.: AWS_PROFILE, KUBE_CONTEXT).
    #[serde(default)]
    pub env_vars: BTreeMap<String, String>,
    /// Mapeamento `ENV_VAR -> chave_no_vault` (valores resolvidos só no momento da execução).
    #[serde(default)]
    pub secret_bindings: BTreeMap<String, String>,
    /// IDs dos servidores MCP habilitados especificamente para este ambiente.
    #[serde(default)]
    pub mcp_server_ids: Vec<String>,
    /// Comandos opcionais de verificação/dry-run (ex.: `terraform plan`, `kubectl diff`).
    #[serde(default)]
    pub verification_commands: Vec<String>,
}

fn default_color() -> String {
    "blue".to_string()
}

impl EnvironmentProfile {
    /// Retorna as contas de cloud efetivas (incluindo migração transparente dos campos legados).
    pub fn effective_cloud_accounts(&self) -> Vec<CloudAccount> {
        if !self.cloud_accounts.is_empty() {
            return self.cloud_accounts.clone();
        }
        let mut legacy = Vec::new();
        if self
            .aws_profile
            .as_deref()
            .map(str::trim)
            .is_some_and(|s| !s.is_empty())
            || self
                .aws_region
                .as_deref()
                .map(str::trim)
                .is_some_and(|s| !s.is_empty())
            || self
                .eks_cluster
                .as_deref()
                .map(str::trim)
                .is_some_and(|s| !s.is_empty())
        {
            legacy.push(CloudAccount {
                id: "legacy-aws".to_string(),
                label: "AWS".to_string(),
                provider: CloudProvider::Aws,
                auth_mode: CloudAuthMode::Sso,
                is_default: true,
                profile: self.aws_profile.clone(),
                account_id: None,
                region: self.aws_region.clone(),
                cluster: self.eks_cluster.clone(),
                kube_context: self.kube_context.clone(),
                sso_url: None,
                secret_bindings: BTreeMap::new(),
            });
        }
        if self
            .digitalocean_context
            .as_deref()
            .map(str::trim)
            .is_some_and(|s| !s.is_empty())
        {
            legacy.push(CloudAccount {
                id: "legacy-do".to_string(),
                label: "DigitalOcean".to_string(),
                provider: CloudProvider::Digitalocean,
                auth_mode: CloudAuthMode::Sso,
                is_default: true,
                profile: self.digitalocean_context.clone(),
                account_id: None,
                region: None,
                cluster: None,
                kube_context: self.kube_context.clone(),
                sso_url: None,
                secret_bindings: BTreeMap::new(),
            });
        }
        legacy
    }

    /// Resumo seguro para o prompt de sistema do harness (nunca expõe valores de segredos).
    pub fn harness_context(&self) -> String {
        let mut lines = vec![
            format!("Ambiente ativo: {}", self.name.trim()),
            format!(
                "Política de segurança: {}",
                self.safety_policy.instruction()
            ),
        ];
        if !self.description.trim().is_empty() {
            lines.push(format!("Descrição: {}", self.description.trim()));
        }
        let accounts = self.effective_cloud_accounts();
        if !accounts.is_empty() {
            lines.push("Contas Cloud conectadas neste ambiente:".to_string());
            for acc in &accounts {
                let mut parts = vec![format!(
                    "- [{}] {}{}",
                    acc.provider.display_name(),
                    acc.label.trim(),
                    if acc.is_default { " (padrão)" } else { "" }
                )];
                parts.push(match acc.auth_mode {
                    CloudAuthMode::Sso => "auth=SSO".to_string(),
                    CloudAuthMode::Credentials => "auth=Credenciais/Vault".to_string(),
                });
                if let Some(p) = acc
                    .profile
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    parts.push(format!("profile/context={p}"));
                }
                if let Some(id) = acc
                    .account_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    parts.push(format!("account/project={id}"));
                }
                if let Some(r) = acc
                    .region
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    parts.push(format!("region={r}"));
                }
                if let Some(c) = acc
                    .cluster
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    parts.push(format!("cluster={c}"));
                }
                if let Some(k) = acc
                    .kube_context
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    parts.push(format!("kube_context={k}"));
                }
                if !acc.secret_bindings.is_empty() {
                    let keys: Vec<&str> = acc.secret_bindings.keys().map(String::as_str).collect();
                    parts.push(format!("secrets={}", keys.join(",")));
                }
                lines.push(parts.join(" · "));
            }
        }
        if let Some(kube_ctx) = self
            .kube_context
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            lines.push(format!("Contexto Kubernetes padrão (kubectl): {kube_ctx}"));
        }
        if !self.env_vars.is_empty() {
            let pairs: Vec<String> = self
                .env_vars
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect();
            lines.push(format!("Variáveis de contexto: {}", pairs.join(", ")));
        }
        if !self.secret_bindings.is_empty() {
            let names: Vec<&str> = self.secret_bindings.keys().map(String::as_str).collect();
            lines.push(format!(
                "Segredos injetados no processo (via Vault): {}",
                names.join(", ")
            ));
        }
        lines.join("\n")
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectEnvironments {
    #[serde(default)]
    pub active_id: Option<String>,
    #[serde(default)]
    pub environments: Vec<EnvironmentProfile>,
}

impl ProjectEnvironments {
    pub fn active(&self) -> Option<&EnvironmentProfile> {
        let id = self.active_id.as_deref()?;
        self.environments.iter().find(|env| env.id == id)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnvironmentError {
    EmptyName,
    DuplicateName(String),
}

impl fmt::Display for EnvironmentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EnvironmentError::EmptyName => f.write_str("o nome do ambiente não pode ficar vazio"),
            EnvironmentError::DuplicateName(name) => {
                write!(f, "já existe um ambiente chamado '{name}'")
            }
        }
    }
}

impl std::error::Error for EnvironmentError {}

pub fn normalize_project_environments(
    mut config: ProjectEnvironments,
) -> Result<ProjectEnvironments, EnvironmentError> {
    let mut seen_names = HashSet::new();
    for env in &mut config.environments {
        env.id = env.id.trim().to_string();
        env.name = env.name.trim().to_string();
        env.description = env.description.trim().to_string();
        if env.name.is_empty() {
            return Err(EnvironmentError::EmptyName);
        }
        let lower = env.name.to_lowercase();
        if !seen_names.insert(lower) {
            return Err(EnvironmentError::DuplicateName(env.name.clone()));
        }
        if env.color.trim().is_empty() {
            env.color = default_color();
        }
        env.aws_profile = env
            .aws_profile
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        env.aws_region = env
            .aws_region
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        env.eks_cluster = env
            .eks_cluster
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        env.digitalocean_context = env
            .digitalocean_context
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        env.kube_context = env
            .kube_context
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        env.env_vars = env
            .env_vars
            .iter()
            .filter_map(|(k, v)| {
                let key = k.trim();
                if key.is_empty() {
                    None
                } else {
                    Some((key.to_string(), v.trim().to_string()))
                }
            })
            .collect();
        env.secret_bindings = env
            .secret_bindings
            .iter()
            .filter_map(|(k, v)| {
                let key = k.trim();
                let secret = v.trim();
                if key.is_empty() || secret.is_empty() {
                    None
                } else {
                    Some((key.to_string(), secret.to_string()))
                }
            })
            .collect();
        env.verification_commands = env
            .verification_commands
            .iter()
            .map(|c| c.trim().to_string())
            .filter(|c| !c.is_empty())
            .collect();
    }

    if let Some(active_id) = config.active_id.as_deref() {
        if !config.environments.iter().any(|e| e.id == active_id) {
            config.active_id = None;
        }
    }

    Ok(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normaliza_e_gera_contexto_sem_vazar_segredos() {
        let mut env_vars = BTreeMap::new();
        env_vars.insert("AWS_PROFILE".to_string(), "empresa-prod".to_string());
        let mut secret_bindings = BTreeMap::new();
        secret_bindings.insert("PGPASSWORD".to_string(), "db-prod-pass".to_string());

        let config = ProjectEnvironments {
            active_id: Some("env-prod".to_string()),
            environments: vec![EnvironmentProfile {
                id: "env-prod".to_string(),
                name: "  Produção  ".to_string(),
                description: "Cluster EKS principal".to_string(),
                color: "red".to_string(),
                safety_policy: EnvironmentSafetyPolicy::ReadOnly,
                cloud_accounts: Vec::new(),
                aws_profile: Some("empresa-prod".to_string()),
                aws_region: Some("sa-east-1".to_string()),
                eks_cluster: Some("eks-prod".to_string()),
                digitalocean_context: None,
                kube_context: None,
                env_vars,
                secret_bindings,
                mcp_server_ids: vec!["mcp-k8s".to_string()],
                verification_commands: vec!["kubectl diff -f .".to_string()],
            }],
        };

        let normalized = normalize_project_environments(config).expect("normalize");
        let active = normalized.active().expect("active");
        assert_eq!(active.name, "Produção");

        let ctx = active.harness_context();
        assert!(ctx.contains("Ambiente ativo: Produção"));
        assert!(ctx.contains("read-only"));
        assert!(ctx.contains("AWS_PROFILE=empresa-prod"));
        assert!(ctx.contains("PGPASSWORD"));
        assert!(!ctx.contains("db-prod-pass"));
    }

    #[test]
    fn rejeita_nomes_duplicados() {
        let config = ProjectEnvironments {
            active_id: None,
            environments: vec![
                EnvironmentProfile {
                    id: "1".to_string(),
                    name: "Homolog".to_string(),
                    description: String::new(),
                    color: "orange".to_string(),
                    safety_policy: EnvironmentSafetyPolicy::RequireApproval,
                    cloud_accounts: Vec::new(),
                    aws_profile: None,
                    aws_region: None,
                    eks_cluster: None,
                    digitalocean_context: None,
                    kube_context: None,
                    env_vars: BTreeMap::new(),
                    secret_bindings: BTreeMap::new(),
                    mcp_server_ids: Vec::new(),
                    verification_commands: Vec::new(),
                },
                EnvironmentProfile {
                    id: "2".to_string(),
                    name: "homolog".to_string(),
                    description: String::new(),
                    color: "orange".to_string(),
                    safety_policy: EnvironmentSafetyPolicy::RequireApproval,
                    cloud_accounts: Vec::new(),
                    aws_profile: None,
                    aws_region: None,
                    eks_cluster: None,
                    digitalocean_context: None,
                    kube_context: None,
                    env_vars: BTreeMap::new(),
                    secret_bindings: BTreeMap::new(),
                    mcp_server_ids: Vec::new(),
                    verification_commands: Vec::new(),
                },
            ],
        };
        assert!(matches!(
            normalize_project_environments(config),
            Err(EnvironmentError::DuplicateName(_))
        ));
    }
}
