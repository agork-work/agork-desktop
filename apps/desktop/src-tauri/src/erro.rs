//! Erro devolvido pelos comandos ao frontend.
//!
//! Cada erro leva um `code` estável (ex.: `role.duplicate`), os valores que o texto precisa em
//! `params` e a mensagem em português em `message`. O frontend traduz pelo código; a mensagem é
//! a reserva quando o código não tem tradução e o texto que vai para o log. Falhas técnicas
//! (banco, disco, terminal) usam o código `internal` com o detalhe em `params.detail`.
//!
//! Não existe conversão automática de texto para `ErroApp`: todo erro novo precisa escolher um
//! código, e o compilador aponta quem esquecer.

use std::collections::BTreeMap;
use std::fmt;

use agork_core::roles::RoleError;
use agork_core::skills::SkillError;
use agork_core::{Agent, ProjectError, RunError, SettingsError, WorkflowIssue};
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ErroApp {
    pub code: String,
    pub params: BTreeMap<String, String>,
    pub message: String,
    /// Erro de origem, traduzido à parte e encaixado no marcador `{cause}` do texto de fora.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cause: Option<Box<ErroApp>>,
}

impl ErroApp {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        ErroApp {
            code: code.to_string(),
            params: BTreeMap::new(),
            message: message.into(),
            cause: None,
        }
    }

    /// Acrescenta um valor usado pelo texto traduzido (marcador `{nome}` no frontend).
    pub fn param(mut self, nome: &str, valor: impl ToString) -> Self {
        self.params.insert(nome.to_string(), valor.to_string());
        self
    }

    /// Guarda o erro de origem (marcador `{cause}`).
    pub fn causa(mut self, causa: ErroApp) -> Self {
        self.cause = Some(Box::new(causa));
        self
    }

    /// Falha técnica sem tradução própria: o detalhe vai como está.
    pub fn interno(erro: impl fmt::Display) -> Self {
        let detalhe = erro.to_string();
        ErroApp::new("internal", format!("erro interno: {detalhe}")).param("detail", detalhe)
    }
}

impl fmt::Display for ErroApp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ErroApp {}

impl From<&RunError> for ErroApp {
    fn from(erro: &RunError) -> Self {
        let mensagem = erro.to_string();
        match erro {
            RunError::NotInstalled { tool } => {
                ErroApp::new("tool.not_installed", mensagem).param("tool", tool)
            }
            RunError::Spawn(detalhe) => {
                ErroApp::new("tool.spawn_failed", mensagem).param("detail", detalhe)
            }
            RunError::Failed {
                code: Some(codigo),
                stderr,
            } => ErroApp::new("tool.exit_code", mensagem)
                .param("code", codigo)
                .param("detail", stderr),
            RunError::Failed { code: None, stderr } => {
                ErroApp::new("tool.killed", mensagem).param("detail", stderr)
            }
            RunError::Cancelled => ErroApp::new("tool.cancelled", mensagem),
            RunError::Protocol(detalhe) => {
                ErroApp::new("tool.protocol", mensagem).param("detail", detalhe)
            }
        }
    }
}

impl From<SettingsError> for ErroApp {
    fn from(erro: SettingsError) -> Self {
        let mensagem = erro.to_string();
        match erro {
            SettingsError::LimitOutOfRange(valor) => {
                ErroApp::new("agent.limit_out_of_range", mensagem)
                    .param("value", valor)
                    .param("min", agork_core::settings::MIN_MAX_AGENTS)
                    .param("max", agork_core::settings::MAX_MAX_AGENTS)
            }
            SettingsError::AgentLimitReached { limit } => {
                ErroApp::new("agent.limit_reached", mensagem).param("limit", limit)
            }
        }
    }
}

impl From<RoleError> for ErroApp {
    fn from(erro: RoleError) -> Self {
        let mensagem = erro.to_string();
        match erro {
            RoleError::EmptyName => ErroApp::new("role.name_empty", mensagem),
            RoleError::DuplicateRole(nome) => {
                ErroApp::new("role.duplicate", mensagem).param("name", nome)
            }
            RoleError::NoAgentForRole(nome) => {
                ErroApp::new("role.no_agent", mensagem).param("name", nome)
            }
            RoleError::InvalidAgentInOrder(id) => {
                ErroApp::new("role.invalid_agent_order", mensagem).param("id", id)
            }
        }
    }
}

impl From<ProjectError> for ErroApp {
    fn from(erro: ProjectError) -> Self {
        let mensagem = erro.to_string();
        match erro {
            ProjectError::NotADirectory(caminho) => {
                ErroApp::new("project.not_a_directory", mensagem).param("path", caminho.display())
            }
            ProjectError::AlreadyExists(caminho) => {
                ErroApp::new("project.already_exists", mensagem).param("path", caminho.display())
            }
            ProjectError::InvalidName(nome) => {
                ErroApp::new("project.invalid_name", mensagem).param("name", nome)
            }
            ProjectError::OutsideProject(caminho) => {
                ErroApp::new("project.outside", mensagem).param("path", caminho)
            }
            ProjectError::Io(detalhe) => {
                ErroApp::new("project.io", mensagem).param("detail", detalhe)
            }
        }
    }
}

