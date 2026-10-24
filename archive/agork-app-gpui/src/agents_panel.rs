//! Gerenciador de agentes e configurações (Plano 5). Vive na aba "Agentes" do painel direito.
//!
//! Regras (decididas pelo usuário): o papel é obrigatório; o usuário pode salvar um agente
//! incompleto, mas ele só entra em workflow depois de completo; o limite de agentes (padrão 10)
//! é configurável, e reduzir o limite não apaga agentes.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use agork_core::{Agent, AgentId, AgentLimit, PermissionMode, Tool};
use agork_store::Store;
use gpui::{div, prelude::*, px, rgb, Context, Entity, EventEmitter, SharedString, Window};
use gpui_component::button::{Button, ButtonVariants};
use gpui_component::input::{Input, InputState};
use gpui_component::{Disableable, IconName};

/// Emitido quando a lista de agentes muda (criar, editar ou excluir).
#[derive(Clone)]
pub struct AgentsChanged;

/// Rascunho do agente em edição.
struct Draft {
    id: AgentId,
    is_new: bool,
}

pub struct AgentsPanel {
    store: Rc<RefCell<Store>>,
    /// Caminho do banco, exibido quando houve falha ao abrir o arquivo.
    storage_warning: Option<String>,
    agents: Vec<Agent>,
    limit: AgentLimit,
    draft: Option<Draft>,
    name: Entity<InputState>,
    role: Entity<InputState>,
    model: Entity<InputState>,
    skills: Entity<InputState>,
    tool: Option<Tool>,
    permission: PermissionMode,
    limit_input: Entity<InputState>,
    status: String,
}

impl EventEmitter<AgentsChanged> for AgentsPanel {}

impl AgentsPanel {
    /// Usa o banco compartilhado do aplicativo. `storage_warning` aparece no topo do painel.
    pub fn new(
        store: Rc<RefCell<Store>>,
        storage_warning: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut panel = Self {
            store,
            storage_warning,
            agents: Vec::new(),
            limit: AgentLimit::default(),
            draft: None,
            name: cx.new(|cx| InputState::new(window, cx).placeholder("Nome do agente")),
            role: cx.new(|cx| {
                InputState::new(window, cx)
                    .multi_line(true)
                    .placeholder("Papel do agente (ex.: Manager, Developer, Revisor). Obrigatório.")
            }),
            model: cx
                .new(|cx| InputState::new(window, cx).placeholder("Modelo (ex.: claude-opus-5-5)")),
            skills: cx
                .new(|cx| InputState::new(window, cx).placeholder("Skills, separadas por vírgula")),
            tool: None,
            permission: PermissionMode::default(),
            limit_input: cx.new(|cx| InputState::new(window, cx).placeholder("Limite de agentes")),
            status: String::new(),
        };
        panel.reload(window, cx);
        panel
    }

    /// Agentes atuais, na ordem do banco. Usado pelo canvas e pela sidebar.
    pub fn agents(&self) -> &[Agent] {
        &self.agents
    }

