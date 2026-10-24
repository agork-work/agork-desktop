//! Protótipo da Fase 1 (Plano 1): sidebar, canvas de nós arrastáveis, painel direito com editor
//! e terminal (este só aparece quando um agente solicita).

mod agents_panel;
mod editor;
mod run;
mod settings_view;
mod terminal;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use agents_panel::{open_app_store, AgentsChanged, AgentsPanel};
use agork_core::engine::{sequential_workflow, ApprovalDecision};
use agork_core::{AgentId, Tool};
use editor::{EditorPanel, ProjectChanged};
use gpui::{
    canvas, div, prelude::*, px, rgb, size, App, Application, Bounds, Context, Entity, FocusHandle,
    Hsla, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PathBuilder,
    Pixels, Point, SharedString, Subscription, Window, WindowBounds, WindowHandle, WindowOptions,
};
use gpui_component::button::{Button, ButtonVariants};
use gpui_component::input::{Input, InputState};
use gpui_component::{Disableable, IconName, Root};
use run::{RunSession, UiMsg};
use settings_view::{SettingsSection, SettingsView};
use terminal::{Snapshot, TermSize, TerminalSession, CELL_HEIGHT, CELL_WIDTH, REFRESH_INTERVAL};

/// Meio período do piscar do cursor, em milissegundos.
const CURSOR_BLINK_MS: u128 = 530;

const WINDOW_WIDTH: f32 = 1100.0;
const WINDOW_HEIGHT: f32 = 720.0;
const SIDEBAR_WIDTH: f32 = 240.0;
/// Largura do painel direito (editor e terminal).
const DOCK_WIDTH: f32 = 420.0;
const NODE_WIDTH: f32 = 200.0;
const NODE_HEIGHT: f32 = 64.0;
const TOPBAR_HEIGHT: f32 = 48.0;
/// Altura da barra de status inferior, onde ficam os botões de painel.
const STATUS_HEIGHT: f32 = 28.0;
/// Altura da barra de abas do painel direito (Editor e Terminal).
const TAB_BAR_HEIGHT: f32 = 32.0;

/// Quantidade de nós usada no teste de estresse do passo 1.8.
const STRESS_NODES: usize = 50;

struct Node {
    title: SharedString,
    /// Posição do canto superior esquerdo, em coordenadas da janela.
    position: Point<Pixels>,
    color: Hsla,
    /// Agente configurado que este nó representa (`None` só no teste de estresse).
    agent: Option<AgentId>,
}

/// Abas do painel direito.
#[derive(Clone, Copy, PartialEq, Eq)]
enum DockTab {
    Run,
    Editor,
    Terminal,
}

/// Abas do centro: canvas dos workflows ou tela de configurações.
#[derive(Clone, Copy, PartialEq, Eq)]
enum CenterTab {
    Canvas,
    Settings,
}

/// Painéis que o usuário liga e desliga pela barra de status.
#[derive(Clone, Copy)]
enum Panel {
    Sidebar,
    Dock,
}

struct CanvasView {
    nodes: Vec<Node>,
    edges: Vec<(usize, usize)>,
    /// Nó arrastado e a distância entre o ponteiro e a origem do nó.
    dragging: Option<(usize, Point<Pixels>)>,
    /// Sessão do shell. Só existe depois que um agente pede o terminal.
    terminal: Option<TerminalSession>,
    terminal_error: Option<String>,
    /// Se o terminal está visível na aba do painel direito (pedido por um agente).
    terminal_open: bool,
    /// Raiz do projeto aberto; o terminal inicia nela.
    project_root: Option<PathBuf>,
    terminal_focus: FocusHandle,
    editor: Entity<EditorPanel>,
    _editor_subscription: Subscription,
    /// Gerenciador de agentes e configurações (aba "Agentes" do painel direito).
    agents_panel: Entity<AgentsPanel>,
    settings_view: Entity<SettingsView>,
    center_tab: CenterTab,
    _agents_subscription: Subscription,
    /// Execução de pedido em andamento, se houver.
    run_session: Option<RunSession>,
    /// Histórico da aba "Execução".
    run_log: Vec<String>,
    /// Plano que aguarda aprovação do usuário.
    pending_plan: Option<String>,
    pedido_input: Entity<InputState>,
    feedback_input: Entity<InputState>,
    /// Modo de estresse: nós fixos de teste, sem sincronizar com os agentes salvos.
    stress: bool,
    dock_tab: DockTab,
    show_sidebar: bool,
    show_dock: bool,
    /// Nome do projeto aberto, exibido na barra superior.
    project_name: Option<String>,
    /// Tamanho útil da janela, atualizado a cada quadro para dimensionar o terminal.
    window_width: f32,
    window_height: f32,
    /// Medições de montagem de quadro, ativas só no modo de estresse (`AGORK_STRESS=1`).
    stats: Option<FrameStats>,
}

