//! Projetos e editor de texto (Plano 1, passos 1.7 e gestão de projetos).
//!
//! O usuário abre ou cria um projeto (um diretório de trabalho). Arquivos são abertos e salvos
//! dentro da raiz do projeto, e o terminal passa a iniciar nessa mesma pasta.
//! Editor completo com highlight e LSP fica para a Fase 2.

use std::fs;
use std::path::PathBuf;

use gpui::{
    div, prelude::*, rgb, Context, Entity, EventEmitter, PathPromptOptions, Render, Subscription,
    Window,
};
use gpui_component::button::{Button, ButtonVariants};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::IconName;

use agork_core::Project;

/// Emitido quando o projeto aberto muda (ou é fechado, com `None`).
#[derive(Clone)]
pub struct ProjectChanged(pub Option<Project>);

pub struct EditorPanel {
    project: Option<Project>,
    new_project_name: Entity<InputState>,
    path: Entity<InputState>,
    body: Entity<InputState>,
    file: Option<PathBuf>,
    dirty: bool,
    status: String,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<ProjectChanged> for EditorPanel {}

impl EditorPanel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let new_project_name =
            cx.new(|cx| InputState::new(window, cx).placeholder("Nome do novo projeto"));
        let path =
            cx.new(|cx| InputState::new(window, cx).placeholder("Caminho relativo ao projeto"));
        let body = cx.new(|cx| {
            InputState::new(window, cx)
                .multi_line(true)
                .placeholder("Abra um arquivo do projeto")
        });

        let subscriptions =
            vec![
                cx.subscribe_in(&body, window, |this, _, event: &InputEvent, _, cx| {
                    if let InputEvent::Change = event {
                        this.dirty = true;
                        cx.notify();
                    }
                }),
            ];

        Self {
            project: None,
            new_project_name,
            path,
            body,
            file: None,
            dirty: false,
            status: "Abra ou crie um projeto para começar".into(),
            _subscriptions: subscriptions,
        }
    }

    /// Pede ao usuário uma pasta existente e a abre como projeto.
    fn open_project_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Abrir projeto".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update_in(cx, |this, window, cx| match Project::open(&path) {
                Ok(project) => this.set_project(project, window, cx),
                Err(error) => {
                    this.status = format!("Não foi possível abrir o projeto: {error}");
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Usa o nome digitado e pede a pasta-pai onde o projeto será criado.
    fn create_project_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.new_project_name.read(cx).value().trim().to_string();
        if name.is_empty() {
            self.status = "Digite um nome para o novo projeto".into();
            cx.notify();
            return;
        }
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Criar projeto aqui".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else {
                return;
            };
            let Some(parent) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update_in(cx, |this, window, cx| {
                match Project::create(&parent, &name) {
                    Ok(project) => {
                        this.new_project_name
                            .update(cx, |state, cx| state.set_value("", window, cx));
                        this.set_project(project, window, cx);
                    }
                    Err(error) => {
                        this.status = format!("Não foi possível criar o projeto: {error}");
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    fn set_project(&mut self, project: Project, window: &mut Window, cx: &mut Context<Self>) {
        self.status = format!("Projeto aberto: {}", project.name);
        self.file = None;
        self.dirty = false;
        self.body
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.path
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.project = Some(project.clone());
        cx.emit(ProjectChanged(Some(project)));
        cx.notify();
    }

    fn open_from_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(project) = self.project.clone() else {
            self.status = "Abra ou crie um projeto antes de abrir arquivos".into();
            cx.notify();
            return;
        };
        let raw = self.path.read(cx).value().to_string();
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            self.status = "Informe um caminho relativo ao projeto".into();
            cx.notify();
            return;
        }
        match project.resolve(trimmed) {
            Ok(path) => self.open_path(path, window, cx),
            Err(error) => {
                self.status = error.to_string();
                cx.notify();
            }
        }
    }

    fn open_path(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        match fs::read_to_string(&path) {
            Ok(text) => {
                self.body
                    .update(cx, |state, cx| state.set_value(text, window, cx));
                if let Some(project) = &self.project {
                    let relative = project.display_path(&path);
                    self.path
                        .update(cx, |state, cx| state.set_value(relative, window, cx));
                }
                self.status = format!("Aberto: {}", path.display());
                self.file = Some(path);
                self.dirty = false;
            }
            Err(error) => {
                self.status = format!("Erro ao abrir: {error}");
            }
        }
        cx.notify();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.file.clone() else {
            self.status = "Abra um arquivo antes de salvar".into();
            cx.notify();
            return;
        };
        let text = self.body.read(cx).value().to_string();
        match fs::write(&path, text) {
            Ok(()) => {
                self.dirty = false;
                self.status = format!("Salvo: {}", path.display());
            }
            Err(error) => {
                self.status = format!("Erro ao salvar: {error}");
            }
        }
        cx.notify();
    }
}

impl Render for EditorPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let marker = if self.dirty { " • não salvo" } else { "" };
        let project_label = match &self.project {
            Some(project) => format!("Projeto: {}", project.name),
            None => "Nenhum projeto aberto".to_string(),
        };

        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_2()
            .p_2()
            .bg(rgb(0x0f172a))
            .border_l_1()
            .border_color(rgb(0x1f2937))
            .text_color(rgb(0xe5e7eb))
            .child(
                div()
                    .text_sm()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(project_label),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        Button::new("project-open")
                            .icon(IconName::FolderOpen)
                            .tooltip("Abrir projeto")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_project_dialog(window, cx)
                            })),
                    )
                    .child(div().flex_1().child(Input::new(&self.new_project_name)))
                    .child(
                        Button::new("project-create")
                            .icon(IconName::Plus)
                            .tooltip("Criar projeto com este nome")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.create_project_dialog(window, cx)
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(div().flex_1().child(Input::new(&self.path)))
                    .child(
                        Button::new("editor-open")
                            .icon(IconName::File)
                            .tooltip("Abrir arquivo")
                            .on_click(
                                cx.listener(|this, _, window, cx| this.open_from_field(window, cx)),
                            ),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .child(Input::new(&self.body).h_full()),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(0x9ca3af))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(format!("{}{}", self.status, marker)),
                    )
                    .child(
                        Button::new("editor-save")
                            .icon(IconName::Check)
                            .tooltip("Salvar arquivo")
                            .primary()
                            .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
                    ),
            )
    }
}
