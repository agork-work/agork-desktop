# Changelog — agork-desktop

Todas as alterações relevantes do **Agork Desktop** são registradas neste arquivo.

O projeto segue o fluxo de releases da organização **agork-work** (ver `.skill/agork-workflow/SKILL.md`).

## [Não lançado]

## [v0.6.1] - 2027-01-01

### Adicionado
- Criação de threads independentes por agentes (`create_thread`, `list_threads`, `read_thread`), política por projeto e servidor MCP HTTP local (#180).
- Substituição de **Report Artifact** por **Artifacts** com **Project report** fixo, schema SQLite de artifacts/versões/agendamentos e lista dedicada (#181).
- **Artifacts**: a página principal mostra cinco cards com prévia, o Project report e os quatro mais usados ou atualizados. Os demais ficam em lista abaixo (#202).
- **Artifacts**: conversa à direita da página, com o mesmo componente do chat. O agente responde primeiro, e a página muda quando ele termina; perguntas são respondidas sem mexer nela. A conversa fica salva e usa a skill `artifact-pages`, quando instalada (#200).

### Alterado
- A coluna lateral não tem mais o seletor Chat/Código. "Chat (sem projeto)" é a primeira opção do seletor de projeto, com ícone; escolher um projeto entra no modo dele (#164).
- Repositórios saem da coluna lateral. Branch, PRs abertos, pipeline e Quality Gate de cada repositório ficam num botão no cabeçalho da conversa (#164).
- Nas threads, ferramentas seguidas formam um grupo só, fechado, com o resumo. Ficam à vista as edições de arquivo e o que falhou; durante a execução, a linha do grupo mostra a ferramenta atual (#170).
- No chat principal, cada conversa mostra um botão com o resumo dos PRs (total, abertos e com falha no CI) no lugar de um botão por PR. O clique abre a lista, com os abertos primeiro (#167).
- CI e Release rodam os jobs Linux nos runners padrão do GitHub (`ubuntu-24.04`), não mais em runner próprio (#178).

### Removido
- Botões **Criar PR com IA**, **Criar branch**, **Commit** e **Push** do painel Git: o agente faz isso pela conversa. O painel fica só para consulta (#174).

### Corrigido
- **Artifacts** saíam só com o título e o pedido. Agora o agente escolhido escreve a página, a tela mostra o andamento e o erro, e dá para tentar de novo ou atualizar. Os criados antes aparecem como "Sem conteúdo" e podem ser gerados (#198).
- O aviso de falha ao atualizar as skills padrão não aparece mais quando o download funciona. A release agora falha se o instalador for gerado sem as skills (#196).
- Quality Gate: a correção automática volta a resolver as falhas que encontra. A nova verificação repete só os comandos da entrega (antes incluía testes e build), alterações com `split(` ou `commit(` não são mais tratadas como remoção de teste, e falhas novas em outros arquivos também vão para o agente (#188).
- Quality Gate: o agente recebe uma instrução, os comandos que falharam e o erro de todas as verificações. Se ele não corrigir, o cartão mostra a explicação dele, e uma correção interrompida pode ser retomada (#188).
- Em respostas antigas, a lista de ferramentas aparecia fora do bloco do agente. O `cd pasta &&` não esconde mais o comando, e o detalhe mostra o comando em vez do JSON (#170).

## [v0.6.0] - 2026-12-31

### Alterações em validação
- Quality Gate por entrega, histórico na thread, correções limitadas, integração com PR e regras por repositório (#143–#148). A validação visual, em Windows e com GitHub e provedores reais ainda está pendente.
- Atividades de ferramentas e edições com diffs, respostas ordenadas, links e cartões de PR (#137–#142). A reversão automática de conteúdo redigido fica desabilitada; faltam testes com saídas reais dos provedores.
- Indicadores de estado de thread, relatório do projeto, foco no assistente de criação, perfis, configurações e cofres por projeto (#73, #77, #78, #81, #136). Referências legadas de segredo iniciadas por `project:` exigem `legacy:`.
- Histórico de mensagens em SQLite com gravação incremental, detecção de conflitos e diffs sob demanda (#99, #100). A interface ainda carrega todas as páginas de mensagens; a paginação visual sob demanda permanece pendente.
- Backup e restauração de mensagens, diffs e skills, com opção de exportar credenciais criptografadas por senha (#107). Backups antigos que contêm apenas indicadores não permitem recuperar credenciais.
- Proteções adicionais para worktrees, execução, conta GitHub, kubeconfig e falhas de atualização ou de banco (#71, #80, #82, #85–#97, #101, #103–#105, #109). A liberação de portas e o comportamento no Windows ainda exigem validação em ambiente compatível.
- Migração e edição de workflows salvos (#111). A seção de papéis e suas skills legadas permanecem disponíveis enquanto a conversão não for concluída.

### Corrigido
- O streaming atualiza as mensagens em um store externo; o shell sincroniza o histórico em lote, as linhas inalteradas ficam memorizadas e o Spotlight mantém ações estáveis (#98).
- A remoção de worktrees lista arquivos não commitados antes da confirmação e cancela se o conteúdo mudar depois da prévia (#96).
- Quando o banco em disco não abre, o app mostra o motivo em um aviso fixo e bloqueia a interface em modo somente leitura para evitar alterações que seriam perdidas ao fechar (#94).
- Servidores MCP por HTTP agora são sinalizados como não suportados nos provedores de API, sem tentar conectá-los como se estivessem disponíveis (#93).
- Falhas ao consultar atualizações agora aparecem no indicador da versão e na janela de atualização; a publicação exige builds de macOS e Linux, com Windows adiado (#95).
- Formulário de novo projeto com uma só rolagem, botões sempre visíveis e fundo igual em todos os temas (#128).
- Com vários repositórios no projeto, o painel de controle de versão lê branch e histórico do repositório selecionado, não da raiz.

### Adicionado
- A thread criada no chat do projeto abre em tela cheia, com **Chat principal** no topo para voltar. Ao lado dela abre um painel por vez, no lugar do painel dividido (#175):
  - **Revisar** junta as alterações da thread por arquivo e mostra a falha do Quality Gate na linha do código, com "Corrigir" e comentário por linha.
  - **Ambiente** reúne ambiente ativo, contas de nuvem, variáveis (segredos mascarados), repositórios e integrações.
  - **Terminal** abre na worktree da thread, quando há uma, e continua rodando com o painel escondido.
- Plugin do **Jira Cloud** em Módulos: login pelo navegador, linha **Tickets** na coluna lateral com os abertos atribuídos a você, "Começar conversa" a partir de um ticket, e o servidor MCP do Jira entregue aos agentes.
- Agentes via API passam a usar servidores MCP por HTTP, além dos `stdio`.
- A coluna lateral lista os repositórios do projeto com a branch, o PR aberto e o pipeline quebrado de cada um; os alterados na conversa atual aparecem primeiro, destacados, e o clique abre o painel Git no repositório.
- Novo setup de projetos em três passos: **Projeto** (nome, descrição, ícone e cor), **Conexão** (perfil do Git, transporte e GitHub) e **Contexto** (pastas e repositórios) (#118, #75).
- Contexto com várias pastas e com repositórios do GitHub: um, vários ou a organização inteira, clonados com progresso e cancelamento (#118).
- 76 ícones e 20 cores para representar o projeto (#118).
- Coluna lateral única no lugar da barra de ícones, com atalho `Ctrl/⌘+B` e controles de janela dedicados (#120).
- Nova crate `agork-cloud` e seção **Conta Agork** em Settings para login por código no `agork-server`, registro de dispositivo, sincronização de skills ao abrir e sob demanda (com backup local em conflitos), gateway de modelos como provedor selecionável (`agork-cloud`) e fila offline de totais de uso (#114, #115, #116, #117).
- Tela de **Histórico de execuções** no painel de Workflow consumindo `list_workflow_runs` (#108).
- Restauração de backup ZIP (`restore_agork_settings`) e inclusão de workflows, conversas e ambientes no backup exportado (#107).
- Persistência incremental de conversas/mensagens no SQLite (migração v5) com carregamento paginado e deduplicação de diffs por hash sob demanda (#99, #100).
- Botão explícito **Modo plano** no chat, substituindo a detecção automática por palavras-chave (#102).
- Orquestrador de fila, plano por passos e delegação `@agente` no motor `agork-core` (#112).
- Geração automática do contrato TypeScript de comandos Tauri (`src/generated/tauri-commands.ts`) com verificação `check:contract` (#113).

### Alterado
- Componentes redesenhados nos oito temas: seleção em bloco cheio na cor do tema, controles segmentados em relevo, abas ligadas ao conteúdo, superfícies tingidas pela cor do tema, menus translúcidos que crescem a partir do botão e luz nos botões perto do cursor. As contagens de linhas alteradas ganharam contraste (#158).
- A coluna lateral mostra um projeto por vez: um seletor no topo (com busca, fixar, propriedades e remover) e, abaixo, o chat e as conversas do projeto. ⌘/Ctrl+1 a 9 trocam de projeto, e o seletor avisa quando outro projeto tem algo pendente ou rodando.
- Seletor de projeto movido para abaixo da navegação global na coluna lateral (com `Precisa de atenção` limitado a 3 itens + `Ver todas` na zona global e ocultação do seletor na Caixa de entrada) (#135).
- A coluna lateral mostra um projeto por vez: um seletor no topo (com busca, fixar, propriedades e remover) e, abaixo, o chat e as conversas do projeto (#130).
- Menos travamentos ao redimensionar o divisor e durante o streaming do chat: preferências gravadas com atraso e rolagem sem layout síncrono (#126).
- `commands.rs` dividido em 10 módulos por assunto em `src-tauri/src/commands/` e remoção de comandos/wrappers sem uso (#110, #113).
- Migração automática de workflows legados (`workflow_order`) para workflows salvos no SQLite e remoção de `api/workflow.ts` (#111).
- Chaves de provedores migradas de `secrets.json` em texto puro para `~/.agork/secrets.enc` criptografado com AES-256-GCM + Argon2id (#106).
- Snapshot de arquivos alterados agora usa `git status --porcelain` em repositórios Git (#101).
- Comandos longos (Quality Gate com progresso e cancelamento, worktrees, instalação/scan de skills e listagem de sessões CLI lendo só o início do arquivo) movidos para `spawn_blocking` fora da thread da janela; contagens de sessões parciais agora são indicadas na lista (#97).
- Otimização de streaming com store externo (`chatStreamStore`), callbacks estáveis na busca global e linha de mensagem memoizada (#98).
- A barra de ícones deu lugar a uma coluna lateral única; no macOS e Windows, recolher a coluna não cria mais uma faixa no topo e o botão de reabrir fica na linha do cabeçalho, alinhado aos botões nativos (#120).

### Corrigido
- Barra de contexto agora separa **Contexto** (ocupação da janela na última chamada ao modelo via `ContextWindow`, com `contextWindow` real da CLI do Claude Code e marcação `≈` para estimativas) de **Consumo da conversa** (soma total de tokens), eliminando falsos alertas de 100% em conversas curtas (#140).
- Removido ouvinte duplicado de `agork:inbox-decision` que executava o passo 1 duas vezes ao aprovar plano por passos na Caixa de entrada (#85).
- Evento `done` agora filtra aprovações pendentes e execuções por `runId`, evitando apagar a aprovação de outra execução ativa (#86).
- Botão **Parar** em `ChatCentral` e `PainelWorkflow` agora envia `runId` ao `cancel_run`, evitando cancelar execuções de outras conversas/projetos (#87).
- Dev server agora inicia em grupo de processos próprio e encerra toda a árvore ao parar e ao fechar o app (#88).
- `start_run` agora aceita `worktreePath` para executar threads com worktree diretamente na pasta da worktree (#89).
- Subagentes paralelos agora usam identificador único na worktree e retornam erro em vez de rodar sem isolamento na pasta principal quando a criação falha (#90).
- Subagentes nativos agora são oferecidos também na conversa comum sem adicioná-los ao workflow (#91).
- Ativar ambiente não altera mais o contexto Kubernetes global do computador; comando `kube_use_context` removido (#92).
- Teste de servidores MCP HTTP agora realiza conexão real (JSON-RPC `initialize` + fallback SSE) e provedores de API avisam quando MCP HTTP não é suportado (#93).
- Banner fixo e bloqueio de edição quando o SQLite cai para banco em memória (#94).
- Erros na verificação de atualização deixam de ser ignorados em silêncio (#95).
- Remoção de worktree com alterações não commitadas agora lista os arquivos e exige confirmação explícita (#96).
- Comandos `sudo` executados com a senha em memória agora são exibidos ao usuário (#103).
- Consultas do painel GitHub agora rodam em paralelo, reportam erros parciais e diferenciam `offline` de `invalid_token` (#104).
- Marketplace de skills agora consulta fontes em paralelo e informa qual fonte falhou (#105).

## [v0.5.8] - 2026-12-30

### Adicionado
- Nova seção **Projetos** em **Settings** centralizando foco, tema inline, agentes habilitados (ordenados pelo workflow global), conexão GitHub + Git/SSH por projeto, Vault/Environments por projeto e vínculo de secrets do Vault para MCPs (#72, #77).
- Nova seção **Profiles** em **Settings** com os perfis `General`, `DevOps` e `Developer` e gerenciamento de skills, plugins e connectors por perfil (#78).
- Campo **Foco** (`General`, `DevOps`, `Developer`) no Step 1 e conexão de conta GitHub + profile `~/.ssh/config` no Step 3 do wizard de novo projeto (#73, #75).
- Gestão visual de **Workflow** migrada para canvas interativo horizontal com **React Flow (`@xyflow/react`)**, nós customizados, status em tempo real e conexões drag-and-drop (#79).
- Injeção automática de `GITHUB_TOKEN` e `GH_TOKEN` do projeto conectado no Agork para agentes e subagentes, eliminando a dependência de `gh auth login` (#80).

### Alterado
- Opção `Create new folder` renomeada para `Create new project` no wizard de novo projeto (#73).
- Removido o item `Project settings` do menu de contexto do projeto na barra lateral, centralizando toda configuração em Settings (#76).

### Corrigido
- Persistência da conexão GitHub ao reiniciar o app, com fallback global, cache de metadados para falhas transitórias de rede e suporte a renovação automática via `refresh_token` (#71).
- Corrigido crash de renderização ao clicar em **"Assumir tema do chat"** no Step 2 do wizard de novo projeto (#74).
- Corrigido cálculo da janela de contexto no chat para usar o snapshot do último turno em vez de somar `inputTokens` de múltiplos tool calls.

## [v0.5.7-beta.1] - 2026-12-28

### Adicionado
- Suporte ao provedor **Muse Spark (Meta)** com endpoint direto (`https://api.llama.com/compat/v1`) e chave isolada no cofre do sistema (#61).
- Suporte ao provedor **AWS Bedrock** com foco inicial na família **Amazon Nova** (`amazon.nova-pro-v1:0`, `amazon.nova-lite-v1:0`, `amazon.nova-micro-v1:0`, `amazon.nova-premier-v1:0`) via endpoint OpenAI-compatible direto e chave isolada no cofre (#62).
- Detecção automática de clusters Amazon EKS e configuração do contexto `kubeconfig` isolado (`~/.agork/kubeconfigs/<env_id>.yaml`) ao criar novos ambientes (#63).
- Acesso isolado dos agentes aos environments configurados, injetando exclusivamente variáveis, credenciais e `KUBECONFIG` do ambiente ativo sem fallback silencioso para o host (#64).
- Realinhamento estruturado de agentes após a classificação (`/setup` / `agent-classifier`): comando `apply_agent_realignment` no backend, card de confirmação **Antes → Depois** no chat (`RealignmentCard`), atualização imediata de Agentes/Workflow e sincronização de `.agork/setup.json` (#55).

### Corrigido
- Fila visível de mensagens no chat (`enfileirarPedido`) unificada em todos os fluxos (revisão de plano, passos e delegação), garantindo preservação de origem (`projectRoot`/`chatId`) e atualização visual consistente (#32).
- Botão **Verificar novamente** em **Configurações → Tools → Git & GitHub** protegido contra truncamento (`flexShrink: 0`) para exibir sempre o label completo (#35).

## [v0.5.6] - 2026-12-28

### Alterado
- Adoção de layout em linhas retas (edge-to-edge com divisores de 1px) no Agork Desktop, removendo a separação em bolhas, os cantos arredondados específicos de Linux e as curvas das abas divididas para unificar a UI entre macOS, Linux e Windows (#58).
- Separação visual do rail de ícones (`IconRail`) da barra lateral de projetos por contraste de cor (`--agork-rail-bg`), removendo a linha vertical divisória (#58).
- Cabeçalho das threads unificado em uma única linha, reunindo título, informações de contexto e controles de maximizar/fechar diretamente na barra superior da thread (#58).

## [v0.5.5] - 2026-12-25

### Corrigido
- Inventário de agentes no `/agent-classifier` agora recebe **todos os agentes cadastrados** no Agork Desktop (`store.list_agents()`), mesmo em conversas com um único agente selecionado, evitando campos `(não informado)` (#53).

### Alterado
- Orquestração do `/setup` atualizada para injetar automaticamente `agent-classifier` e `model-classifier` no contexto e executá-las em sequência, com saída objetiva em tabela sem geração de imagens ao final (#54).

## [v0.5.4] - 2026-12-24

### Adicionado
- Destaque em tempo real no canvas de Workflow com borda azul e badge **Trabalhando** nos cards de agentes em execução; clicar no card ativo leva diretamente para a thread correspondente (#49).
- Botão **Limpar lidas** na Inbox para remover todas as mensagens já lidas, mantendo intactas as mensagens não lidas até que sejam marcadas como lidas (#47).
- Skill padrão `simple-diagrams` para orientar agentes a gerarem diagramas técnicos simples (Mermaid, ASCII ou SVG minimalista) em vez de ilustrações 3D/pesadas (#44).
- Contador de tokens sempre visível no final das mensagens do assistente e botão **Responder** nas ações da mensagem para citar e responder uma questão específica (#42).
- Mensagens do chat mais compactas e minimalistas: avatar inline (`26px`) à frente da mensagem com o nome no `Tooltip`, padding reduzido no balão e menor espaçamento vertical (#41).
- Títulos limpos e renomeáveis nas threads (duplo clique na sidebar) e busca global no conteúdo das mensagens em todas as threads e chats via `Ctrl+K` / botão Buscar (#38).
- Exibição da versão atual do Agork Desktop no rodapé da sidebar acima do ícone de Configurações, com indicador de nova versão disponível (#30).
- Autoatualização integrada com `tauri-plugin-updater` e `tauri-plugin-process`: verificação na inicialização e periódica, modal de confirmação com progresso de download, reinício automático após instalação e fallback para a página da release em formatos sem updater nativo (#30).
- Assinatura dos artefatos do updater e geração/publicação automática de `latest.json` no workflow `.github/workflows/release.yml` para macOS arm64, Linux AppImage e Windows NSIS (#30).

### Corrigido
- Otimização de performance no streaming e renderização do chat: coalescing de `TextDelta` no backend Rust (`EventContext` com janela de 32 ms) para reduzir tráfego IPC e memoização (`useMemo`) do agrupamento de threads, alterações/imagens recentes e mapa de agentes no `ChatCentral` (#48).
- Aprovação de plano agora registra a confirmação (`Plano aprovado.` / `Plan approved.`) apenas na thread em que o plano foi aprovado, sem criar uma nova thread isolada (#46).
- Aprovação de plano em um único clique (campo de comentário só aparece ao clicar em Reprovar, e roteamento explícito por `run_id` em execuções paralelas) (#45).
- Preservação de formatação Markdown e listas aninhadas (subitens em múltiplos níveis, inclusive misturando listas numeradas e com marcadores) em `TextoFormatado`, além de suporte a indentação/desindentação com `Tab` / `Shift+Tab` no compositor (#43).
- Feedback contínuo de atividade enquanto o agente trabalha: exibição do modelo/estado inicial, roteamento de `atividadePorThread` pelo `threadId` real de cada evento em execuções paralelas e limpeza correta ao concluir (#40).
- Otimização de performance da UI React/Mantine: debounce na gravação em disco do histórico durante streaming, eliminação de re-renders desnecessários da lista de threads/Spotlight (`React.memo` + `useMemo`) e `content-visibility: auto` nas mensagens do chat (#39).
- Execução multi-thread simultânea para threads/conversas e agentes distintos: o backend agora mantém múltiplas `RunSession` concorrentes por `run_id` e o frontend só enfileira mensagens quando enviadas na mesma thread para o mesmo agente, liberando imediatamente execuções paralelas em outras threads ou com outros agentes (#37, #32).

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