/// Acumula o tempo de montagem dos quadros e imprime um resumo a cada segundo.
struct FrameStats {
    window_start: Instant,
    frames: u32,
    total: Duration,
    worst: Duration,
}

impl FrameStats {
    fn new() -> Self {
        Self {
            window_start: Instant::now(),
            frames: 0,
            total: Duration::ZERO,
            worst: Duration::ZERO,
        }
    }

    fn record(&mut self, elapsed: Duration, nodes: usize, terminal_lines: usize) {
        self.frames += 1;
        self.total += elapsed;
        self.worst = self.worst.max(elapsed);

        let window = self.window_start.elapsed();
        if window >= Duration::from_secs(1) {
            let seconds = window.as_secs_f64();
            eprintln!(
                "[estresse] quadros/s={:.1} montagem média={:.2}ms pior={:.2}ms nós={} linhas_terminal={}",
                self.frames as f64 / seconds,
                self.total.as_secs_f64() * 1000.0 / self.frames as f64,
                self.worst.as_secs_f64() * 1000.0,
                nodes,
                terminal_lines,
            );
            *self = Self::new();
        }
    }
}

impl CanvasView {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let stress = std::env::var_os("AGORK_STRESS").is_some();
        // Abre o terminal na inicialização para testes; no uso normal ele só abre por pedido.
        let terminal_at_start = stress || env_flag("AGORK_TERMINAL");

        // Nós vêm dos agentes salvos (sincronizados abaixo); o estresse usa nós de teste.
        let nodes = if stress { stress_nodes() } else { Vec::new() };

        let edges = if stress {
            (0..nodes.len() - 1).map(|i| (i, i + 1)).collect()
        } else {
            Vec::new()
        };

        let (store, storage_warning) = open_app_store();
        let agents_panel =
            cx.new(|cx| AgentsPanel::new(store.clone(), storage_warning, window, cx));
        let settings_view = cx.new(|cx| SettingsView::new(store, agents_panel.clone(), window, cx));
        let agents_subscription = cx.subscribe(&agents_panel, |this, _, _: &AgentsChanged, cx| {
            this.sync_nodes(cx);
        });

        let editor = cx.new(|cx| EditorPanel::new(window, cx));
        // Ao trocar de projeto, o terminal (se aberto) reinicia dentro da pasta do projeto.
        let editor_subscription = cx.subscribe(&editor, |this, _, event: &ProjectChanged, cx| {
            this.project_name = event.0.as_ref().map(|project| project.name.clone());
            this.project_root = event.0.as_ref().map(|project| project.root.clone());
            this.restart_terminal(cx);
        });

        let mut view = Self {
            nodes,
            edges,
            dragging: None,
            terminal: None,
            terminal_error: None,
            terminal_open: false,
            project_root: None,
            terminal_focus: cx.focus_handle(),
            editor,
            _editor_subscription: editor_subscription,
            agents_panel,
            settings_view,
            center_tab: CenterTab::Canvas,
            _agents_subscription: agents_subscription,
            run_session: None,
            run_log: Vec::new(),
            pending_plan: None,
            pedido_input: cx.new(|cx| {
                InputState::new(window, cx).placeholder("Descreva o pedido para os agentes")
            }),
            feedback_input: cx.new(|cx| {
                InputState::new(window, cx).placeholder("Comentário para o agente (opcional)")
            }),
            stress,
            dock_tab: DockTab::Editor,
            show_sidebar: true,
            show_dock: true,
            project_name: None,
            window_width: WINDOW_WIDTH,
            window_height: WINDOW_HEIGHT,
            stats: stress.then(FrameStats::new),
        };

