# Changelog — agork-desktop

Todas as alterações relevantes do **Agork Desktop** são registradas neste arquivo.

O projeto segue o fluxo de releases da organização **agork-work** (ver `.skill/agork-workflow/SKILL.md`).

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
