//! Comandos de execução: iniciar, decidir plano, cancelar e terminal.

use super::*;
use serde::Serialize;
use tauri::Emitter;

fn inject_project_github_token(env: &mut crate::vault_env::ResolvedRunEnvironment, token: String) {
    if token.is_empty() {
        return;
    }
    if !env.secret_values.contains(&token) {
        env.secret_values.push(token.clone());
    }
    env.env_vars.insert("GITHUB_TOKEN".into(), token.clone());
    env.env_vars.insert("GH_TOKEN".into(), token);
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn start_run(
    app: AppHandle,
    state: State<'_, AppState>,
    request: String,
    selected_agent: Option<String>,
    chat_only: bool,
    plan_mode: bool,
    attachments: Vec<String>,
    thread_id: Option<String>,
    run_id: Option<String>,
    editor_mode: bool,
    editor_workspace_root: Option<String>,
    worktree_path: Option<String>,
    project_root: Option<String>,
) -> Result<(), ErroApp> {
    let mut pedido = request.trim().to_string();
    if pedido.is_empty() {
        return Err(ErroApp::new(
            "run.request_empty",
            "escreva o pedido antes de executar",
        ));
    }
    let rascunho_de_artifact = run_id
        .as_deref()
        .and_then(crate::artifact_run::pasta_de_rascunho);
    let cumprimento_simples = eh_cumprimento_simples(&pedido);
    let modo_conversa = chat_only || cumprimento_simples;
    if plan_mode && !modo_conversa {
        pedido.push_str(
            "\n\n[Modo Plano] Prepare um plano objetivo para aprovação antes de editar arquivos. Se precisar esclarecer requisitos, inicie com `[PERGUNTAS]`.",
        );
    }
    let selected_agent = if modo_conversa && selected_agent.is_none() {
        let store = bloquear(&state.store)?;
        let agentes = store.list_agents().map_err(erro_interno)?;
        let default_chat_agent = store
            .agent_defaults()
            .map_err(erro_interno)?
            .chat_agent_id
            .and_then(|id| {
                agentes
                    .iter()
                    .find(|agente| agente.id.0 == id)
                    .map(|agente| agente.id.0.clone())
            });
        if default_chat_agent.is_some() {
            default_chat_agent
        } else if agentes.len() == 1 {
            agentes.first().map(|agente| agente.id.0.clone())
        } else {
            None
        }
    } else {
        selected_agent
    };
    if chat_only && selected_agent.is_none() {
        return Err(ErroApp::new(
            "run.chat_needs_agent",
            "marque um agente com @ ou defina o agente padrão do chat em Configurações > Agentes",
        ));
    }
    let raiz = if let Some(wt_root) = worktree_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        // Executa diretamente na worktree da thread quando informada (#89).
        com_projeto(&state, |projeto| {
            run::run_snapshots::registered_worktree(&projeto.root, &PathBuf::from(wt_root))
                .map_err(|error| ErroApp::new("run.worktree_invalid", error))
        })?
    } else if let Some(workspace_root) = editor_workspace_root {
        let caminho = PathBuf::from(workspace_root)
            .canonicalize()
            .map_err(erro_interno)?;
        if !caminho.is_dir() {
            return Err(ErroApp::new(
                "editor.workspace_invalid",
                "a pasta do projeto do Editor não está disponível",
            ));
        }
        caminho
    } else if chat_only && editor_mode {
        // Sem projeto selecionado no Editor, mantenha a conversa numa pasta isolada;
        // nunca herde silenciosamente o projeto atualmente aberto no Agork.
        let agente = selected_agent
            .as_deref()
            .map(|id| {
                id.chars()
                    .filter(|char| char.is_ascii_alphanumeric() || *char == '-')
                    .collect::<String>()
            })
            .filter(|id| !id.is_empty())
            .unwrap_or_else(|| "sem-agente".to_owned());
        pasta_de_arquivos_de_chat()
            .ok_or_else(|| ErroApp::new("home.missing", "HOME não está definido"))?
            .join("agork-editor")
            .join(agente)
    } else if chat_only {
        // Use project instructions when a project is open; standalone chats keep a persistent
        // editable workspace and AGENTS.md for the selected agent.
        let projeto = {
            let guard = bloquear(&state.project)?;
            guard.as_ref().map(|projeto| projeto.root.clone())
        };
        match projeto {
            Some(projeto) => projeto,
            None => {
                let agente = selected_agent
                    .as_deref()
                    .map(|id| {
                        id.chars()
                            .filter(|char| char.is_ascii_alphanumeric() || *char == '-')
                            .collect::<String>()
                    })
                    .filter(|id| !id.is_empty())
                    .unwrap_or_else(|| "sem-agente".to_owned());
                pasta_de_arquivos_de_chat()
                    .ok_or_else(|| ErroApp::new("home.missing", "HOME não está definido"))?
                    .join(agente)
            }
        }
    } else {
        com_projeto(&state, |projeto| Ok(projeto.root.clone()))?
    };

    if !modo_conversa && !editor_mode {
        let project_root = bloquear(&state.project)?.as_ref().map(|p| p.root.clone());
        if let Some(project_root) = project_root {
            let project_root = project_root.to_string_lossy();
            let preferences = bloquear(&state.store)?
                .setting(&format!("quality.preferences:{project_root}"))
                .map_err(erro_interno)?
                .and_then(|raw| {
                    serde_json::from_str::<crate::quality_gate::QualityPreferences>(&raw).ok()
                })
                .unwrap_or_default();
            pedido.push_str(&crate::quality_gate::pr_agent_instructions(
                &project_root,
                &raiz,
                preferences.custom_checks,
            ));
        }
    }

    let configuracao_git_projeto = bloquear(&state.project)?
        .as_ref()
        .filter(|projeto| {
            projeto.root == raiz
                || worktree_path
                    .as_ref()
                    .is_some_and(|path| !path.trim().is_empty())
        })
        .and_then(|projeto| projeto.git_config.clone());
    if let Some(config) = &configuracao_git_projeto {
        let protocolo = config.protocol.as_deref().unwrap_or("global");
        let perfil = config.ssh_host.as_deref().unwrap_or("padrão do SSH");
        let chaves = if config.ssh_key_paths.is_empty() {
            "as chaves SSH padrão do usuário".to_owned()
        } else {
            config.ssh_key_paths.join(", ")
        };
        pedido.push_str(&format!(
            "\n\nConfiguração Git deste projeto: protocolo {protocolo}; perfil SSH {perfil}; identidades SSH selecionadas: {chaves}. Use essa configuração ao executar comandos Git. Ela está disponível aos processos deste projeto pelo ambiente do Git."
        ));
    }

    let (mut agentes, mut workflow) = {
        let chave_ativo = chave_do_workflow(&state, CHAVE_WORKFLOW_ATIVO)?;
        let chave_arestas = chave_do_workflow(&state, CHAVE_ARESTAS_WORKFLOW)?;
        let chave_ordem = chave_do_workflow(&state, CHAVE_ORDEM_WORKFLOW)?;
        let store = bloquear(&state.store)?;
        if modo_conversa || !plan_mode {
            let ordem = ordem_efetiva(&store, &chave_ordem)?;
            let mut agente = if let Some(id) = selected_agent {
                let agent_id = AgentId(id);
                store
                    .list_agents()
                    .map_err(erro_interno)?
                    .into_iter()
                    .find(|agente| agente.id == agent_id)
                    .ok_or_else(|| {
                        ErroApp::new("run.agent_gone", "o agente marcado com @ não existe mais")
                    })?
            } else {
                let candidatos = agentes_do_pedido_com_ordem(&store, &ordem)?;
                candidatos
                    .iter()
                    .find(|agente| agente.is_complete())
                    .cloned()
                    .or_else(|| candidatos.first().cloned())
                    .ok_or_else(|| {
                        ErroApp::new(
                            "run.no_agents",
                            "cadastre pelo menos um agente antes de executar",
                        )
                    })?
            };
            if !agente.is_complete() {
                return Err(ErroApp::new(
                    "run.agent_incomplete",
                    format!(
                        "configure o agente '{}' antes de usá-lo no chat",
                        agente.name
                    ),
                )
                .param("name", &agente.name));
            }
            if let Some(papel) = store
                .roles()
                .map_err(erro_interno)?
                .into_iter()
                .find(|papel| papel.name.trim().eq_ignore_ascii_case(agente.role.trim()))
            {
                for skill in papel.skills {
                    if !agente.skills.contains(&skill) {
                        agente.skills.push(skill);
                    }
                }
            }
            let mut workflow = Workflow::new("Conversa com agente");
            workflow.nodes.push(Node {
                id: NodeId("chat-agent".into()),
                kind: NodeKind::agent(agente.id.clone()),
                position: (0.0, 0.0),
            });
            (vec![agente], workflow)
        } else {
            let wf = garantir_workflow_migrado(&store, &chave_ativo, &chave_ordem, &chave_arestas)?
                .ok_or_else(|| {
                    ErroApp::new(
                        "workflow.no_active",
                        "selecione um workflow salvo antes de executar",
                    )
                })?;
            let papeis = store.roles().map_err(erro_interno)?;
            let agentes = store
                .list_agents()
                .map_err(erro_interno)?
                .into_iter()
                .map(|agente| agork_core::roles::with_role_skills(agente, &papeis))
                .collect();
            (agentes, wf)
        }
    };
    // O Editor pede planos estruturados e aplica mudanças somente depois da confirmação
    // explícita do usuário. Não permita que a CLI escreva diretamente no projeto.
    if editor_mode {
        for agente in &mut agentes {
            agente.permission = PermissionMode::Plan;
        }
    }
    let configured_project_root = bloquear(&state.project)?.as_ref().map(|p| p.root.clone());
    let vault_root = if editor_mode {
        None
    } else if worktree_path.is_some() || chat_only {
        configured_project_root.clone()
    } else {
        Some(raiz.clone())
    };
    if let Some(root) = vault_root.as_ref() {
        let key = project_agent_selection_key(&root.to_string_lossy())?;
        let selection = bloquear(&state.store)?
            .setting(&key)
            .map_err(erro_interno)?
            .map(|raw| serde_json::from_str::<Vec<String>>(&raw).map_err(erro_interno))
            .transpose()?;
        if let Some(allowed) = selection {
            if modo_conversa && agentes.iter().any(|a| !allowed.contains(&a.id.0)) {
                return Err(ErroApp::new(
                    "run.agent_disabled_for_project",
                    "o agente selecionado está desabilitado para este projeto",
                ));
            }
            agentes.retain(|a| allowed.contains(&a.id.0));
        }
    }
    let work_profile = if let Some(root) = vault_root.as_ref() {
        let store = bloquear(&state.store)?;
        work_profile_for_project(&store, &root.to_string_lossy())?
    } else {
        None
    };
    if let Some(profile) = &work_profile {
        for agent in &mut agentes {
            for skill in &profile.skills {
                if !agent.skills.contains(skill) {
                    agent.skills.push(skill.clone());
                }
            }
        }
    }
    let default_mcps = {
        let store = bloquear(&state.store)?;
        ler_mcp_servers(&store)?
            .into_iter()
            .filter(|server| {
                !editor_mode
                    && (server.enabled_globally
                        || server.project_roots.iter().any(|root| {
                            vault_root
                                .as_ref()
                                .is_some_and(|p| root == &p.display().to_string())
                        }))
            })
            .collect::<Vec<_>>()
    };
    let project_root_str = if chat_only {
        None
    } else if worktree_path.is_some() {
        vault_root
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
    } else {
        Some(raiz.display().to_string())
    };
    let mut resolved_env = crate::vault_env::resolve_run_environment(
        &state,
        project_root_str.as_deref(),
        vault_root.as_ref().map(|p| p.to_string_lossy()).as_deref(),
        default_mcps,
        &agentes,
        Some(pedido.as_str()),
    )?;
    if let Some(profile) = work_profile {
        let context = format!(
            "Perfil de trabalho: {}. {}\nPlugins associados: {}. Conectores associados: {}. Use apenas integrações disponíveis e autorizadas para o projeto.",
            profile.label, profile.description, profile.plugins.join(", "), profile.connectors.join(", ")
        );
        resolved_env.environment_context = Some(match resolved_env.environment_context.take() {
            Some(existing) => format!("{existing}\n\n{context}"),
            None => context,
        });
    }
    {
        let store = bloquear(&state.store)?;
        let mut agy_allows: Vec<String> = Vec::new();
        for agente in &agentes {
            if agente.tool == Some(Tool::Antigravity) {
                let key = format!("agent.agy_permissions.{}", agente.id.0);
                if let Ok(Some(raw)) = store.setting(&key) {
                    if let Ok(list) = serde_json::from_str::<Vec<String>>(&raw) {
                        for rule in list {
                            if !agy_allows.contains(&rule) {
                                agy_allows.push(rule);
                            }
                        }
                    }
                }
            }
        }
        if !agy_allows.is_empty() {
            resolved_env.env_vars.insert(
                agork_adapters::antigravity::ENV_ANTIGRAVITY_ALLOW.to_owned(),
                agy_allows.join(","),
            );
        }
    }
    // Injeta o token GitHub do projeto (Agork GitHub App) no ambiente dos agentes,
    // permitindo acesso direto à API do GitHub sem depender de `gh auth login`.
    // A conta pertence ao projeto, inclusive quando a execução usa uma worktree registrada.
    let github_root = if worktree_path
        .as_deref()
        .is_some_and(|path| !path.trim().is_empty())
    {
        com_projeto(&state, |projeto| Ok(projeto.root.clone()))?
    } else {
        raiz.clone()
    };
    let github_root_str = github_root.to_string_lossy();
    if let Some(gh_token) =
        crate::github::resolve_project_github_token(Some(github_root_str.as_ref()))
    {
        inject_project_github_token(&mut resolved_env, gh_token);
        let nota_github = "GitHub autenticado pelo Agork para este projeto: `GH_TOKEN` e `GITHUB_TOKEN` já estão injetados no ambiente com a conta correta do projeto. Use o CLI `gh` normalmente (sem rodar `gh auth switch` nem `gh auth login`).";
        resolved_env.environment_context = Some(match resolved_env.environment_context.take() {
            Some(existente) if !existente.trim().is_empty() => {
                format!("{existente}\n\n{nota_github}")
            }
            _ => nota_github.to_owned(),
        });
    }
    if let Some(rascunho) = &rascunho_de_artifact {
        let pastas = resolved_env
            .env_vars
            .entry(agork_adapters::process::ENV_CONTEXT_DIRS.to_owned())
            .or_default();
        let mut lista = serde_json::from_str::<Vec<String>>(pastas).unwrap_or_default();
        lista.push(rascunho.to_string_lossy().into_owned());
        *pastas = serde_json::to_string(&lista).map_err(erro_interno)?;
    }
    let mut mcp_servers = resolved_env.mcp_servers.clone();
    // Jira conectado: os agentes recebem o MCP dele. Um servidor "jira" configurado à mão
    // continua valendo no lugar (#149).
    if !mcp_servers
        .iter()
        .any(|s| s.name.eq_ignore_ascii_case("jira"))
    {
        if let Some(jira) = crate::jira::servidor_para_agentes() {
            if let Some(token) = jira.headers.get("Authorization") {
                resolved_env
                    .secret_values
                    .push(token.trim_start_matches("Bearer ").to_owned());
            }
            mcp_servers.push(jira);
        }
    }
    // O delegado de subagentes e o executor usam a lista do ambiente resolvido.
    resolved_env.mcp_servers = mcp_servers.clone();
    let qualidade_correcao = run_id
        .as_deref()
        .is_some_and(crate::quality_fix::is_fix_run);
    if qualidade_correcao && agentes.iter().any(|a| a.permission == PermissionMode::Plan) {
        for node in &mut workflow.nodes {
            if let NodeKind::Agent {
                require_approval, ..
            } = &mut node.kind
            {
                *require_approval = true;
            }
        }
    }
    // Conversas no modo Código precisam poder editar o workspace. `plan_mode` continua
    // respeitando a permissão configurada para cada agente durante o planejamento.
    if !plan_mode {
        for agente in &mut agentes {
            if agente.permission == PermissionMode::Plan {
                agente.permission = PermissionMode::AcceptEdits;
            }
        }
    }
    injetar_conteudo_das_skills(&mut agentes, &raiz, &pedido)?;
    let todos_agentes = {
        let store = bloquear(&state.store)?;
        store.list_agents().map_err(erro_interno)?
    };
    let contexto_modelos = montar_contexto_modelos_agork(if todos_agentes.is_empty() {
        &agentes
    } else {
        &todos_agentes
    });
    if !contexto_modelos.is_empty() {
        resolved_env.environment_context = Some(match resolved_env.environment_context.take() {
            Some(existente) if !existente.trim().is_empty() => {
                format!("{existente}\n\n{contexto_modelos}")
            }
            _ => contexto_modelos,
        });
    }
    if !chat_only || rascunho_de_artifact.is_some() {
        garantir_trust_diretorio(&raiz);
    }
    if agentes.is_empty() {
        return Err(ErroApp::new(
            "run.no_agents",
            "cadastre pelo menos um agente antes de executar",
        ));
    }
    let pendencias = workflow.issues(&agentes);
    if !pendencias.is_empty() {
        return Err(erro_das_pendencias(&pendencias, &agentes));
    }
    for agente in &agentes {
        let tool = agente.tool.ok_or_else(|| {
            ErroApp::new(
                "run.agent_without_tool",
                format!("o agente '{}' não tem ferramenta configurada", agente.name),
            )
            .param("name", &agente.name)
        })?;
        if tool == Tool::OpenAiCompatible {
            continue;
        }
        let cli = cli_da_ferramenta(tool).ok_or_else(|| {
            ErroApp::new(
                "run.tool_not_supported",
                format!("a ferramenta '{tool}' ainda não tem integração de execução"),
            )
            .param("tool", tool)
        })?;
        find_executable(cli, tool).map_err(|_| {
            ErroApp::new(
                "run.cli_not_found",
                format!(
                    "o agente '{}' usa '{tool}', mas o comando '{cli}' não foi encontrado. Instale o CLI e reabra o Agork.",
                    agente.name
                ),
            )
            .param("name", &agente.name)
            .param("tool", tool)
            .param("cli", cli)
        })?;
    }

    fs::create_dir_all(&raiz).map_err(erro_interno)?;
    let id_thread = thread_id
        .as_deref()
        .map(|id| {
            id.chars()
                .filter(|char| char.is_ascii_alphanumeric() || *char == '-')
                .collect::<String>()
        })
        .filter(|id| !id.is_empty())
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let id_execucao = run_id
        .as_deref()
        .map(|id| {
            id.chars()
                .filter(|char| char.is_ascii_alphanumeric() || *char == '-')
                .collect::<String>()
        })
        .filter(|id| !id.is_empty())
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let imagens_anexadas = attachments
        .iter()
        .filter(|attachment| arquivo_e_imagem(attachment))
        .cloned()
        .collect::<Vec<_>>();
    let pedido_atual = pedido
        .rsplit_once("\n\nNova mensagem do usuário:\n")
        .map(|(_, mensagem)| mensagem)
        .unwrap_or(&pedido)
        .trim()
        .to_owned();
    let antigravity = agentes
        .iter()
        .any(|agente| agente.tool == Some(Tool::Antigravity));
    let solicita_criacao_de_imagem =
        rascunho_de_artifact.is_none() && pedido_pede_geracao_de_imagem(&pedido_atual);
    let solicita_edicao_de_imagem = rascunho_de_artifact.is_none()
        && !imagens_anexadas.is_empty()
        && pedido_pede_edicao_de_imagem(&pedido_atual);
    let preparar_resultado_de_imagem = solicita_criacao_de_imagem || solicita_edicao_de_imagem;
    let tarefa_de_imagem_antigravity = antigravity && preparar_resultado_de_imagem;
    // Threads longas trazem instruções e imagens antigas que competem com o pedido atual.
    // Para geração do Antigravity, envie só a mensagem nova; os arquivos relevantes seguem
    // anexados separadamente e a instrução abaixo define quando devem ser usados.
    if tarefa_de_imagem_antigravity {
        pedido = format!("Solicitação atual do usuário:\n{pedido_atual}");
    }
    // Anexos da conversa de um artifact não podem virar arquivos do projeto.
    if chat_only && rascunho_de_artifact.is_none() {
        let mut referencias_de_imagem = Vec::new();
        if !attachments.is_empty() {
            let pasta_anexos = raiz.join("attachments");
            fs::create_dir_all(&pasta_anexos).map_err(erro_interno)?;
            let mut referencias = Vec::with_capacity(attachments.len());
            for (indice, origem) in attachments.iter().enumerate() {
                let origem = Path::new(origem);
                let origem_persistente = if origem.is_file() {
                    origem.to_path_buf()
                } else {
                    files::caminho_persistente_de_chat(origem)
                        .unwrap_or_else(|| origem.to_path_buf())
                };
                let origem = origem_persistente.as_path();
                if !origem.is_file() {
                    return Err(ErroApp::new(
                        "run.attachment_missing",
                        format!(
                            "o arquivo anexado não está disponível: {}",
                            origem.display()
                        ),
                    ));
                }
                // Imagens já geradas nesta conversa permanecem na raiz e não precisam ser copiadas.
                let raiz_canonica = raiz.canonicalize().map_err(erro_interno)?;
                let origem_canonica = origem.canonicalize().map_err(erro_interno)?;
                let caminho_referencia = if origem_canonica.starts_with(&raiz_canonica) {
                    origem_canonica
                } else {
                    let nome = origem.file_name().unwrap_or_default().to_string_lossy();
                    let destino = pasta_anexos.join(format!("{}-{nome}", indice + 1));
                    fs::copy(&origem_canonica, &destino).map_err(erro_interno)?;
                    destino.canonicalize().map_err(erro_interno)?
                };
                let linha = format!("- {}", caminho_referencia.display());
                referencias.push(linha.clone());
                if arquivo_e_imagem(&caminho_referencia.to_string_lossy()) {
                    referencias_de_imagem.push(caminho_referencia.display().to_string());
                }
            }
            pedido.push_str(&format!(
                "\n\nArquivos anexados e imagens anteriores desta conversa, disponíveis para leitura e edição:\n{}",
                referencias.join("\n")
            ));
            if !referencias_de_imagem.is_empty() {
                pedido.push_str(&format!(
                    "\nReferências de imagem locais: {}",
                    referencias_de_imagem.join(", ")
                ));
            }
        }
        if preparar_resultado_de_imagem {
            let pasta_resultado = raiz
                .join("thread-images")
                .join(id_thread.as_str())
                .join(id_execucao.as_str());
            fs::create_dir_all(&pasta_resultado).map_err(erro_interno)?;
            let pasta_resultado = pasta_resultado.canonicalize().map_err(erro_interno)?;
            pedido.push_str(&format!(
                "\nPasta temporária para resultados de imagem: {}",
                pasta_resultado.display()
            ));
            pedido.push_str(&instrucao_de_imagem(
                tarefa_de_imagem_antigravity,
                &pasta_resultado,
                &referencias_de_imagem,
            ));
        }
    } else {
        let pasta_anexos = std::env::temp_dir()
            .join("agork-chat")
            .join("attachments")
            .join(id_thread.as_str())
            .join(id_execucao.as_str());
        if !attachments.is_empty() {
            fs::create_dir_all(&pasta_anexos).map_err(erro_interno)?;
        }
        let mut imagens = Vec::new();
        let mut referencias = Vec::new();
        for (indice, attachment) in attachments.iter().enumerate() {
            let origem = Path::new(attachment);
            let caminho_origem = if origem.is_absolute() {
                origem.to_path_buf()
            } else {
                raiz.join(origem)
            };
            let caminho_origem = if caminho_origem.is_file() {
                caminho_origem
            } else {
                files::caminho_persistente_de_chat(&caminho_origem).unwrap_or(caminho_origem)
            };
            let caminho_origem = caminho_origem.canonicalize().map_err(|_| {
                ErroApp::new(
                    "run.attachment_missing",
                    format!(
                        "o arquivo anexado não está disponível: {}",
                        caminho_origem.display()
                    ),
                )
            })?;
            if !caminho_origem.is_file() {
                return Err(ErroApp::new(
                    "run.attachment_missing",
                    format!(
                        "o arquivo anexado não está disponível: {}",
                        caminho_origem.display()
                    ),
                ));
            }
            let nome = caminho_origem
                .file_name()
                .unwrap_or_default()
                .to_string_lossy();
            let destino = pasta_anexos.join(format!("{}-{nome}", indice + 1));
            fs::copy(&caminho_origem, &destino).map_err(erro_interno)?;
            let caminho = destino.canonicalize().map_err(erro_interno)?;
            referencias.push(caminho.display().to_string());
            let eh_imagem = caminho
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| {
                    matches!(
                        extension.to_ascii_lowercase().as_str(),
                        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "avif"
                    )
                });
            if eh_imagem {
                imagens.push(caminho.display().to_string());
            }
        }
        if !referencias.is_empty() {
            let pasta_anexos = pasta_anexos.canonicalize().map_err(erro_interno)?;
            pedido.push_str(&format!(
                "\n\nArquivos anexados e imagens anteriores desta conversa, disponíveis para leitura e edição:\n{}",
                referencias.iter().map(|path| format!("- {path}")).collect::<Vec<_>>().join("\n")
            ));
            pedido.push_str(&format!(
                "\nPasta temporária dos anexos: {}",
                pasta_anexos.display()
            ));
        }
        if preparar_resultado_de_imagem {
            let pasta_temporaria = pasta_de_arquivos_de_chat()
                .ok_or_else(|| ErroApp::new("home.missing", "HOME não está definido"))?
                .join("project-edits")
                .join(id_thread.as_str())
                .join(id_execucao.as_str());
            fs::create_dir_all(&pasta_temporaria).map_err(erro_interno)?;
            let pasta_temporaria = pasta_temporaria.canonicalize().map_err(erro_interno)?;
            pedido.push_str(&format!(
                "\nPasta temporária para resultados de imagem: {}",
                pasta_temporaria.display()
            ));
            let referencias = imagens
                .iter()
                .map(|path| path.to_owned())
                .collect::<Vec<_>>();
            pedido.push_str(&instrucao_de_imagem(
                tarefa_de_imagem_antigravity,
                &pasta_temporaria,
                &referencias,
            ));
        }
    }

    // O lock segue até a sessão ser guardada, para que a thread não limpe antes de existir.
    let runs = bloquear(&state.runs)?;
    if runs.contains_key(&id_execucao) {
        return Err(ErroApp::new(
            "run.already_running",
            "já existe uma execução em andamento",
        ));
    }
    drop(runs);
    if !chat_only && !qualidade_correcao {
        let project = project_root
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .or_else(|| {
                bloquear(&state.project)
                    .ok()
                    .and_then(|p| p.as_ref().map(|p| p.root.clone()))
            });
        if let (Some(project), Some(agent)) = (project, agentes.first()) {
            crate::quality_fix::stop_project_for_root(&app, &project.to_string_lossy(), &raiz);
            let stored_agent = {
                let store = bloquear(&state.store)?;
                store
                    .list_agents()
                    .map_err(erro_interno)?
                    .into_iter()
                    .find(|a| a.id == agent.id)
            };
            if let Some(agent) = stored_agent {
                crate::quality_fix::register_user_run(
                    &project.to_string_lossy(),
                    &raiz,
                    &id_execucao,
                    &id_thread,
                    &agent,
                );
            }
        }
    }
    let mut runs = bloquear(&state.runs)?;
    let chave_run = id_execucao.clone();
    runs.insert(
        chave_run,
        run::iniciar(
            app,
            run::RunConfig {
                pedido,
                workflow,
                agentes,
                pasta_de_trabalho: raiz.clone(),
                worktree_root: worktree_path
                    .as_ref()
                    .filter(|path| !path.trim().is_empty())
                    .map(|_| raiz.clone()),
                thread_id: id_thread,
                run_id: id_execucao,
                mcp_servers,
                resolved_env,
                remover_pasta_de_trabalho: false,
            },
        ),
    );
    Ok(())
}

