//! Tela de configurações (aba do centro). Seções em uma coluna à esquerda, como no Zed:
//! "Perfil" (nome do usuário) e "Agentes" (padrões para agentes novos e o gerenciador de agentes).

use std::cell::RefCell;
use std::rc::Rc;

use agork_core::{AgentDefaults, PermissionMode, Profile, Tool};
use agork_store::Store;
use gpui::{div, prelude::*, px, rgb, Context, Entity, Window};
use gpui_component::button::{Button, ButtonVariants};
use gpui_component::input::{Input, InputState};
use gpui_component::IconName;

use crate::agents_panel::AgentsPanel;

/// Seções da tela de configurações.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SettingsSection {
    Profile,
    Agents,
}

pub struct SettingsView {
    store: Rc<RefCell<Store>>,
    agents: Entity<AgentsPanel>,
    section: SettingsSection,
    name: Entity<InputState>,
    tool: Option<Tool>,
    permission: PermissionMode,
    status: String,
}

impl SettingsView {
    pub fn new(
        store: Rc<RefCell<Store>>,
        agents: Entity<AgentsPanel>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("Seu nome"));
        let mut view = Self {
            store,
            agents,
            section: SettingsSection::Profile,
            name,
            tool: None,
            permission: PermissionMode::default(),
            status: String::new(),
        };
        view.reload(window, cx);
        view
    }

    /// Abre a tela numa seção específica (ex.: "Agentes" ao clicar em um agente).
    pub fn open_section(&mut self, section: SettingsSection, cx: &mut Context<Self>) {
        self.section = section;
        cx.notify();
    }

    fn reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let perfil = self.store.borrow().profile();
        let padroes = self.store.borrow().agent_defaults();
        match (perfil, padroes) {
            (Ok(perfil), Ok(padroes)) => {
                self.name
                    .update(cx, |state, cx| state.set_value(perfil.name, window, cx));
                self.apply_defaults(padroes);
                self.status = String::new();
            }
            (Err(erro), _) | (_, Err(erro)) => {
                self.status = format!("Não foi possível ler as configurações: {erro}");
            }
        }
        cx.notify();
    }

    fn apply_defaults(&mut self, padroes: AgentDefaults) {
        self.tool = padroes.tool;
        self.permission = padroes.permission;
    }

    fn save_profile(&mut self, cx: &mut Context<Self>) {
        let name = self.name.read(cx).value().trim().to_string();
        if name.is_empty() {
            self.status = "Digite um nome".into();
            cx.notify();
            return;
        }
        self.status = match self.store.borrow().set_profile(&Profile { name }) {
            Ok(()) => "Perfil salvo".into(),
            Err(erro) => format!("Não foi possível salvar o perfil: {erro}"),
        };
        cx.notify();
    }

    fn save_defaults(&mut self, cx: &mut Context<Self>) {
        let padroes = AgentDefaults {
            tool: self.tool,
            permission: self.permission,
        };
        self.status = match self.store.borrow().set_agent_defaults(padroes) {
            Ok(()) => "Padrões salvos: valem para agentes novos".into(),
            Err(erro) => format!("Não foi possível salvar os padrões: {erro}"),
        };
        cx.notify();
    }

    fn set_tool(&mut self, tool: Tool, cx: &mut Context<Self>) {
        self.tool = Some(tool);
        cx.notify();
    }

    fn set_permission(&mut self, permission: PermissionMode, cx: &mut Context<Self>) {
        self.permission = permission;
        cx.notify();
    }

    fn render_nav(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let item = |id: &'static str,
                    icone: IconName,
                    rotulo: &'static str,
                    secao: SettingsSection,
                    cx: &mut Context<Self>| {
            let ativo = self.section == secao;
            div()
                .id(id)
                .h(px(30.0))
                .px_2()
                .flex()
                .items_center()
                .gap_2()
                .rounded_md()
                .text_sm()
                .bg(if ativo { rgb(0x1e293b) } else { rgb(0x0f172a) })
                .text_color(if ativo { rgb(0xf9fafb) } else { rgb(0x9ca3af) })
                .cursor_pointer()
                .child(gpui_component::Icon::new(icone).size_4())
                .child(rotulo)
                .on_click(cx.listener(move |this, _, _, cx| this.open_section(secao, cx)))
        };

        div()
            .w(px(180.0))
            .h_full()
            .p_2()
            .flex()
            .flex_col()
            .gap_1()
            .border_r_1()
            .border_color(rgb(0x1f2937))
            .bg(rgb(0x0f172a))
            .child(item(
                "settings-nav-profile",
                IconName::User,
                "Perfil",
                SettingsSection::Profile,
                cx,
            ))
            .child(item(
                "settings-nav-agents",
                IconName::Bot,
                "Agentes",
                SettingsSection::Agents,
                cx,
            ))
    }

    fn render_profile(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(div().text_sm().child("Perfil"))
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(0x9ca3af))
                    .child("Nome usado nas telas e nos registros"),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(div().flex_1().child(Input::new(&self.name)))
                    .child(
                        Button::new("profile-save")
                            .icon(IconName::Check)
                            .tooltip("Salvar perfil")
                            .primary()
                            .on_click(cx.listener(|this, _, _, cx| this.save_profile(cx))),
                    ),
            )
    }

    fn render_agents(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let ferramentas = Tool::ALL.into_iter().map(|tool| {
            let botao = Button::new(tool.as_str()).label(tool.to_string());
            let botao = if self.tool == Some(tool) {
                botao.primary()
            } else {
                botao
            };
            botao.on_click(cx.listener(move |this, _, _, cx| this.set_tool(tool, cx)))
        });

        let permissoes = [
            (PermissionMode::Plan, "Plano"),
            (PermissionMode::AcceptEdits, "Editar"),
            (PermissionMode::Auto, "Auto"),
        ]
        .into_iter()
        .map(|(modo, rotulo)| {
            let botao = Button::new(modo.as_str()).label(rotulo);
            let botao = if self.permission == modo {
                botao.primary()
            } else {
                botao
            };
            botao.on_click(cx.listener(move |this, _, _, cx| this.set_permission(modo, cx)))
        });

        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(div().text_sm().child("Padrões para agentes novos"))
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(0x9ca3af))
                    .child("Ferramenta"),
            )
            .child(div().flex().flex_wrap().gap_1().children(ferramentas))
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(0x9ca3af))
                    .child("Modo de permissão"),
            )
            .child(div().flex().gap_1().children(permissoes))
            .child(
                div().flex().justify_end().child(
                    Button::new("defaults-save")
                        .icon(IconName::Check)
                        .tooltip("Salvar padrões")
                        .primary()
                        .on_click(cx.listener(|this, _, _, cx| this.save_defaults(cx))),
                ),
            )
            .child(div().h(px(1.0)).bg(rgb(0x1f2937)))
            .child(self.agents.clone())
    }
}

impl Render for SettingsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let conteudo = match self.section {
            SettingsSection::Profile => self.render_profile(cx).into_any_element(),
            SettingsSection::Agents => self.render_agents(cx).into_any_element(),
        };

        div()
            .size_full()
            .flex()
            .bg(rgb(0x030712))
            .text_color(rgb(0xe5e7eb))
            .child(self.render_nav(cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .id("settings-content")
                            .flex_1()
                            .min_h_0()
                            .p_4()
                            .overflow_y_scroll()
                            .child(conteudo),
                    )
                    .child(
                        div()
                            .h(px(26.0))
                            .px_4()
                            .flex()
                            .items_center()
                            .text_xs()
                            .text_color(rgb(0x9ca3af))
                            .child(self.status.clone()),
                    ),
            )
    }
}
