//! Persistência de workflows na tabela `workflows`.
//!
//! Decisão desta fase: nós e arestas ficam em colunas JSON (`nodes` e `edges`). O workflow é
//! sempre lido e gravado inteiro, e o canvas trabalha com o documento completo, então uma
//! tabela de nós e outra de arestas só adicionariam junções sem ganho.
//! Por isso as referências a agentes dentro do JSON não são chaves estrangeiras: quem confere
//! se o agente existe e está completo é `Workflow::issues`.
//! A coluna `updated_at` (segundos desde a época) é preenchida pelo próprio SQLite a cada gravação.

use agork_core::{Edge, Node, Workflow};
use rusqlite::{params, OptionalExtension, Row};

use crate::{Store, StoreResult};

const COLUNAS: &str = "id, name, nodes, edges";

/// Linha crua da tabela, antes de virar `Workflow`.
struct LinhaWorkflow {
    id: String,
    name: String,
    nodes: String,
    edges: String,
}

impl LinhaWorkflow {
    fn do_banco(linha: &Row<'_>) -> rusqlite::Result<LinhaWorkflow> {
        Ok(LinhaWorkflow {
            id: linha.get("id")?,
            name: linha.get("name")?,
            nodes: linha.get("nodes")?,
            edges: linha.get("edges")?,
        })
    }

    fn para_workflow(self) -> StoreResult<Workflow> {
        let nodes: Vec<Node> = serde_json::from_str(&self.nodes)?;
        let edges: Vec<Edge> = serde_json::from_str(&self.edges)?;
        Ok(Workflow {
            id: self.id,
            name: self.name,
            nodes,
            edges,
        })
    }
}

impl Store {
    /// Grava o workflow. Se já existe outro com o mesmo id, substitui nome, nós e arestas.
    /// Não valida referências: isso é papel de `Workflow::issues`.
    pub fn save_workflow(&self, workflow: &Workflow) -> StoreResult<()> {
        let nodes = serde_json::to_string(&workflow.nodes)?;
        let edges = serde_json::to_string(&workflow.edges)?;
        self.conexao().execute(
            "INSERT INTO workflows (id, name, nodes, edges, updated_at)
             VALUES (?1, ?2, ?3, ?4, CAST(strftime('%s', 'now') AS INTEGER))
             ON CONFLICT(id) DO UPDATE SET
                 name = excluded.name,
                 nodes = excluded.nodes,
                 edges = excluded.edges,
                 updated_at = excluded.updated_at",
            params![workflow.id, workflow.name, nodes, edges],
        )?;
        Ok(())
    }

    /// Busca um workflow pelo id. `None` se não existir.
    pub fn get_workflow(&self, id: &str) -> StoreResult<Option<Workflow>> {
        let sql = format!("SELECT {COLUNAS} FROM workflows WHERE id = ?1");
        let linha = self
            .conexao()
            .query_row(&sql, [id], LinhaWorkflow::do_banco)
            .optional()?;
        linha.map(LinhaWorkflow::para_workflow).transpose()
    }

    /// Lista todos os workflows, ordenados pelo nome.
    pub fn list_workflows(&self) -> StoreResult<Vec<Workflow>> {
        let sql = format!("SELECT {COLUNAS} FROM workflows ORDER BY name COLLATE NOCASE, id");
        let mut consulta = self.conexao().prepare(&sql)?;
        let linhas = consulta
            .query_map([], LinhaWorkflow::do_banco)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        linhas
            .into_iter()
            .map(LinhaWorkflow::para_workflow)
            .collect()
    }

    /// Remove o workflow. Não falha se ele não existir.
    pub fn delete_workflow(&self, id: &str) -> StoreResult<()> {
        self.conexao()
            .execute("DELETE FROM workflows WHERE id = ?1", [id])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use agork_core::{AgentId, Condition, NodeId, NodeKind};

    use super::*;

    fn fluxo_com_ciclo() -> Workflow {
        let mut workflow = Workflow::new("Desenvolvimento");
        workflow.nodes.push(Node {
            id: NodeId("dev".into()),
            kind: NodeKind::Agent {
                agent: AgentId("agente-dev".into()),
            },
            position: (12.5, -4.0),
        });
        workflow.nodes.push(Node {
            id: NodeId("revisao".into()),
            kind: NodeKind::Agent {
                agent: AgentId("agente-revisor".into()),
            },
            position: (240.0, 0.25),
        });
        workflow.nodes.push(Node {
            id: NodeId("aprovacao".into()),
            kind: NodeKind::HumanApproval,
            position: (480.0, 0.0),
        });
        workflow.edges.push(Edge {
            from: NodeId("dev".into()),
            to: NodeId("revisao".into()),
            condition: Condition::Always,
            max_loops: None,
            when_contains: None,
        });
        workflow.edges.push(Edge {
            from: NodeId("revisao".into()),
            to: NodeId("dev".into()),
            condition: Condition::Rejected,
            max_loops: Some(3),
            when_contains: None,
        });
        workflow.edges.push(Edge {
            from: NodeId("revisao".into()),
            to: NodeId("aprovacao".into()),
            condition: Condition::Approved,
            max_loops: None,
            when_contains: None,
        });
        workflow
    }

    #[test]
    fn ida_e_volta_com_nos_e_arestas() {
        let store = Store::open_in_memory().expect("abre o banco");
        let workflow = fluxo_com_ciclo();
        store.save_workflow(&workflow).expect("salva");
        assert_eq!(
            store.get_workflow(&workflow.id).expect("lê"),
            Some(workflow)
        );
    }

    #[test]
    fn workflow_vazio_pode_ser_salvo() {
        let store = Store::open_in_memory().expect("abre o banco");
        let workflow = Workflow::new("Vazio");
        store.save_workflow(&workflow).expect("salva");
        assert_eq!(
            store.get_workflow(&workflow.id).expect("lê"),
            Some(workflow)
        );
    }

    #[test]
    fn salvar_duas_vezes_atualiza_o_workflow() {
        let store = Store::open_in_memory().expect("abre o banco");
        let mut workflow = fluxo_com_ciclo();
        store.save_workflow(&workflow).expect("primeira gravação");

        workflow.name = "Desenvolvimento v2".into();
        workflow.edges.pop();
        workflow.nodes.pop();
        store.save_workflow(&workflow).expect("segunda gravação");

        assert_eq!(
            store.list_workflows().expect("lista"),
            vec![workflow.clone()]
        );
        assert_eq!(
            store.get_workflow(&workflow.id).expect("lê"),
            Some(workflow)
        );
    }

    #[test]
    fn busca_de_id_inexistente_retorna_none() {
        let store = Store::open_in_memory().expect("abre o banco");
        assert_eq!(store.get_workflow("nao-existe").expect("lê"), None);
    }

    #[test]
    fn deletar_remove_o_workflow() {
        let store = Store::open_in_memory().expect("abre o banco");
        let workflow = fluxo_com_ciclo();
        store.save_workflow(&workflow).expect("salva");

        store.delete_workflow(&workflow.id).expect("deleta");
        assert_eq!(store.get_workflow(&workflow.id).expect("lê"), None);
        assert!(store.list_workflows().expect("lista").is_empty());

        store
            .delete_workflow(&workflow.id)
            .expect("deletar de novo não falha");
    }
}