#[cfg(test)]
mod github_environment_tests {
    use super::*;

    #[test]
    fn token_do_projeto_e_injetado_e_marcado_para_redacao() {
        let mut env = crate::vault_env::ResolvedRunEnvironment::default();
        env.env_vars.insert("GH_TOKEN".into(), "outra-conta".into());
        inject_project_github_token(&mut env, "token-sintetico".into());
        inject_project_github_token(&mut env, "token-sintetico".into());
        assert_eq!(
            env.env_vars.get("GH_TOKEN").map(String::as_str),
            Some("token-sintetico")
        );
        assert_eq!(
            env.env_vars.get("GITHUB_TOKEN").map(String::as_str),
            Some("token-sintetico")
        );
        assert_eq!(env.secret_values, ["token-sintetico"]);
    }
}

#[tauri::command]
pub fn decide_plan(
    state: State<'_, AppState>,
    approval_id: String,
    approved: bool,
    feedback: String,
    run_id: Option<String>,
) -> Result<(), ErroApp> {
    let runs = bloquear(&state.runs)?;
    if runs.is_empty() {
        return Err(ErroApp::new(
            "run.not_running",
            "não há execução em andamento",
        ));
    }
    let decisao = if approved {
        ApprovalDecision::Approved
    } else {
        ApprovalDecision::Rejected {
            feedback: feedback.trim().to_string(),
        }
    };
    if let Some(id) = run_id.as_deref() {
        let sessao = runs
            .get(id)
            .ok_or_else(|| ErroApp::new("run.not_running", "não há execução em andamento"))?;
        return sessao.decidir(&approval_id, decisao);
    }
    let mut ultimo_erro = None;
    for sessao in runs.values() {
        match sessao.decidir(&approval_id, decisao.clone()) {
            Ok(()) => return Ok(()),
            Err(erro) => ultimo_erro = Some(erro),
        }
    }
    Err(ultimo_erro
        .unwrap_or_else(|| ErroApp::new("run.not_running", "não há execução em andamento")))
}