        view.sync_nodes(cx);
        if terminal_at_start {
            view.open_terminal(window, cx);
        } else if std::env::var("AGORK_CENTER").is_ok_and(|valor| valor == "settings") {
            view.center_tab = CenterTab::Settings;
        } else if std::env::var("AGORK_DOCK").is_ok_and(|valor| valor == "run") {
            view.dock_tab = DockTab::Run;
        }
        // Saída intensa no terminal para o teste de estresse.
        if stress {
            if let Some(terminal) = &view.terminal {
                terminal.write(&b"seq 1 300000\r"[..]);
            }
        }
        view
    }

    /// Recria os nós a partir dos agentes salvos. Quem já tinha posição no canvas mantém a posição.
    fn sync_nodes(&mut self, cx: &mut Context<Self>) {
        if self.stress {
            return;
        }
        let agents = self.agents_panel.read(cx).agents().to_vec();
        let antigos = std::mem::take(&mut self.nodes);
        self.nodes = agents
            .iter()
            .enumerate()
            .map(|(ordem, agent)| {
                let position = antigos
                    .iter()
                    .find(|node| node.agent.as_ref() == Some(&agent.id))
                    .map(|node| node.position)
                    .unwrap_or_else(|| grid_position(ordem));
                Node {
                    title: agent.name.clone().into(),
                    position,
                    color: tool_color(agent.tool),
                    agent: Some(agent.id.clone()),
                }
            })
            .collect();
        self.edges.clear();
        self.dragging = None;
        cx.notify();
    }

    /// Lê as mensagens da thread de execução e atualiza o histórico e a aprovação pendente.
    fn drain_run(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.run_session.as_ref() else {
            return;
        };
        let mensagens: Vec<UiMsg> = session.rx.try_iter().collect();
        if mensagens.is_empty() {
            return;
        }
        let mut terminou = false;
        for mensagem in mensagens {
            match mensagem {
                UiMsg::Log(linha) => self.push_log(linha),
                UiMsg::Approval(plano) => self.pending_plan = Some(plano),
                UiMsg::Done(texto) => {
                    self.push_log(texto);
                    terminou = true;
                }
            }
        }
        if terminou {
            self.run_session = None;
            self.pending_plan = None;
        }
        cx.notify();
    }

    fn push_log(&mut self, linha: String) {
        self.run_log.push(linha);
        if self.run_log.len() > 500 {
            self.run_log.drain(..100);
        }
    }

    /// Envia o pedido do campo: monta o workflow padrão dos agentes e inicia a execução.
    fn send_request(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dock_tab = DockTab::Run;
        self.show_dock = true;
        if self.run_session.is_some() {
            self.push_log("Já há uma execução em andamento".into());
            cx.notify();
            return;
        }
        let texto = self.pedido_input.read(cx).value().trim().to_string();
        if texto.is_empty() {
            cx.notify();
            return;
        }
        let agents = self.agents_panel.read(cx).agents().to_vec();
        if agents.is_empty() {
            self.push_log("Nenhum agente configurado. Crie agentes na aba Agentes.".into());
            cx.notify();
            return;
        }
        let workflow = sequential_workflow(&agents, "pedido");
        let pendencias = workflow.issues(&agents);
        if !pendencias.is_empty() {
            self.push_log(format!(
                "Não é possível executar: {} pendência(s) nos agentes. Complete-os na aba Agentes.",
                pendencias.len()
            ));
            cx.notify();
            return;
        }
        let Some(raiz) = self.project_root.clone() else {
            self.push_log("Abra um projeto antes de enviar pedidos".into());
            cx.notify();
            return;
        };
        self.push_log(format!("> {texto}"));
        self.run_session = Some(run::start(texto, workflow, agents, raiz));
        self.pedido_input
            .update(cx, |state, cx| state.set_value("", window, cx));
        cx.notify();
    }

    /// Aprova ou reprova o plano pendente e destrava a execução.
    fn decide(&mut self, aprovado: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(decisions) = self
            .run_session
            .as_ref()
            .map(|session| session.decisions.clone())
        else {
            return;
        };
        let decisao = if aprovado {
            ApprovalDecision::Approved
        } else {
            let feedback = self.feedback_input.read(cx).value().trim().to_string();
            ApprovalDecision::Rejected {
                feedback: if feedback.is_empty() {
                    "sem comentários".into()
                } else {
                    feedback
                },
            }
        };
        let registro = match &decisao {
            ApprovalDecision::Approved => "Plano aprovado".to_string(),
            ApprovalDecision::Rejected { feedback } => format!("Plano reprovado: {feedback}"),
        };
        let _ = decisions.send(decisao);
        self.pending_plan = None;
        self.feedback_input
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.push_log(registro);
        cx.notify();
    }

    fn cancel_run(&mut self, cx: &mut Context<Self>) {
        let esperando = self.pending_plan.is_some();
        if let Some(session) = self.run_session.as_ref() {
            run::cancel(session, esperando);
        }
        self.push_log("Cancelando a execução...".into());
        cx.notify();
    }

    /// Aba "Execução": histórico, plano para aprovação e campo do pedido.
    fn render_run(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let linhas = self.run_log.iter().map(|linha| {
            div()
                .text_sm()
                .text_color(rgb(0xd1d5db))
                .child(linha.clone())
        });
        let rodando = self.run_session.is_some();
        let plano = self.pending_plan.clone();

        div()
            .size_full()
            .p_3()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .id("run-log")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .children(linhas),
            )
            .children(plano.map(|texto| {
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_2()
                    .rounded_md()
                    .bg(rgb(0x111827))
                    .border_1()
                    .border_color(rgb(0xf59e0b))
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(0xfbbf24))
                            .child("Plano para aprovação"),
                    )
                    .child(
                        div()
                            .id("plano-texto")
                            .max_h(px(180.0))
                            .overflow_y_scroll()
                            .text_sm()
                            .child(texto),
                    )
                    .child(Input::new(&self.feedback_input))
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .child(
                                Button::new("plan-reject")
                                    .icon(IconName::Close)
                                    .tooltip("Reprovar com comentário")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.decide(false, window, cx)
                                    })),
                            )
                            .child(
                                Button::new("plan-approve")
                                    .icon(IconName::Check)
                                    .tooltip("Aprovar plano")
                                    .primary()
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.decide(true, window, cx)
                                    })),
                            ),
                    )
            }))
            .child(if rodando {
                div()
                    .flex()
                    .justify_end()
                    .child(
                        Button::new("run-cancel")
                            .icon(IconName::Close)
                            .tooltip("Cancelar execução")
                            .on_click(cx.listener(|this, _, _, cx| this.cancel_run(cx))),
                    )
                    .into_any_element()
            } else {
                div()
                    .flex()
                    .gap_2()
                    .child(div().flex_1().child(Input::new(&self.pedido_input)))
                    .child(
                        Button::new("run-send")
                            .icon(IconName::ArrowRight)
                            .tooltip("Enviar pedido")
                            .primary()
                            .on_click(
                                cx.listener(|this, _, window, cx| this.send_request(window, cx)),
                            ),
                    )
                    .into_any_element()
            })
    }

    /// Abre a tela de configurações no centro, numa seção específica.
    fn open_settings(&mut self, section: SettingsSection, cx: &mut Context<Self>) {
        self.center_tab = CenterTab::Settings;
        self.settings_view
            .update(cx, |view, cx| view.open_section(section, cx));
        cx.notify();
    }

    /// Pedido para mostrar o terminal (chamado quando um agente solicita um shell). Abre a aba
    /// Terminal do painel direito, iniciando o shell no projeto aberto na primeira vez.
    fn open_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.terminal_open = true;
        self.dock_tab = DockTab::Terminal;
        self.show_dock = true;
        if self.terminal.is_none() {
            self.spawn_terminal();
        }
        window.focus(&self.terminal_focus);
        cx.notify();
    }

    /// Esconde a aba do terminal. A sessão continua viva para o próximo pedido.
    fn close_terminal(&mut self, cx: &mut Context<Self>) {
        self.terminal_open = false;
        self.dock_tab = DockTab::Editor;
        cx.notify();
    }

    fn spawn_terminal(&mut self) {
        let size = terminal_size_for(self.window_height);
        match TerminalSession::spawn(size, self.project_root.clone()) {
            Ok(session) => {
                self.terminal = Some(session);
                self.terminal_error = None;
            }
            Err(error) => {
                self.terminal = None;
                self.terminal_error = Some(error.to_string());
            }
        }
    }

    /// Ao trocar de projeto, a sessão antiga é encerrada; se o terminal estiver aberto, outro
    /// começa na nova pasta. Se não estiver, a próxima abertura já usa a pasta nova.
    fn restart_terminal(&mut self, cx: &mut Context<Self>) {
        self.terminal = None;
        if self.terminal_open {
            self.spawn_terminal();
        }
        cx.notify();
    }

    /// Redimensiona o terminal para o espaço que ele ocupa agora.
    fn fit_terminal(&mut self) {
        let size = terminal_size_for(self.window_height);
        if let Some(terminal) = &mut self.terminal {
            terminal.resize(size);
        }
    }

    fn toggle(&mut self, panel: Panel, cx: &mut Context<Self>) {
        let flag = match panel {
            Panel::Sidebar => &mut self.show_sidebar,
            Panel::Dock => &mut self.show_dock,
        };
        *flag = !*flag;
        cx.notify();
    }

    fn on_mouse_down(&mut self, ix: usize, event: &MouseDownEvent, cx: &mut Context<Self>) {
        let origin = self.nodes[ix].position;
        self.dragging = Some((ix, point_sub(event.position, origin)));
        cx.notify();
    }

    fn on_mouse_move(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if let Some((ix, offset)) = self.dragging {
            self.nodes[ix].position = point_sub(event.position, offset);
            cx.notify();
        }
    }

    fn on_mouse_up(&mut self, _event: &MouseUpEvent, cx: &mut Context<Self>) {
        if self.dragging.take().is_some() {
            cx.notify();
        }
    }

    fn on_terminal_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        if let Some(terminal) = &self.terminal {
            if let Some(bytes) = terminal::keystroke_bytes(
                &keystroke.key,
                keystroke.key_char.as_deref(),
                keystroke.modifiers.control,
            ) {
                terminal.write(bytes);
                cx.notify();
            }
        }
    }
}

