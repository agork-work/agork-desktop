# Changelog — agork-desktop

Todas as alterações relevantes do **Agork Desktop** são registradas neste arquivo.

O projeto segue o fluxo de releases da organização **agork-work** (ver `.skill/agork-workflow/SKILL.md`).

## [v0.5.4] - 2026-12-24

### Adicionado
- Exibição da versão atual do Agork Desktop no rodapé da sidebar acima do ícone de Configurações, com indicador de nova versão disponível (#30).
- Autoatualização integrada com `tauri-plugin-updater` e `tauri-plugin-process`: verificação na inicialização e periódica, modal de confirmação com progresso de download, reinício automático após instalação e fallback para a página da release em formatos sem updater nativo (#30).
- Assinatura dos artefatos do updater e geração/publicação automática de `latest.json` no workflow `.github/workflows/release.yml` para macOS arm64, Linux AppImage e Windows NSIS (#30).

## [v0.5.3] - 2026-12-24

### Adicionado
- Fila visível de mensagens acima do compositor do chat (`Na fila (N)`) com remoção individual/limpeza, preservação de origem (`projectRoot`/`chatId`) e continuidade da fila mesmo se um item falhar, sem interromper o agente em execução (#32).

### Corrigido
- Verificador de atualizações no app (`RELEASES_API` e `RELEASES_PAGE`) atualizado de `gilsonmontanhajr/agork` para `agork-work/agork-desktop` (#33).

## [v0.5.2] - 2026-12-24

### Adicionado
- Disparo automático do workflow de Release (`.github/workflows/release.yml`) via `workflow_run` após a conclusão com sucesso do `CI` na branch `main` quando a tag `vX.Y.Z` ainda não existe (#28).

### Corrigido
- Preservação do estado e das saídas de execuções ativas ao trocar de thread, chat ou projeto: a instância principal do `ChatCentral` permanece montada e os eventos `run-event` são roteados e persistidos no projeto/chat/thread de origem (#31).

## [v0.5.1] - 2026-12-24

### Adicionado
- Build e publicação de pacote Linux `.rpm` (`packaging/linux/build-rpm.sh` e workflow `.github/workflows/release.yml`) (#27).

### Melhorado
- Execução paralela multi-thread no `default_workflow` para fluxos com 4 ou mais agentes (fork após `tarefas` e join na etapa final de testes/revisão), com merge de status de tarefas entre ramos paralelos (#25).
- Preservação do plano aprovado (`## Plano aprovado`) e do estado `handoff_pending` em `montar_prompt` para todos os agentes executores após aprovação (#25).
- Isolamento da emissão de `RunEvent::Agent` na delegação paralela (`delegate_parallel`) para evitar que subagentes em paralelo sobrescrevam a identidade do agente ativo ou restaurem o agente pai antes da conclusão dos irmãos (#25).
- Exposição da lista de agentes, ferramentas e modelos configurados no Agork Desktop via `environment_context` para que os agentes possam classificar modelos e sugerir melhorias (#24).

### Corrigido
- Reconhecimento de skills invocadas via `/<nome>` (como `/setup`) suportando nome exato, prefixo `agork-`, nome da pasta e diretório `.skill/` do projeto, com instrução explícita para a CLI executar o conteúdo já injetado em vez de falhar com `Unknown skill` (#23).

## [v0.5.0] - 2026-12-23

### Adicionado
- Aba **Módulos** substitui Skills na barra lateral: página principal com as skills padrão do repositório `agork-work/skills`, aba de outros portais (skills.sh, clawhub.ai), instaladas e espaço para módulos do sistema (#13).
- As skills padrão são baixadas a cada build (`build.rs`, embutidas no app) e atualizadas na inicialização e sob demanda (#13).
- Sugestão de skills padrão por função ao criar/editar agentes (#13).

### Corrigido
- Linux: detecta a CLI do Codex embutida no app ChatGPT (`/usr/lib/chatgpt/resources/codex`) (#21).
- Moldura arredondada em Workflow, Skills e Settings (#14).

## [v0.4.4] - 2026-12-23

### Adicionado
- Prompt de senha sudo no app para comandos executados pelos agentes (#17).

## [v0.4.3] - 2026-12-22

### Corrigido
- Detecção do provider Codex/ChatGPT no Linux (#8).
- Ícone do Agork atualizado com cantos arredondados em todos os formatos de pacote (#9, #10).
- Barra de progresso do chat exibe apenas o lote mais recente de tarefas, evitando seções duplicadas após retry (#11).

## [v0.4.2] - 2026-12-22

### Adicionado
- Suporte a markdown live (código inline e blocos de código) no composer do chat e contraste corrigido de `code`/`pre` nas bolhas de mensagem do usuário.
- Conectividade do GitHub (Cliente Agork) configurada **por projeto**, permitindo conectar contas GitHub diferentes em cada projeto (Propriedades do projeto e Painel Git).
- Nova aba **Limpar dados** em Configurações com limpeza granular por módulo (agentes, projetos, papéis, provedores, Vault, MCP servers e skills), avisos de impacto em cascata, exportação de backup em `.zip` (um `.json` por módulo) e exigência de senha do Vault para limpar o Vault ou todos os dados.
- Acompanhamento de **Pipelines (GitHub Actions)** no painel Git com card de pipelines finalizados com sucesso no topo (ao lado de Issues, Commits e PRs) e lista de execuções com badges de status (Rodando, Parado, Sucesso, Quebrado, Cancelado).

### Corrigido
- Padronizada a cor das menções `@agente` para usar os tokens `blue-light` do tema (removendo o roxo/rosa ilegível).
- Garantido tamanho de fonte padrão `14px` na aplicação e no chat.
- Centralizado horizontalmente o conteúdo e o cabeçalho de todas as abas de Configurações.
- Adaptada a janela no Linux para estilo GNOME (CSD) com botão de fechar no topo esquerdo e bordas arredondadas com transparência nativa sem impactar macOS/Windows (#6).

## [v0.4.1] - 2026-12-19

### Corrigido
- Escurecido o background da bolha de mensagem do usuário nos temas escuros para melhorar o contraste e a legibilidade do texto (#2).
- Atualização imediata do nome do projeto ao editar propriedades sem precisar reiniciar ou clicar fora.
- Persistência do histórico de mensagens de projeto em disco (`~/.agork/project-chats/`) com migração automática do IndexedDB, evitando divergência entre dev e produção.
- Padronização do tamanho de fonte na área de projetos e sidebar seguindo a configuração de Settings (`--agork-font-size`).
- Remoção do botão duplicado de expandir sidebar do `IconRail` (mantido no topo à esquerda do projeto) e ocultação do separador vertical quando a sidebar está recolhida.
- Corrigida race condition no final do streaming de respostas que podia quebrar o último trecho da mensagem do agente em uma nova bolha atribuída ao "Agork".

## [v0.4.0] - 2026-12-18

### Adicionado
- Migração do repositório para a organização `agork-work` (`https://github.com/agork-work/agork-desktop`).
- Suporte a provedores compatíveis com OpenAI com modelos gratuitos (FreeAI, Groq e Cerebras).
- Padronização do repositório com `CHANGELOG.md`, `BUILD.md`, `.gitignore` de release e `.skill/agork-workflow/SKILL.md`.
- Fluxo de trabalho baseado em GitHub Issues e branches de release (`minor`, `major`, `release`).
