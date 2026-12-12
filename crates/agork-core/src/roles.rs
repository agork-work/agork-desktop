//! Papéis e ordem de execução configurados pelo usuário.
//!
//! Um papel tem nome e skills próprias. A ordem pode conter papéis e agentes individuais, para
//! permitir escolher entre vários agentes com o mesmo papel. Nomes são comparados sem diferenciar
//! maiúsculas e sem espaços nas pontas, como o usuário digita no agente.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::domain::Agent;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Role {
    pub name: String,
    pub skills: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RoleError {
    /// Papel sem nome.
    EmptyName,
    /// Dois papéis com o mesmo nome.
    DuplicateRole(String),
    /// Nenhum agente completo tem este papel.
    NoAgentForRole(String),
    /// Agente presente na ordem já não existe ou não está completo.
    InvalidAgentInOrder(String),
}

impl fmt::Display for RoleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RoleError::EmptyName => write!(f, "falta o nome do papel"),
            RoleError::DuplicateRole(nome) => write!(f, "papel repetido: '{nome}'"),
            RoleError::NoAgentForRole(nome) => {
                write!(f, "nenhum agente completo tem o papel '{nome}'")
            }
            RoleError::InvalidAgentInOrder(id) => {
                write!(f, "o agente '{id}' da ordem não existe ou está incompleto")
            }
        }
    }
}

impl std::error::Error for RoleError {}

fn chave(nome: &str) -> String {
    nome.trim().to_lowercase()
}

/// Limpa nomes e skills e recusa papel sem nome ou repetido.
pub fn normalize_roles(roles: &[Role]) -> Result<Vec<Role>, RoleError> {
    let mut vistos: Vec<String> = Vec::new();
    let mut limpos = Vec::with_capacity(roles.len());
    for role in roles {
        let nome = role.name.trim();
        if nome.is_empty() {
            return Err(RoleError::EmptyName);
        }
        if vistos.contains(&chave(nome)) {
            return Err(RoleError::DuplicateRole(nome.to_string()));
        }
        vistos.push(chave(nome));
        let mut skills: Vec<String> = Vec::new();
        for skill in role.skills.iter().map(|skill| skill.trim()) {
            if !skill.is_empty() && !skills.iter().any(|item| item == skill) {
                skills.push(skill.to_string());
            }
        }
        limpos.push(Role {
            name: nome.to_string(),
            skills,
        });
    }
    Ok(limpos)
}

/// Ordem efetiva: a ordem guardada, sem papéis que não existem mais e sem repetição, seguida
/// dos papéis que ainda não estão nela, na ordem de cadastro.
pub fn effective_order(order: &[String], roles: &[Role]) -> Vec<String> {
    let mut efetiva: Vec<String> = Vec::new();
    let candidatos = order
        .iter()
        .filter_map(|nome| roles.iter().find(|role| chave(&role.name) == chave(nome)))
        .chain(roles.iter());
    for role in candidatos {
        if !efetiva.iter().any(|nome| chave(nome) == chave(&role.name)) {
            efetiva.push(role.name.clone());
        }
    }
    efetiva
}

/// Agentes que atendem o pedido, na ordem dos papéis, cada um com as skills do seu papel.
///
/// Sem papéis configurados, devolve todos os agentes na ordem de cadastro (workflow padrão).
pub fn agents_in_order(
    agents: &[Agent],
    roles: &[Role],
    order: &[String],
) -> Result<Vec<Agent>, RoleError> {
    if roles.is_empty() {
        return Ok(agents.to_vec());
    }
    ordered_agents(agents, roles, order)
}

/// Agentes na ordem configurada. IDs de agente podem aparecer junto aos nomes de papel;
/// duplicatas de papel são expandidas pela ordem de cadastro dos agentes.
pub fn ordered_agents(
    agents: &[Agent],
    roles: &[Role],
    order: &[String],
) -> Result<Vec<Agent>, RoleError> {
    if roles.is_empty() {
        return Ok(agents.to_vec());
    }
    let mut chosen = Vec::new();
    for key in effective_execution_order(order, agents, roles) {
        if let Some(agent) = agents.iter().find(|agent| agent.id.0 == key) {
            if !agent.is_complete() {
                return Err(RoleError::InvalidAgentInOrder(key));
            }
            chosen.push(with_role_skills(agent.clone(), roles));
        } else {
            let agent = agents
                .iter()
                .find(|agent| agent.is_complete() && chave(&agent.role) == chave(&key))
                .ok_or_else(|| RoleError::NoAgentForRole(key.clone()))?;
            chosen.push(with_role_skills(agent.clone(), roles));
        }
    }
    Ok(chosen)
}