/// Resposta ao pedido de `sudo` do chat. `password = None` nega o comando.
#[tauri::command]
pub fn answer_sudo_request(request_id: String, password: Option<String>) -> Result<(), ErroApp> {
    if crate::sudo_prompt::responder(&request_id, password) {
        Ok(())
    } else {
        Err(ErroApp::new(
            "run.sudo_expired",
            "o pedido de sudo expirou ou já foi respondido",
        ))
    }
}

#[tauri::command]
pub fn cancel_run(state: State<'_, AppState>, run_id: String) -> Result<(), ErroApp> {
    let runs = bloquear(&state.runs)?;
    crate::run::cancelar_execucao_por_id(&runs, &run_id);
    Ok(())
}

#[tauri::command]
pub fn cancel_subagent(
    state: State<'_, AppState>,
    subagent_run_id: String,
) -> Result<bool, ErroApp> {
    let runs = bloquear(&state.runs)?;
    Ok(runs
        .values()
        .any(|sessao| sessao.cancelar_subagente(&subagent_run_id)))
}

/// Abre o shell no projeto ou numa worktree registrada dele. Se já houver terminal aberto, ele é encerrado e substituído.
#[tauri::command]
pub fn terminal_start(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    cols: u16,
    rows: u16,
    worktree_path: Option<String>,
) -> Result<(), ErroApp> {
    let mut cwd = pasta_do_terminal(&state)?;
    if let Some(worktree) = worktree_path {
        cwd = run::run_snapshots::registered_worktree(&cwd, &PathBuf::from(worktree))
            .map_err(|message| ErroApp::new("terminal.invalid_worktree", message))?;
    }
    let sessao = TerminalSession::iniciar(app, id.clone(), cwd, cols, rows)?;
    let mut terminais = bloquear(&state.terminals)?;
    if let Some(anterior) = terminais.insert(id, sessao) {
        anterior.encerrar();
    }
    Ok(())
}

