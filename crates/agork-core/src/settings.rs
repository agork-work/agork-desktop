//! Configurações do agork que valem para todos os projetos.
//!
//! Limite de agentes: o padrão é 10. O usuário pode aumentar ou diminuir o limite. Reduzir o
//! limite abaixo da quantidade atual não apaga agentes; só impede a criação de novos até que a
//! quantidade caia abaixo do limite.

use std::fmt;

use crate::domain::{PermissionMode, Tool};

/// Quantidade máxima de agentes por padrão.
pub const DEFAULT_MAX_AGENTS: usize = 10;
/// Menor limite aceito: pelo menos um agente.
pub const MIN_MAX_AGENTS: usize = 1;
/// Maior limite aceito, para evitar valores absurdos digitados por engano.
pub const MAX_MAX_AGENTS: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgentLimit(usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsError {
    /// Limite fora do intervalo aceito.
    LimitOutOfRange(usize),
    /// Já existem agentes suficientes para atingir o limite.
    AgentLimitReached { limit: usize },
}

impl fmt::Display for SettingsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SettingsError::LimitOutOfRange(value) => write!(
                f,
                "o limite de agentes deve estar entre {MIN_MAX_AGENTS} e {MAX_MAX_AGENTS} (recebido: {value})"
            ),
            SettingsError::AgentLimitReached { limit } => {
                write!(
                    f,
                    "limite de {limit} agentes atingido; aumente o limite nas configurações"
                )
            }
        }
    }
}

impl std::error::Error for SettingsError {}

impl Default for AgentLimit {
    fn default() -> Self {
        AgentLimit(DEFAULT_MAX_AGENTS)
    }
}

impl AgentLimit {
    pub fn new(value: usize) -> Result<AgentLimit, SettingsError> {
        if (MIN_MAX_AGENTS..=MAX_MAX_AGENTS).contains(&value) {
            Ok(AgentLimit(value))
        } else {
            Err(SettingsError::LimitOutOfRange(value))
        }
    }

    pub fn get(self) -> usize {
        self.0
    }

    /// Confirma que ainda há vaga para mais um agente, dado quantos existem hoje.
    pub fn check_can_add(self, current_agents: usize) -> Result<(), SettingsError> {
        if current_agents >= self.0 {
            Err(SettingsError::AgentLimitReached { limit: self.0 })
        } else {
            Ok(())
        }
    }
}

/// Perfil do usuário, usado nas telas e nos registros.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Profile {
    pub name: String,
}

/// Padrões aplicados a agentes novos e ao chat. Podem ser trocados em cada agente.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AgentDefaults {
    pub tool: Option<Tool>,
    pub permission: PermissionMode,
    pub chat_agent_id: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn padrao_e_dez_agentes() {
        assert_eq!(AgentLimit::default().get(), 10);
    }

    #[test]
    fn limite_fora_do_intervalo_e_recusado() {
        assert!(AgentLimit::new(0).is_err());
        assert!(AgentLimit::new(MAX_MAX_AGENTS + 1).is_err());
        assert_eq!(AgentLimit::new(1).map(AgentLimit::get), Ok(1));
        assert_eq!(
            AgentLimit::new(MAX_MAX_AGENTS).map(AgentLimit::get),
            Ok(MAX_MAX_AGENTS)
        );
    }

    #[test]
    fn bloqueia_criacao_ao_atingir_o_limite() {
        let limit = AgentLimit::new(3).expect("limite válido");
        assert!(limit.check_can_add(2).is_ok());
        assert_eq!(
            limit.check_can_add(3),
            Err(SettingsError::AgentLimitReached { limit: 3 })
        );
    }

    #[test]
    fn reduzir_limite_abaixo_da_quantidade_bloqueia_sem_apagar() {
        // Com 5 agentes, reduzir para 3 não remove nada, mas impede criar mais.
        let reduced = AgentLimit::new(3).expect("limite válido");
        assert!(reduced.check_can_add(5).is_err());
    }
}