impl From<SkillError> for ErroApp {
    fn from(erro: SkillError) -> Self {
        let mensagem = erro.to_string();
        match erro {
            SkillError::MissingFrontmatter => ErroApp::new("skill.missing_frontmatter", mensagem),
            SkillError::UnterminatedFrontmatter => {
                ErroApp::new("skill.unterminated_frontmatter", mensagem)
            }
            SkillError::MissingField(campo) => {
                ErroApp::new("skill.missing_field", mensagem).param("field", campo)
            }
            SkillError::EmptyField(campo) => {
                ErroApp::new("skill.empty_field", mensagem).param("field", campo)
            }
            SkillError::InvalidRepoUrl(url) => {
                ErroApp::new("skill.invalid_repo_url", mensagem).param("url", url)
            }
            SkillError::GitFailed(detalhe) => {
                ErroApp::new("skill.git_failed", mensagem).param("detail", detalhe)
            }
            SkillError::NoSkillsFound => ErroApp::new("skill.none_found", mensagem),
            SkillError::AlreadyInstalled(nomes) => {
                ErroApp::new("skill.already_installed", mensagem).param("names", nomes.join(", "))
            }
            SkillError::Io(detalhe) => ErroApp::new("skill.io", mensagem).param("detail", detalhe),
        }
    }
}

/// Erro do workflow que impede a execução. Leva o código da primeira pendência; a mensagem
/// em português lista todas. Em `workflow.incomplete_agent`, `missing` traz as pendências do
/// agente como o backend as escreve ("falta o papel, falta a ferramenta"), e o frontend
/// traduz cada uma.
pub fn erro_das_pendencias(pendencias: &[WorkflowIssue], agentes: &[Agent]) -> ErroApp {
    let mensagem = crate::workflow::descrever_pendencias(pendencias, agentes);
    let nome_do_agente = |id: &agork_core::AgentId| {
        agentes
            .iter()
            .find(|agente| &agente.id == id)
            .map_or_else(|| id.0.clone(), |agente| agente.name.clone())
    };
    match pendencias.first() {
        None | Some(WorkflowIssue::Empty) => ErroApp::new("workflow.empty", mensagem),
        Some(WorkflowIssue::DuplicateNode(id)) => {
            ErroApp::new("workflow.duplicate_node", mensagem).param("id", &id.0)
        }
        Some(WorkflowIssue::UnknownNode(id)) => {
            ErroApp::new("workflow.unknown_node", mensagem).param("id", &id.0)
        }
        Some(WorkflowIssue::UnknownAgent(id)) => {
            ErroApp::new("workflow.unknown_agent", mensagem).param("id", &id.0)
        }
        Some(WorkflowIssue::IncompleteAgent { agent, missing }) => {
            let faltas: Vec<String> = missing.iter().map(ToString::to_string).collect();
            ErroApp::new("workflow.incomplete_agent", mensagem)
                .param("name", nome_do_agente(agent))
                .param("missing", faltas.join(", "))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializa_em_camel_case_com_parametros() {
        let erro = ErroApp::new("role.duplicate", "papel repetido: 'Dev'").param("name", "Dev");
        let json = serde_json::to_value(&erro).expect("serializa");
        assert_eq!(
            json,
            serde_json::json!({
                "code": "role.duplicate",
                "params": { "name": "Dev" },
                "message": "papel repetido: 'Dev'"
            })
        );
    }

    #[test]
    fn erro_de_dominio_vira_codigo_com_parametros() {
        let erro = ErroApp::from(SettingsError::AgentLimitReached { limit: 3 });
        assert_eq!(erro.code, "agent.limit_reached");
        assert_eq!(erro.params["limit"], "3");
        assert!(
            erro.message.contains("limite de 3"),
            "mensagem: {}",
            erro.message
        );

        let erro = ErroApp::from(RoleError::NoAgentForRole("Reviewer".into()));
        assert_eq!(erro.code, "role.no_agent");
        assert_eq!(erro.params["name"], "Reviewer");
    }

    #[test]
    fn falha_tecnica_vira_interno_com_detalhe() {
        let erro = ErroApp::interno("disco cheio");
        assert_eq!(erro.code, "internal");
        assert_eq!(erro.params["detail"], "disco cheio");
    }

    #[test]
    fn pendencia_de_agente_incompleto_leva_nome_e_faltas() {
        let rascunho = Agent::new("Rascunho");
        let pendencias = vec![WorkflowIssue::IncompleteAgent {
            agent: rascunho.id.clone(),
            missing: rascunho.issues(),
        }];
        let erro = erro_das_pendencias(&pendencias, std::slice::from_ref(&rascunho));
        assert_eq!(erro.code, "workflow.incomplete_agent");
        assert_eq!(erro.params["name"], "Rascunho");
        assert!(erro.params["missing"].contains("falta o papel"));
    }
}
