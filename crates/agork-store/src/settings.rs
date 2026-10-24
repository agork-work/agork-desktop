//! Configurações do aplicativo guardadas no banco, em pares chave e valor.
//!
//! Quando uma chave não existe, vale o padrão de `agork-core`. Um valor guardado fora do
//! intervalo aceito é tratado como erro, para não mascarar dados corrompidos.

use agork_core::{AgentDefaults, AgentLimit, PermissionMode, Profile, Role, Tool};

use crate::{Store, StoreError, StoreResult};

const CHAVE_LIMITE_AGENTES: &str = "max_agents";
const CHAVE_PAPEIS: &str = "roles";
const CHAVE_ORDEM: &str = "workflow.order";

impl Store {
    /// Limite de agentes configurado pelo usuário (padrão: 10).
    pub fn agent_limit(&self) -> StoreResult<AgentLimit> {
        let valor: Option<String> = self
            .conexao()
            .query_row(
                "SELECT value FROM settings WHERE key = ?1",
                [CHAVE_LIMITE_AGENTES],
                |linha| linha.get(0),
            )
            .map(Some)
            .or_else(|erro| match erro {
                rusqlite::Error::QueryReturnedNoRows => Ok(None),
                outro => Err(outro),
            })?;

        match valor {
            None => Ok(AgentLimit::default()),
            Some(texto) => {
                let numero: usize = texto.parse().map_err(|_| StoreError::ValorInvalido {
                    campo: CHAVE_LIMITE_AGENTES,
                    valor: texto.clone(),
                })?;
                AgentLimit::new(numero).map_err(|_| StoreError::ValorInvalido {
                    campo: CHAVE_LIMITE_AGENTES,
                    valor: texto.clone(),
                })
            }
        }
    }

    /// Grava o limite de agentes. Não remove agentes existentes.
    pub fn set_agent_limit(&self, limit: AgentLimit) -> StoreResult<()> {
        self.conexao().execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            (CHAVE_LIMITE_AGENTES, limit.get().to_string()),
        )?;
        Ok(())
    }
}