#[tauri::command]
pub fn terminal_write(state: State<'_, AppState>, id: String, data: String) -> Result<(), ErroApp> {
    let mut terminais = bloquear(&state.terminals)?;
    let sessao = terminais
        .get_mut(&id)
        .ok_or_else(|| ErroApp::new("terminal.not_open", "o terminal não está aberto"))?;
    sessao.escrever(data.as_bytes())
}

#[tauri::command]
pub fn terminal_resize(
    state: State<'_, AppState>,
    id: String,
    cols: u16,
    rows: u16,
) -> Result<(), ErroApp> {
    let terminais = bloquear(&state.terminals)?;
    match terminais.get(&id) {
        Some(sessao) => sessao.redimensionar(cols, rows),
        None => Ok(()),
    }
}

#[tauri::command]
pub fn terminal_stop(state: State<'_, AppState>, id: String) -> Result<(), ErroApp> {
    let mut terminais = bloquear(&state.terminals)?;
    if let Some(sessao) = terminais.remove(&id) {
        sessao.encerrar();
    }
    Ok(())
}

fn orchestrator_setting_key(scope: &str) -> String {
    let clean = scope.trim();
    if clean.is_empty() {
        "orchestrator.state.global".to_string()
    } else {
        format!("orchestrator.state.{clean}")
    }
}