    fn reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.store.borrow().list_agents() {
            Ok(agents) => self.agents = agents,
            Err(error) => self.status = format!("Não foi possível ler os agentes: {error}"),
        }
        match self.store.borrow().agent_limit() {
            Ok(limit) => {
                self.limit = limit;
                let texto = limit.get().to_string();
                self.limit_input
                    .update(cx, |state, cx| state.set_value(texto, window, cx));
            }
            Err(error) => self.status = format!("Não foi possível ler o limite: {error}"),
        }
        cx.emit(AgentsChanged);
        cx.notify();
    }

    fn start_new(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(error) = self.limit.check_can_add(self.agents.len()) {
            self.status = error.to_string();
            cx.notify();
            return;
        }
        let agent = Agent::new("");
        self.draft = Some(Draft {
            id: agent.id.clone(),
            is_new: true,
        });
        self.fill_form(&agent, window, cx);
        // Novo agente começa com os padrões configurados na tela de configurações.
        if let Ok(padroes) = self.store.borrow().agent_defaults() {
            self.tool = padroes.tool;
            self.permission = padroes.permission;
        }
        self.status = "Novo agente: preencha o papel, a ferramenta e o modelo".into();
        cx.notify();
    }

    fn open_agent(&mut self, id: &AgentId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(agent) = self.agents.iter().find(|agent| &agent.id == id).cloned() else {
            return;
        };
        self.draft = Some(Draft {
            id: agent.id.clone(),
            is_new: false,
        });
        self.fill_form(&agent, window, cx);
        self.status = String::new();
        cx.notify();
    }

    fn fill_form(&mut self, agent: &Agent, window: &mut Window, cx: &mut Context<Self>) {
        let skills = agent.skills.join(", ");
        self.name.update(cx, |state, cx| {
            state.set_value(agent.name.clone(), window, cx)
        });
        self.role.update(cx, |state, cx| {
            state.set_value(agent.role.clone(), window, cx)
        });
        self.model.update(cx, |state, cx| {
            state.set_value(agent.model.clone(), window, cx)
        });
        self.skills
            .update(cx, |state, cx| state.set_value(skills, window, cx));
        self.tool = agent.tool;
        self.permission = agent.permission;
    }

    fn read_form(&self, id: AgentId, cx: &Context<Self>) -> Agent {
        let skills = self
            .skills
            .read(cx)
            .value()
            .split(',')
            .map(|skill| skill.trim().to_string())
            .filter(|skill| !skill.is_empty())
            .collect();
        Agent {
            id,
            name: self.name.read(cx).value().trim().to_string(),
            role: self.role.read(cx).value().trim().to_string(),
            tool: self.tool,
            model: self.model.read(cx).value().trim().to_string(),
            skills,
            permission: self.permission,
        }
    }

    fn save_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(draft) = self.draft.as_ref() else {
            return;
        };
        let (id, is_new) = (draft.id.clone(), draft.is_new);

        if is_new {
            if let Err(error) = self.limit.check_can_add(self.agents.len()) {
                self.status = error.to_string();
                cx.notify();
                return;
            }
        }

        let agent = self.read_form(id, cx);
        if agent.name.is_empty() {
            self.status = "Dê um nome ao agente".into();
            cx.notify();
            return;
        }

        let resultado = self.store.borrow().save_agent(&agent);
        match resultado {
            Ok(()) => {
                let faltando = agent.issues();
                self.status = if faltando.is_empty() {
                    "Agente salvo".into()
                } else {
                    let lista: Vec<String> = faltando.iter().map(ToString::to_string).collect();
                    format!(
                        "Salvo, mas incompleto ({}). Não entra em workflow até completar.",
                        lista.join(", ")
                    )
                };
                self.draft = Some(Draft {
                    id: agent.id.clone(),
                    is_new: false,
                });
                self.reload(window, cx);
            }
            Err(error) => {
                self.status = format!("Não foi possível salvar: {error}");
                cx.notify();
            }
        }
    }

    fn delete_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(draft) = self.draft.take() else {
            return;
        };
        if !draft.is_new {
            if let Err(error) = self.store.borrow().delete_agent(&draft.id) {
                self.status = format!("Não foi possível excluir: {error}");
                cx.notify();
                return;
            }
        }
        self.status = "Agente excluído".into();
        self.reload(window, cx);
    }

    fn save_limit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let texto = self.limit_input.read(cx).value().trim().to_string();
        let numero: usize = match texto.parse() {
            Ok(numero) => numero,
            Err(_) => {
                self.status = "O limite deve ser um número".into();
                cx.notify();
                return;
            }
        };
        match AgentLimit::new(numero) {
            Ok(limit) => {
                let resultado = self.store.borrow().set_agent_limit(limit);
                match resultado {
                    Ok(()) => {
                        self.status = if self.agents.len() > limit.get() {
                            format!(
                            "Limite salvo. Há {} agentes, acima de {}: não é possível criar novos até a quantidade cair. Nenhum agente foi removido.",
                            self.agents.len(),
                            limit.get()
                        )
                        } else {
                            format!("Limite salvo: {}", limit.get())
                        };
                        self.reload(window, cx);
                    }
                    Err(error) => {
                        self.status = format!("Não foi possível salvar o limite: {error}");
                        cx.notify();
                    }
                }
            }
            Err(error) => {
                self.status = error.to_string();
                cx.notify();
            }
        }
    }

    fn set_tool(&mut self, tool: Tool, cx: &mut Context<Self>) {
        self.tool = Some(tool);
        cx.notify();
    }

    fn set_permission(&mut self, permission: PermissionMode, cx: &mut Context<Self>) {
        self.permission = permission;
        cx.notify();
    }

    fn render_list(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let limite_atingido = self.limit.check_can_add(self.agents.len()).is_err();

        let rows = self.agents.iter().map(|agent| {
            let id = agent.id.clone();
            let ativo = self
                .draft
                .as_ref()
                .is_some_and(|draft| draft.id == agent.id);
            let completo = agent.is_complete();
            let ferramenta = agent
                .tool
                .map_or("sem ferramenta".to_string(), |tool| tool.to_string());
            div()
                .id(SharedString::from(format!("agent-{}", agent.id.0)))
                .px_2()
                .py_1()
                .rounded_md()
                .flex()
                .flex_col()
                .bg(if ativo { rgb(0x1e3a8a) } else { rgb(0x111827) })
                .cursor_pointer()
                .child(
                    div()
                        .text_sm()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(agent.name.clone()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(if completo { 0x9ca3af } else { 0xfbbf24 }))
                        .child(if completo {
                            ferramenta
                        } else {
                            format!("{ferramenta} · incompleto")
                        }),
                )
                .on_click(cx.listener(move |this, _, window, cx| this.open_agent(&id, window, cx)))
        });

        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_sm().child("Agentes"))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().text_xs().text_color(rgb(0x9ca3af)).child(format!(
                                "{} / {}",
                                self.agents.len(),
                                self.limit.get()
                            )))
                            .child(
                                Button::new("agent-new")
                                    .icon(IconName::Plus)
                                    .tooltip("Novo agente")
                                    .disabled(limite_atingido)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.start_new(window, cx)
                                    })),
                            ),
                    ),
            )
            .children(rows)
    }

    fn render_form(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(draft) = self.draft.as_ref() else {
            return div()
                .text_xs()
                .text_color(rgb(0x6b7280))
                .child("Selecione um agente ou crie um novo.")
                .into_any_element();
        };
        let is_new = draft.is_new;

        let tool_buttons = Tool::ALL.into_iter().map(|tool| {
            let button = Button::new(tool.as_str()).label(tool.to_string());
            let button = if self.tool == Some(tool) {
                button.primary()
            } else {
                button
            };
            button.on_click(cx.listener(move |this, _, _, cx| this.set_tool(tool, cx)))
        });

        let permission_buttons = [
            (PermissionMode::Plan, "Plano"),
            (PermissionMode::AcceptEdits, "Editar"),
            (PermissionMode::Auto, "Auto"),
        ]
        .into_iter()
        .map(|(mode, label)| {
            let button = Button::new(mode.as_str()).label(label);
            let button = if self.permission == mode {
                button.primary()
            } else {
                button
            };
            button.on_click(cx.listener(move |this, _, _, cx| this.set_permission(mode, cx)))
        });

        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().text_sm().child(if is_new {
                "Novo agente"
            } else {
                "Editar agente"
            }))
            .child(Input::new(&self.name))
            .child(div().text_xs().text_color(rgb(0x9ca3af)).child("Papel"))
            .child(div().h(px(96.0)).child(Input::new(&self.role).h_full()))
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(0x9ca3af))
                    .child("Ferramenta"),
            )
            .child(div().flex().flex_wrap().gap_1().children(tool_buttons))
            .child(Input::new(&self.model))
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(0x9ca3af))
                    .child("Modo de permissão"),
            )
            .child(div().flex().gap_1().children(permission_buttons))
            .child(Input::new(&self.skills))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("agent-delete")
                            .icon(IconName::Delete)
                            .tooltip(if is_new {
                                "Descartar rascunho"
                            } else {
                                "Excluir agente"
                            })
                            .on_click(
                                cx.listener(|this, _, window, cx| this.delete_draft(window, cx)),
                            ),
                    )
                    .child(
                        Button::new("agent-save")
                            .icon(IconName::Check)
                            .tooltip("Salvar agente")
                            .primary()
                            .on_click(
                                cx.listener(|this, _, window, cx| this.save_draft(window, cx)),
                            ),
                    ),
            )
            .into_any_element()
    }

    fn render_settings(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().text_sm().child("Configurações"))
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(0x9ca3af))
                    .child("Limite de agentes (padrão 10, de 1 a 500)"),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(div().flex_1().child(Input::new(&self.limit_input)))
                    .child(
                        Button::new("limit-save")
                            .icon(IconName::Check)
                            .tooltip("Salvar limite")
                            .on_click(
                                cx.listener(|this, _, window, cx| this.save_limit(window, cx)),
                            ),
                    ),
            )
    }
}