/// Grade de nós para o teste de estresse: 6 colunas, espalhadas pela área do canvas.
fn stress_nodes() -> Vec<Node> {
    (0..STRESS_NODES)
        .map(|i| Node {
            title: format!("Agente {:02}", i + 1).into(),
            position: point(250.0 + (i % 6) as f32 * 140.0, 40.0 + (i / 6) as f32 * 52.0),
            color: rgb(0x3b82f6).into(),
            agent: None,
        })
        .collect()
}

/// Variável de ambiente definida e não vazia (usada só para testes e demonstrações).
fn env_flag(nome: &str) -> bool {
    std::env::var_os(nome).is_some_and(|valor| !valor.is_empty())
}

/// Posição padrão de um agente novo: duas colunas, em ordem, dentro da área do canvas.
fn grid_position(ordem: usize) -> Point<Pixels> {
    let x = if ordem % 2 == 0 { 252.0 } else { 468.0 };
    let y = 100.0 + (ordem / 2) as f32 * 96.0;
    point(x, y)
}

/// Cor do nó conforme a ferramenta do agente.
fn tool_color(tool: Option<Tool>) -> Hsla {
    match tool {
        Some(Tool::ClaudeCode) => rgb(0xd97706).into(),
        Some(Tool::Codex) => rgb(0x10b981).into(),
        Some(Tool::Antigravity) => rgb(0x3b82f6).into(),
        Some(Tool::OpenCode) => rgb(0x8b5cf6).into(),
        Some(Tool::DeepSeek) => rgb(0x06b6d4).into(),
        None => rgb(0x6b7280).into(),
    }
}