fn load_orchestrator_state_locked(
    store: &agork_store::Store,
    scope: &str,
) -> agork_core::orchestrator::OrchestratorState {
    store
        .setting(&orchestrator_setting_key(scope))
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn save_orchestrator_state_locked(
    app: &AppHandle,
    store: &agork_store::Store,
    scope: &str,
    orch: &agork_core::orchestrator::OrchestratorState,
) -> Result<(), ErroApp> {
    let raw = serde_json::to_string(orch).map_err(erro_interno)?;
    store
        .set_setting(&orchestrator_setting_key(scope), &raw)
        .map_err(erro_interno)?;
    let _ = app.emit(
        "orchestrator-state",
        serde_json::json!({ "scope": scope, "state": orch }),
    );
    Ok(())
}

#[tauri::command]
pub fn orchestrator_get_state(
    state: State<'_, AppState>,
    scope: String,
) -> Result<agork_core::orchestrator::OrchestratorState, ErroApp> {
    let store = bloquear(&state.store)?;
    Ok(load_orchestrator_state_locked(&store, &scope))
}

#[tauri::command]
pub fn orchestrator_enqueue(
    app: AppHandle,
    state: State<'_, AppState>,
    scope: String,
    request: agork_core::orchestrator::QueuedRequest,
) -> Result<agork_core::orchestrator::OrchestratorState, ErroApp> {
    let store = bloquear(&state.store)?;
    let mut orch = load_orchestrator_state_locked(&store, &scope);
    orch.enqueue(request);
    save_orchestrator_state_locked(&app, &store, &scope, &orch)?;
    Ok(orch)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrchestratorDequeueResult {
    pub request: Option<agork_core::orchestrator::QueuedRequest>,
    pub state: agork_core::orchestrator::OrchestratorState,
}

#[tauri::command]
pub fn orchestrator_dequeue(
    app: AppHandle,
    state: State<'_, AppState>,
    scope: String,
) -> Result<OrchestratorDequeueResult, ErroApp> {
    let store = bloquear(&state.store)?;
    let mut orch = load_orchestrator_state_locked(&store, &scope);
    let next = orch.dequeue();
    save_orchestrator_state_locked(&app, &store, &scope, &orch)?;
    Ok(OrchestratorDequeueResult {
        request: next,
        state: orch,
    })
}

#[tauri::command]
pub fn orchestrator_remove_queued(
    app: AppHandle,
    state: State<'_, AppState>,
    scope: String,
    request_id: String,
) -> Result<agork_core::orchestrator::OrchestratorState, ErroApp> {
    let store = bloquear(&state.store)?;
    let mut orch = load_orchestrator_state_locked(&store, &scope);
    orch.remove_from_queue(&request_id);
    save_orchestrator_state_locked(&app, &store, &scope, &orch)?;
    Ok(orch)
}

#[tauri::command]
pub fn orchestrator_set_step_plan(
    app: AppHandle,
    state: State<'_, AppState>,
    scope: String,
    plan: Option<agork_core::orchestrator::StepPlanState>,
) -> Result<agork_core::orchestrator::OrchestratorState, ErroApp> {
    let store = bloquear(&state.store)?;
    let mut orch = load_orchestrator_state_locked(&store, &scope);
    orch.active_step_plan = plan;
    save_orchestrator_state_locked(&app, &store, &scope, &orch)?;
    Ok(orch)
}

#[tauri::command]
pub fn orchestrator_resolve_delegation(
    state: State<'_, AppState>,
    text: String,
    visited: Vec<String>,
) -> Result<Option<agork_core::orchestrator::DelegationMatch>, ErroApp> {
    let store = bloquear(&state.store)?;
    let agents: Vec<(String, String)> = store
        .list_agents()
        .map_err(erro_interno)?
        .into_iter()
        .map(|a| (a.id.0, a.name))
        .collect();
    Ok(agork_core::orchestrator::resolve_agent_delegation(
        &text, &agents, &visited,
    ))
}