impl Render for AgentsPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let aviso = self.storage_warning.clone();
        div()
            .id("agents-panel")
            .size_full()
            .p_3()
            .flex()
            .flex_col()
            .gap_3()
            .overflow_y_scroll()
            .text_color(rgb(0xe5e7eb))
            .children(aviso.map(|texto| div().text_xs().text_color(rgb(0xfbbf24)).child(texto)))
            .child(self.render_list(cx))
            .child(self.render_form(cx))
            .child(div().h(px(1.0)).bg(rgb(0x1f2937)))
            .child(self.render_settings(cx))
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(0x9ca3af))
                    .child(self.status.clone()),
            )
    }
}

/// Abre o banco do agork em `~/.agork/agork.db`, compartilhado pelas telas. Se não for possível,
/// usa um banco em memória e devolve o aviso para a interface.
pub fn open_app_store() -> (Rc<RefCell<Store>>, Option<String>) {
    match open_store() {
        Ok(store) => (Rc::new(RefCell::new(store)), None),
        Err(detalhe) => (
            Rc::new(RefCell::new(
                Store::open_in_memory().expect("banco em memória sempre abre"),
            )),
            Some(format!(
                "Banco indisponível, usando memória temporária: {detalhe}"
            )),
        ),
    }
}

/// Caminho do banco do agork: `~/.agork/agork.db`. Cria a pasta se não existir.
fn open_store() -> Result<Store, String> {
    let home = std::env::var_os("HOME").ok_or("variável HOME ausente")?;
    let pasta: PathBuf = PathBuf::from(home).join(".agork");
    std::fs::create_dir_all(&pasta).map_err(|error| error.to_string())?;
    Store::open(pasta.join("agork.db")).map_err(|error| error.to_string())
}
