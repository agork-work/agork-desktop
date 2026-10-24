//! Persistência de agentes na tabela `agents`.
//!
//! Agentes incompletos (sem ferramenta ou sem modelo) são gravados normalmente. A regra de
//! completude é do domínio (`Agent::issues`) e é aplicada quando o agente entra num workflow.
//! Ferramenta e modo são guardados como texto estável (`Tool::as_str`, `PermissionMode::as_str`)
//! e as skills como array JSON.

use agork_core::{Agent, AgentId, PermissionMode, ReasoningEffort, Tool};
use rusqlite::{params, OptionalExtension, Row};

use crate::{Store, StoreError, StoreResult};

const COLUNAS: &str = "id, name, role, tool, model, skills, permission, effort";

/// Linha crua da tabela, antes de virar `Agent`.
struct LinhaAgente {
    id: String,
    name: String,
    role: String,
    tool: Option<String>,
    model: String,
    skills: String,
    permission: String,
    effort: String,
}

impl LinhaAgente {
    fn do_banco(linha: &Row<'_>) -> rusqlite::Result<LinhaAgente> {
        Ok(LinhaAgente {
            id: linha.get("id")?,
            name: linha.get("name")?,
            role: linha.get("role")?,
            tool: linha.get("tool")?,
            model: linha.get("model")?,
            skills: linha.get("skills")?,
            permission: linha.get("permission")?,
            effort: linha.get("effort")?,
        })
    }

    fn para_agente(self) -> StoreResult<Agent> {
        let tool = match self.tool {
            None => None,
            Some(valor) => Some(Tool::parse(&valor).ok_or(StoreError::ValorInvalido {
                campo: "tool",
                valor,
            })?),
        };
        let permission =
            PermissionMode::parse(&self.permission).ok_or_else(|| StoreError::ValorInvalido {
                campo: "permission",
                valor: self.permission.clone(),
            })?;
        let skills: Vec<String> = serde_json::from_str(&self.skills)?;
        let effort = ReasoningEffort::parse(&self.effort).ok_or(StoreError::ValorInvalido {
            campo: "effort",
            valor: self.effort.clone(),
        })?;

        Ok(Agent {
            id: AgentId(self.id),
            name: self.name,
            role: self.role,
            tool,
            model: self.model,
            effort,
            skills,
            permission,
        })
    }
}

impl Store {
    /// Grava o agente. Se já existe outro com o mesmo id, substitui todos os campos.
    pub fn save_agent(&self, agente: &Agent) -> StoreResult<()> {
        let skills = serde_json::to_string(&agente.skills)?;
        self.conexao().execute(
            "INSERT INTO agents (id, name, role, tool, model, skills, permission, effort)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(id) DO UPDATE SET
                 name = excluded.name,
                 role = excluded.role,
                 tool = excluded.tool,
                 model = excluded.model,
                 skills = excluded.skills,
                 permission = excluded.permission,
                 effort = excluded.effort",
            params![
                agente.id.0,
                agente.name,
                agente.role,
                agente.tool.map(Tool::as_str),
                agente.model,
                skills,
                agente.permission.as_str(),
                agente.effort.as_str(),
            ],
        )?;
        Ok(())
    }

    /// Busca um agente pelo id. `None` se não existir.
    pub fn get_agent(&self, id: &AgentId) -> StoreResult<Option<Agent>> {
        let sql = format!("SELECT {COLUNAS} FROM agents WHERE id = ?1");
        let linha = self
            .conexao()
            .query_row(&sql, [id.0.as_str()], LinhaAgente::do_banco)
            .optional()?;
        linha.map(LinhaAgente::para_agente).transpose()
    }

    /// Lista todos os agentes, ordenados pelo nome.
    pub fn list_agents(&self) -> StoreResult<Vec<Agent>> {
        let sql = format!("SELECT {COLUNAS} FROM agents ORDER BY name COLLATE NOCASE, id");
        let mut consulta = self.conexao().prepare(&sql)?;
        let linhas = consulta
            .query_map([], LinhaAgente::do_banco)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        linhas.into_iter().map(LinhaAgente::para_agente).collect()
    }