/// Tamanho do terminal em linhas e colunas para a área do painel direito, dada a altura da janela.
fn terminal_size_for(window_height: f32) -> TermSize {
    let panel_height = window_height - TOPBAR_HEIGHT - STATUS_HEIGHT - TAB_BAR_HEIGHT;
    TermSize {
        lines: ((panel_height - 8.0) / CELL_HEIGHT).floor().max(1.0) as usize,
        columns: ((DOCK_WIDTH - 24.0) / CELL_WIDTH).floor().max(1.0) as usize,
    }
}

fn point(x: f32, y: f32) -> Point<Pixels> {
    Point::new(px(x), px(y))
}

fn point_sub(a: Point<Pixels>, b: Point<Pixels>) -> Point<Pixels> {
    Point::new(a.x - b.x, a.y - b.y)
}

fn center(position: Point<Pixels>) -> Point<Pixels> {
    Point::new(
        position.x + px(NODE_WIDTH / 2.0),
        position.y + px(NODE_HEIGHT / 2.0),
    )
}

impl Render for CanvasView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let started = Instant::now();
        self.drain_run(cx);
        let bounds = window.bounds();
        self.window_width = f32::from(bounds.size.width);
        self.window_height = f32::from(bounds.size.height);
        self.fit_terminal();

        // Arestas entre os centros dos nós, pintadas num único elemento de canvas.
        let edge_segments: Vec<(Point<Pixels>, Point<Pixels>)> = self
            .edges
            .iter()
            .map(|&(from, to)| {
                (
                    center(self.nodes[from].position),
                    center(self.nodes[to].position),
                )
            })
            .collect();

        let edges_layer = canvas(
            |_bounds, _window, _cx| (),
            move |_bounds, _, window, _cx| {
                for (start, end) in &edge_segments {
                    let mut builder = PathBuilder::stroke(px(2.0));
                    builder.move_to(*start);
                    builder.line_to(*end);
                    if let Ok(path) = builder.build() {
                        window.paint_path(path, rgb(0x9ca3af));
                    }
                }
            },
        )
        .absolute()
        .size_full();

        let nodes = self
            .nodes
            .iter()
            .enumerate()
            .map(|(ix, node)| {
                div()
                    .id(ix)
                    .absolute()
                    .left(node.position.x)
                    .top(node.position.y)
                    .w(px(NODE_WIDTH))
                    .h(px(NODE_HEIGHT))
                    .px_3()
                    .flex()
                    .items_center()
                    .gap_2()
                    .rounded_md()
                    .bg(rgb(0x1f2937))
                    .border_2()
                    .border_color(node.color)
                    .text_color(rgb(0xf9fafb))
                    .cursor_grab()
                    .child(div().size_3().rounded_full().bg(node.color))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(node.title.clone()),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event, _, cx| this.on_mouse_down(ix, event, cx)),
                    )
            })
            .collect::<Vec<_>>();

        let canvas_visible = self.center_tab == CenterTab::Canvas;
        let center_left = if self.show_sidebar {
            SIDEBAR_WIDTH
        } else {
            0.0
        };
        let center_right = if self.show_dock { DOCK_WIDTH } else { 0.0 };
        let center_tabs = Some(self.render_center_tabs(center_left, center_right, cx));
        let settings_area = (!canvas_visible).then(|| {
            div()
                .absolute()
                .top(px(TOPBAR_HEIGHT + TAB_BAR_HEIGHT))
                .left(px(center_left))
                .right(px(center_right))
                .bottom(px(STATUS_HEIGHT))
                .child(self.settings_view.clone())
        });

        let sidebar = self.show_sidebar.then(|| self.render_sidebar());
        let dock = self.show_dock.then(|| self.render_dock(window, cx));
        let topbar = self.render_topbar();
        let statusbar = self.render_statusbar(cx);

        let terminal_lines = self
            .terminal
            .as_ref()
            .map_or(0, |t| t.snapshot().lines.len());
        if let Some(stats) = &mut self.stats {
            stats.record(started.elapsed(), self.nodes.len(), terminal_lines);
        }

        div()
            .size_full()
            .relative()
            .bg(rgb(0x030712))
            .on_mouse_move(cx.listener(|this, event, _, cx| this.on_mouse_move(event, cx)))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, event, _, cx| this.on_mouse_up(event, cx)),
            )
            .children(canvas_visible.then_some(edges_layer))
            .children(if canvas_visible { nodes } else { Vec::new() })
            .children(center_tabs)
            .children(settings_area)
            .children(sidebar)
            .children(dock)
            .child(topbar)
            .child(statusbar)
    }
}