/// Ordem visível de execução. Uma role sem agentes completos permanece uma linha para indicar
/// que o fluxo ainda está incompleto; múltiplos agentes completos viram linhas individuais.
pub fn effective_execution_order(
    order: &[String],
    agents: &[Agent],
    roles: &[Role],
) -> Vec<String> {
    let mut result = Vec::new();
    let mut seen = Vec::new();
    for key in order {
        if let Some(agent) = agents.iter().find(|agent| agent.id.0 == *key) {
            if agent.is_complete() && !seen.contains(&agent.id.0) {
                seen.push(agent.id.0.clone());
                result.push(agent.id.0.clone());
            }
        } else if let Some(role) = roles.iter().find(|role| chave(&role.name) == chave(key)) {
            let candidates: Vec<&Agent> = agents
                .iter()
                .filter(|agent| agent.is_complete() && chave(&agent.role) == chave(&role.name))
                .collect();
            if candidates.is_empty() {
                let role_key = role.name.clone();
                if !seen.iter().any(|value| chave(value) == chave(&role_key)) {
                    seen.push(role_key.clone());
                    result.push(role_key);
                }
            } else {
                for agent in candidates {
                    if !seen.contains(&agent.id.0) {
                        seen.push(agent.id.0.clone());
                        result.push(agent.id.0.clone());
                    }
                }
            }
        }
    }
    for role in roles {
        if !order.iter().any(|key| chave(key) == chave(&role.name)) {
            let candidates: Vec<&Agent> = agents
                .iter()
                .filter(|agent| agent.is_complete() && chave(&agent.role) == chave(&role.name))
                .collect();
            if candidates.is_empty() {
                result.push(role.name.clone());
            } else {
                for agent in candidates {
                    if !seen.contains(&agent.id.0) {
                        seen.push(agent.id.0.clone());
                        result.push(agent.id.0.clone());
                    }
                }
            }
        }
    }
    result
}

/// Mescla as skills do papel correspondente no agente sem duplicar entradas.
pub fn with_role_skills(mut agent: Agent, roles: &[Role]) -> Agent {
    if let Some(role) = roles
        .iter()
        .find(|role| chave(&role.name) == chave(&agent.role))
    {
        for skill in &role.skills {
            if !agent.skills.contains(skill) {
                agent.skills.push(skill.clone());
            }
        }
    }
    agent
}