impl Store {
    /// Indica se já existe alguma configuração persistida pelo usuário.
    pub fn has_configuration(&self) -> StoreResult<bool> {
        self.conexao()
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM agents)
                    OR EXISTS(SELECT 1 FROM workflows)
                    OR EXISTS(SELECT 1 FROM settings)",
                [],
                |linha| linha.get(0),
            )
            .map_err(Into::into)
    }

    /// Valor bruto de uma configuração, se existir.
    fn valor_de(&self, chave: &str) -> StoreResult<Option<String>> {
        let valor = self.conexao().query_row(
            "SELECT value FROM settings WHERE key = ?1",
            [chave],
            |linha| linha.get(0),
        );
        match valor {
            Ok(texto) => Ok(Some(texto)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(outro) => Err(outro.into()),
        }
    }

    fn gravar_valor(&self, chave: &str, valor: &str) -> StoreResult<()> {
        self.conexao().execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            (chave, valor),
        )?;
        Ok(())
    }

    /// Valor de uma configuração de texto livre (ex.: lista de projetos recentes em JSON).
    pub fn setting(&self, chave: &str) -> StoreResult<Option<String>> {
        self.valor_de(chave)
    }

    pub fn set_setting(&self, chave: &str, valor: &str) -> StoreResult<()> {
        self.gravar_valor(chave, valor)
    }

    /// Perfil do usuário (nome). Vazio quando nunca foi configurado.
    pub fn profile(&self) -> StoreResult<Profile> {
        let name = self.valor_de("profile.name")?.unwrap_or_default();
        Ok(Profile { name })
    }

    pub fn set_profile(&self, profile: &Profile) -> StoreResult<()> {
        self.gravar_valor("profile.name", profile.name.trim())
    }

    /// Padrões para agentes novos: ferramenta e modo de permissão.
    pub fn agent_defaults(&self) -> StoreResult<AgentDefaults> {
        let tool = match self.valor_de("agents.default_tool")? {
            None => None,
            Some(texto) if texto.is_empty() => None,
            Some(texto) => Some(Tool::parse(&texto).ok_or(StoreError::ValorInvalido {
                campo: "agents.default_tool",
                valor: texto,
            })?),
        };
        let permission = match self.valor_de("agents.default_permission")? {
            None => PermissionMode::default(),
            Some(texto) => PermissionMode::parse(&texto).ok_or(StoreError::ValorInvalido {
                campo: "agents.default_permission",
                valor: texto,
            })?,
        };
        Ok(AgentDefaults { tool, permission })
    }

    pub fn set_agent_defaults(&self, defaults: AgentDefaults) -> StoreResult<()> {
        self.gravar_valor(
            "agents.default_tool",
            defaults.tool.map_or("", Tool::as_str),
        )?;
        self.gravar_valor("agents.default_permission", defaults.permission.as_str())
    }

    /// Papéis cadastrados, em JSON. A validação dos nomes é do domínio (`roles::normalize_roles`).
    pub fn roles(&self) -> StoreResult<Vec<Role>> {
        match self.valor_de(CHAVE_PAPEIS)? {
            None => Ok(Vec::new()),
            Some(texto) => Ok(serde_json::from_str(&texto)?),
        }
    }

    pub fn set_roles(&self, roles: &[Role]) -> StoreResult<()> {
        self.gravar_valor(CHAVE_PAPEIS, &serde_json::to_string(roles)?)
    }

    /// Ordem dos papéis como foi gravada. A ordem efetiva sai de `roles::effective_order`.
    pub fn workflow_order(&self) -> StoreResult<Vec<String>> {
        match self.valor_de(CHAVE_ORDEM)? {
            None => Ok(Vec::new()),
            Some(texto) => Ok(serde_json::from_str(&texto)?),
        }
    }

    pub fn set_workflow_order(&self, order: &[String]) -> StoreResult<()> {
        self.gravar_valor(CHAVE_ORDEM, &serde_json::to_string(order)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn perfil_e_padroes_sao_gravados_e_lidos() {
        let store = Store::open_in_memory().expect("abre o banco");
        assert_eq!(store.profile().expect("lê").name, "");
        store
            .set_profile(&Profile {
                name: "  Gilson ".into(),
            })
            .expect("grava perfil");
        assert_eq!(store.profile().expect("lê").name, "Gilson");

        assert_eq!(
            store.agent_defaults().expect("lê"),
            AgentDefaults::default()
        );
        let padroes = AgentDefaults {
            tool: Some(Tool::Codex),
            permission: PermissionMode::Plan,
        };
        store.set_agent_defaults(padroes).expect("grava padrões");
        assert_eq!(store.agent_defaults().expect("lê"), padroes);
    }

    #[test]
    fn papeis_e_ordem_sao_gravados_e_lidos() {
        let store = Store::open_in_memory().expect("abre o banco");
        assert!(store.roles().expect("lê").is_empty());
        assert!(store.workflow_order().expect("lê").is_empty());

        let papeis = vec![
            Role {
                name: "Planner".into(),
                skills: vec!["plan".into()],
            },
            Role {
                name: "Dev".into(),
                skills: Vec::new(),
            },
        ];
        store.set_roles(&papeis).expect("grava papéis");
        store
            .set_workflow_order(&["Dev".into(), "Planner".into()])
            .expect("grava ordem");

        assert_eq!(store.roles().expect("lê"), papeis);
        assert_eq!(store.workflow_order().expect("lê"), vec!["Dev", "Planner"]);
    }

    #[test]
    fn sem_configuracao_o_limite_e_dez() {
        let store = Store::open_in_memory().expect("abre o banco");
        assert_eq!(store.agent_limit().expect("lê o limite").get(), 10);
    }

    #[test]
    fn limite_gravado_volta_igual_e_pode_ser_alterado() {
        let store = Store::open_in_memory().expect("abre o banco");
        store
            .set_agent_limit(AgentLimit::new(25).expect("válido"))
            .expect("grava");
        assert_eq!(store.agent_limit().expect("lê").get(), 25);

        store
            .set_agent_limit(AgentLimit::new(4).expect("válido"))
            .expect("reduz");
        assert_eq!(store.agent_limit().expect("lê").get(), 4);
    }

    #[test]
    fn valor_corrompido_no_banco_vira_erro() {
        let store = Store::open_in_memory().expect("abre o banco");
        store
            .conexao()
            .execute(
                "INSERT INTO settings (key, value) VALUES ('max_agents', '0')",
                [],
            )
            .expect("insere valor inválido");
        assert!(matches!(
            store.agent_limit(),
            Err(StoreError::ValorInvalido { .. })
        ));
    }
}