impl CanvasView {
    /// Abas do centro (Canvas e Configurações), na faixa logo abaixo da barra superior.
    fn render_center_tabs(
        &self,
        left: f32,
        right: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let aba = |id: &'static str,
                   icone: IconName,
                   rotulo: &'static str,
                   aba: CenterTab,
                   cx: &mut Context<Self>| {
            let ativa = self.center_tab == aba;
            div()
                .id(id)
                .h(px(TAB_BAR_HEIGHT))
                .px_3()
                .flex()
                .items_center()
                .gap_2()
                .text_sm()
                .border_b_2()
                .border_color(if ativa { rgb(0x3b82f6) } else { rgb(0x0b0f19) })
                .text_color(if ativa { rgb(0xf9fafb) } else { rgb(0x9ca3af) })
                .cursor_pointer()
                .child(gpui_component::Icon::new(icone).size_4())
                .child(rotulo)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.center_tab = aba;
                    cx.notify();
                }))
        };

        div()
            .absolute()
            .top(px(TOPBAR_HEIGHT))
            .left(px(left))
            .right(px(right))
            .h(px(TAB_BAR_HEIGHT))
            .flex()
            .items_end()
            .bg(rgb(0x0b0f19))
            .border_b_1()
            .border_color(rgb(0x1f2937))
            .child(aba(
                "center-canvas",
                IconName::LayoutDashboard,
                "Canvas",
                CenterTab::Canvas,
                cx,
            ))
            .child(aba(
                "center-settings",
                IconName::Settings,
                "Configurações",
                CenterTab::Settings,
                cx,
            ))
    }

    /// Barra superior: mostra o projeto aberto.
    fn render_topbar(&self) -> impl IntoElement {
        div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(px(48.0))
            .flex()
            .items_center()
            .bg(rgb(0x111111))
            .border_b_1()
            .border_color(rgb(0x242424))
            .child(
                div()
                    .w(px(SIDEBAR_WIDTH))
                    .h_full()
                    .px_3()
                    .flex()
                    .items_center()
                    .gap_2()
                    .border_r_1()
                    .border_color(rgb(0x242424))
                    .child(window_control("close", rgb(0xf87171)))
                    .child(window_control("minimize", rgb(0xfbbf24)))
                    .child(window_control("maximize", rgb(0x4ade80)))
                    .child(
                        Button::new("toggle-sidebar-top")
                            .icon(IconName::PanelLeft)
                            .tooltip("Mostrar ou ocultar a barra lateral")
                            .on_click(|_, _, _| {}),
                    )
                    .child(
                        Button::new("back")
                            .icon(IconName::ArrowLeft)
                            .tooltip("Voltar")
                            .disabled(true),
                    )
                    .child(
                        Button::new("forward")
                            .icon(IconName::ArrowRight)
                            .tooltip("Avançar")
                            .disabled(true),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .px_3()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                Button::new("new-session")
                                    .label("New session")
                                    .tooltip("Iniciar uma nova sessão")
                                    .disabled(true),
                            )
                            .child(div().text_sm().text_color(rgb(0x9ca3af)).child(
                                self.project_name.clone().unwrap_or_else(|| "Agork".into()),
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(
                                Button::new("chat-view")
                                    .icon(IconName::Inbox)
                                    .tooltip("Chat"),
                            )
                            .child(
                                Button::new("code-view")
                                    .icon(IconName::File)
                                    .tooltip("Código"),
                            ),
                    ),
            )
    }

    /// Barra de status inferior: sidebar à esquerda; painel direito e configurações à direita.
    fn render_statusbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .absolute()
            .bottom_0()
            .left_0()
            .right_0()
            .h(px(STATUS_HEIGHT))
            .px_2()
            .flex()
            .items_center()
            .justify_between()
            .bg(rgb(0x0b0f19))
            .border_t_1()
            .border_color(rgb(0x1f2937))
            .child(panel_button(
                "toggle-sidebar",
                IconName::PanelLeft,
                "Mostrar ou ocultar a barra lateral",
                self.show_sidebar,
                cx,
                Panel::Sidebar,
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        Button::new("toggle-terminal")
                            .icon(IconName::SquareTerminal)
                            .tooltip("Mostrar ou ocultar o terminal")
                            .map(|button| {
                                if self.terminal_open {
                                    button.primary()
                                } else {
                                    button
                                }
                            })
                            .on_click(cx.listener(|this, _, window, cx| {
                                if this.terminal_open {
                                    this.close_terminal(cx);
                                } else {
                                    this.open_terminal(window, cx);
                                }
                            })),
                    )
                    .child(panel_button(
                        "toggle-dock",
                        IconName::PanelRight,
                        "Mostrar ou ocultar o painel direito",
                        self.show_dock,
                        cx,
                        Panel::Dock,
                    ))
                    .child({
                        let button = Button::new("config")
                            .icon(IconName::Settings)
                            .tooltip("Configurações");
                        let button = if self.center_tab == CenterTab::Settings {
                            button.primary()
                        } else {
                            button
                        };
                        button.on_click(cx.listener(|this, _, _, cx| {
                            this.open_settings(SettingsSection::Profile, cx)
                        }))
                    }),
            )
    }

    /// Sidebar esquerda: navegação entre projetos, agentes, workflows e skills.
    fn render_sidebar(&self) -> impl IntoElement {
        div()
            .absolute()
            .left_0()
            .top(px(TOPBAR_HEIGHT))
            .bottom(px(STATUS_HEIGHT))
            .w(px(SIDEBAR_WIDTH))
            .p_3()
            .flex()
            .flex_col()
            .gap_3()
            .bg(rgb(0x111827))
            .text_color(rgb(0xe5e7eb))
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(0x9ca3af))
                    .child("Novo pedido"),
            )
            .child(
                div()
                    .h(px(32.0))
                    .px_2()
                    .flex()
                    .items_center()
                    .gap_2()
                    .rounded_md()
                    .bg(rgb(0x1c1c1c))
                    .border_1()
                    .border_color(rgb(0x303030))
                    .text_sm()
                    .text_color(rgb(0x8a8a8a))
                    .child(IconName::Search)
                    .child("Search"),
            )
            .child(
                Button::new("new-item")
                    .icon(IconName::Plus)
                    .label("New")
                    .w_full()
                    .on_click(|_, _, _| {}),
            )
            .child(section("Projetos", self.project_name.clone().into_iter()))
            .child(section(
                "Agentes",
                self.nodes.iter().map(|node| node.title.to_string()),
            ))
            .child(section("Workflows", std::iter::empty()))
            .child(section("Skills", std::iter::empty()))
    }

    /// Painel direito: abas Editor e Terminal. A aba do terminal só existe quando um agente
    /// pediu o terminal.
    fn render_dock(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let editor_active = self.dock_tab == DockTab::Editor;

        let mut tabs = div()
            .h(px(TAB_BAR_HEIGHT))
            .px_1()
            .flex()
            .items_center()
            .gap_1()
            .border_b_1()
            .border_color(rgb(0x1f2937))
            .child({
                let button = Button::new("dock-run")
                    .icon(IconName::Inbox)
                    .tooltip("Execução");
                let button = if self.dock_tab == DockTab::Run {
                    button.primary()
                } else {
                    button
                };
                button.on_click(cx.listener(|this, _, _, cx| {
                    this.dock_tab = DockTab::Run;
                    cx.notify();
                }))
            })
            .child({
                let button = Button::new("dock-editor")
                    .icon(IconName::File)
                    .tooltip("Editor");
                let button = if editor_active {
                    button.primary()
                } else {
                    button
                };
                button.on_click(cx.listener(|this, _, _, cx| {
                    this.dock_tab = DockTab::Editor;
                    cx.notify();
                }))
            });

        if self.terminal_open {
            let terminal_active = self.dock_tab == DockTab::Terminal;
            let button = Button::new("dock-terminal")
                .icon(IconName::SquareTerminal)
                .tooltip("Terminal");
            let button = if terminal_active {
                button.primary()
            } else {
                button
            };
            tabs = tabs
                .child(button.on_click(cx.listener(|this, _, window, cx| {
                    this.dock_tab = DockTab::Terminal;
                    window.focus(&this.terminal_focus);
                    cx.notify();
                })))
                .child(
                    Button::new("dock-terminal-close")
                        .icon(IconName::Close)
                        .tooltip("Fechar o terminal")
                        .on_click(cx.listener(|this, _, _, cx| this.close_terminal(cx))),
                );
        }

        let content = match self.dock_tab {
            DockTab::Run => self.render_run(cx).into_any_element(),
            DockTab::Editor => self.editor.clone().into_any_element(),
            DockTab::Terminal => self.render_terminal(window, cx).into_any_element(),
        };

        div()
            .absolute()
            .top(px(TOPBAR_HEIGHT))
            .right_0()
            .bottom(px(STATUS_HEIGHT))
            .w(px(DOCK_WIDTH))
            .flex()
            .flex_col()
            .bg(rgb(0x0f172a))
            .border_l_1()
            .border_color(rgb(0x1f2937))
            .text_color(rgb(0xe5e7eb))
            .child(tabs)
            .child(div().flex_1().min_h_0().child(content))
    }

    /// Conteúdo da aba do terminal: linhas do shell, com foco e cursor.
    fn render_terminal(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.terminal_focus.is_focused(window);

        let body = match (&self.terminal, &self.terminal_error) {
            (Some(terminal), _) => {
                let blink_on = focused && cursor_visible_phase();
                let snapshot = terminal.snapshot();
                let cursor = if blink_on { snapshot.cursor } else { None };
                div()
                    .flex()
                    .flex_col()
                    .font_family("Menlo")
                    .text_size(px(13.0))
                    .text_color(rgb(0xd1d5db))
                    .children(
                        render_lines(snapshot, cursor)
                            .into_iter()
                            .map(|row| div().h(px(CELL_HEIGHT)).whitespace_nowrap().child(row)),
                    )
            }
            (None, Some(error)) => div()
                .p_2()
                .text_color(rgb(0xf87171))
                .child(format!("Não foi possível iniciar o terminal: {error}")),
            (None, None) => div(),
        };

        div()
            .size_full()
            .px_3()
            .overflow_hidden()
            .bg(rgb(0x0b0f19))
            .track_focus(&self.terminal_focus)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, _| window.focus(&this.terminal_focus)),
            )
            .on_key_down(cx.listener(|this, event, _, cx| this.on_terminal_key(event, cx)))
            .child(body)
    }
}