/// Cada papel da ordem efetiva com o agente que o atende (já com as skills do papel), ou
/// `None` quando nenhum agente completo tem o papel. Serve para mostrar o workflow mesmo
/// incompleto; para executar, use `agents_in_order`.
pub fn role_assignments(
    agents: &[Agent],
    roles: &[Role],
    order: &[String],
) -> Vec<(String, Option<Agent>)> {
    effective_order(order, roles)
        .into_iter()
        .map(|nome| {
            let agente = agents
                .iter()
                .find(|agente| agente.is_complete() && chave(&agente.role) == chave(&nome))
                .cloned()
                .map(|agente| with_role_skills(agente, roles));
            (nome, agente)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{PermissionMode, Tool};

    fn papel(nome: &str, skills: &[&str]) -> Role {
        Role {
            name: nome.into(),
            skills: skills.iter().map(ToString::to_string).collect(),
        }
    }

    fn agente(nome: &str, papel: &str) -> Agent {
        Agent {
            role: papel.into(),
            tool: Some(Tool::ClaudeCode),
            model: "claude-sonnet-5-5".into(),
            permission: PermissionMode::Plan,
            ..Agent::new(nome)
        }
    }

    fn nomes(agentes: &[Agent]) -> Vec<&str> {
        agentes.iter().map(|agente| agente.name.as_str()).collect()
    }

    #[test]
    fn normalizar_limpa_nomes_e_skills() {
        let limpos = normalize_roles(&[papel("  Dev ", &[" rust ", "rust", ""])]).expect("válido");
        assert_eq!(limpos, vec![papel("Dev", &["rust"])]);
    }

    #[test]
    fn normalizar_recusa_vazio_e_repetido() {
        assert_eq!(
            normalize_roles(&[papel(" ", &[])]),
            Err(RoleError::EmptyName)
        );
        assert_eq!(
            normalize_roles(&[papel("Dev", &[]), papel("dev ", &[])]),
            Err(RoleError::DuplicateRole("dev".into()))
        );
    }

    #[test]
    fn ordem_efetiva_descarta_inexistentes_e_completa_com_novos() {
        let papeis = [
            papel("Planner", &[]),
            papel("Dev", &[]),
            papel("Reviewer", &[]),
        ];
        let ordem = ["dev".to_string(), "Sumido".into(), "Dev".into()];
        assert_eq!(
            effective_order(&ordem, &papeis),
            vec!["Dev", "Planner", "Reviewer"]
        );
    }

    #[test]
    fn agentes_seguem_a_ordem_dos_papeis_e_levam_as_skills() {
        let papeis = [papel("Planner", &["plan"]), papel("Dev", &["rust"])];
        let agentes = [agente("Construtor", "dev"), agente("Arquiteto", "Planner")];
        let ordem = ["Dev".to_string(), "Planner".into()];

        let escolhidos =
            agents_in_order(&agentes, &papeis, &ordem).expect("todos os papéis têm agente");

        assert_eq!(nomes(&escolhidos), vec!["Construtor", "Arquiteto"]);
        assert_eq!(escolhidos[0].skills, vec!["rust"]);
        assert_eq!(escolhidos[1].skills, vec!["plan"]);
    }

    #[test]
    fn agentes_com_a_mesma_role_aparecem_individualmente_na_ordem() {
        let papeis = [papel("Dev", &["rust"])];
        let agentes = [agente("A", "Dev"), agente("B", "dev")];
        let ordem = ["Dev".to_string()];
        assert_eq!(
            nomes(&ordered_agents(&agentes, &papeis, &ordem).expect("válido")),
            vec!["A", "B"]
        );
        let ordem = [agentes[1].id.0.clone(), "Dev".to_string()];
        let visivel = effective_execution_order(&ordem, &agentes, &papeis);
        let executados = ordered_agents(&agentes, &papeis, &visivel).expect("válido");
        assert_eq!(nomes(&executados), vec!["B", "A"]);
    }

    #[test]
    fn agente_incompleto_nao_atende_o_papel() {
        let papeis = [papel("Dev", &[])];
        let incompleto = Agent {
            model: String::new(),
            ..agente("Rascunho", "Dev")
        };
        let completo = agente("Pronto", "Dev");

        assert_eq!(
            agents_in_order(std::slice::from_ref(&incompleto), &papeis, &[]),
            Err(RoleError::NoAgentForRole("Dev".into()))
        );
        let escolhidos = agents_in_order(&[incompleto, completo], &papeis, &[]).expect("válido");
        assert_eq!(nomes(&escolhidos), vec!["Pronto"]);
    }

    #[test]
    fn sem_papeis_vale_a_ordem_de_cadastro() {
        let agentes = [agente("A", "x"), agente("B", "y")];
        let escolhidos = agents_in_order(&agentes, &[], &[]).expect("válido");
        assert_eq!(nomes(&escolhidos), vec!["A", "B"]);
    }

    #[test]
    fn atribuicoes_mostram_papel_sem_agente() {
        let papeis = [papel("Planner", &["plan"]), papel("Reviewer", &[])];
        let agentes = [agente("Arquiteto", "planner")];

        let atribuicoes = role_assignments(&agentes, &papeis, &[]);

        assert_eq!(atribuicoes.len(), 2);
        assert_eq!(atribuicoes[0].0, "Planner");
        let arquiteto = atribuicoes[0].1.as_ref().expect("Planner tem agente");
        assert_eq!(arquiteto.skills, vec!["plan"]);
        assert_eq!(atribuicoes[1], ("Reviewer".to_string(), None));
    }
}