    /// Remove o agente. Não falha se ele não existir.
    pub fn delete_agent(&self, id: &AgentId) -> StoreResult<()> {
        self.conexao()
            .execute("DELETE FROM agents WHERE id = ?1", [id.0.as_str()])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agente_completo(nome: &str) -> Agent {
        Agent {
            tool: Some(Tool::Codex),
            role: "Desenvolvedor".into(),
            model: "gpt-5-codex".into(),
            skills: vec!["rust".into(), "revisao".into()],
            permission: PermissionMode::Auto,
            ..Agent::new(nome)
        }
    }

    #[test]
    fn ida_e_volta_de_agente_completo() {
        let store = Store::open_in_memory().expect("abre o banco");
        let agente = agente_completo("Dev");
        store.save_agent(&agente).expect("salva");
        assert_eq!(store.get_agent(&agente.id).expect("lê"), Some(agente));
    }

    #[test]
    fn agente_incompleto_pode_ser_salvo() {
        let store = Store::open_in_memory().expect("abre o banco");
        let agente = Agent::new("Rascunho");
        store.save_agent(&agente).expect("salva o incompleto");

        let lido = store.get_agent(&agente.id).expect("lê").expect("existe");
        assert_eq!(lido, agente);
        assert!(!lido.is_complete());
    }

    #[test]
    fn salvar_duas_vezes_atualiza_o_registro() {
        let store = Store::open_in_memory().expect("abre o banco");
        let mut agente = agente_completo("Dev");
        store.save_agent(&agente).expect("primeira gravação");

        agente.name = "Dev Sênior".into();
        agente.tool = Some(Tool::ClaudeCode);
        agente.skills.clear();
        agente.permission = PermissionMode::Plan;
        store.save_agent(&agente).expect("segunda gravação");

        let todos = store.list_agents().expect("lista");
        assert_eq!(todos, vec![agente.clone()]);
        assert_eq!(store.get_agent(&agente.id).expect("lê"), Some(agente));
    }

    #[test]
    fn listar_ordena_pelo_nome() {
        let store = Store::open_in_memory().expect("abre o banco");
        store
            .save_agent(&agente_completo("Revisor"))
            .expect("salva");
        store.save_agent(&agente_completo("dev")).expect("salva");
        store
            .save_agent(&agente_completo("Gerente"))
            .expect("salva");

        let nomes: Vec<String> = store
            .list_agents()
            .expect("lista")
            .into_iter()
            .map(|agente| agente.name)
            .collect();
        assert_eq!(nomes, vec!["dev", "Gerente", "Revisor"]);
    }

    #[test]
    fn busca_de_id_inexistente_retorna_none() {
        let store = Store::open_in_memory().expect("abre o banco");
        let inexistente = AgentId("nao-existe".into());
        assert_eq!(store.get_agent(&inexistente).expect("lê"), None);
    }

    #[test]
    fn deletar_remove_o_agente() {
        let store = Store::open_in_memory().expect("abre o banco");
        let agente = agente_completo("Dev");
        store.save_agent(&agente).expect("salva");

        store.delete_agent(&agente.id).expect("deleta");
        assert_eq!(store.get_agent(&agente.id).expect("lê"), None);
        assert!(store.list_agents().expect("lista").is_empty());

        store
            .delete_agent(&agente.id)
            .expect("deletar de novo não falha");
    }

    #[test]
    fn ferramenta_desconhecida_no_banco_gera_erro() {
        let store = Store::open_in_memory().expect("abre o banco");
        let agente = agente_completo("Dev");
        store.save_agent(&agente).expect("salva");
        store
            .conexao()
            .execute(
                "UPDATE agents SET tool = 'gpt' WHERE id = ?1",
                [agente.id.0.as_str()],
            )
            .expect("adultera a linha");

        let erro = store.get_agent(&agente.id).expect_err("deve falhar");
        assert!(matches!(
            erro,
            StoreError::ValorInvalido { campo: "tool", .. }
        ));
    }
}