fn window_control(id: &'static str, color: impl Into<gpui::Hsla>) -> impl IntoElement {
    div()
        .id(id)
        .size(px(13.0))
        .rounded_full()
        .bg(color.into())
        .border_1()
        .border_color(rgb(0x555555))
}

/// Botão de painel da barra de status, destacado quando o painel está visível.
fn panel_button(
    id: &'static str,
    icon: IconName,
    tooltip: &'static str,
    active: bool,
    cx: &mut Context<CanvasView>,
    panel: Panel,
) -> impl IntoElement {
    let button = Button::new(id).icon(icon).tooltip(tooltip);
    let button = if active { button.primary() } else { button };
    button.on_click(cx.listener(move |this, _, _, cx| this.toggle(panel, cx)))
}

/// Título e linhas de uma seção da sidebar.
fn section(title: &'static str, rows: impl Iterator<Item = String>) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(div().text_xs().text_color(rgb(0x6b7280)).child(title))
        .children(rows.map(|row| {
            div()
                .text_sm()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(row)
        }))
}

/// Fase do piscar do cursor: visível na primeira metade de cada período.
fn cursor_visible_phase() -> bool {
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    (millis / CURSOR_BLINK_MS) % 2 == 0
}

/// Monta cada linha; a célula do cursor, quando presente, vira um bloco com o caractere invertido.
fn render_lines(snapshot: Snapshot, cursor: Option<(usize, usize)>) -> Vec<gpui::Div> {
    snapshot
        .lines
        .into_iter()
        .enumerate()
        .map(|(row, line)| match cursor {
            Some((cursor_row, column)) if cursor_row == row => {
                let chars: Vec<char> = line.chars().collect();
                let before: String = chars.iter().take(column).collect();
                let under = chars.get(column).copied().unwrap_or(' ');
                let after: String = chars.iter().skip(column + 1).collect();
                div()
                    .flex()
                    .child(before)
                    .child(
                        div()
                            .w(px(CELL_WIDTH))
                            .bg(rgb(0xd1d5db))
                            .text_color(rgb(0x0b0f19))
                            .child(under.to_string()),
                    )
                    .child(after)
            }
            _ => div().child(line),
        })
        .collect()
}

fn main() {
    Application::new()
        .with_assets(gpui_component_assets::Assets)
        .run(|cx: &mut App| {
            gpui_component::init(cx);

            let bounds = Bounds::centered(None, size(px(WINDOW_WIDTH), px(WINDOW_HEIGHT)), cx);
            let handle: WindowHandle<Root> = cx
                .open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(bounds)),
                        ..Default::default()
                    },
                    |window, cx| {
                        let view = cx.new(|cx| CanvasView::new(window, cx));
                        cx.new(|cx| Root::new(view, window, cx))
                    },
                )
                .expect("falha ao abrir a janela principal");

            // Atualiza a tela enquanto o shell produz saída.
            cx.spawn(async move |cx| loop {
                cx.background_executor().timer(REFRESH_INTERVAL).await;
                if handle.update(cx, |_, _, cx| cx.notify()).is_err() {
                    break;
                }
            })
            .detach();

            cx.activate(true);
        });
}
