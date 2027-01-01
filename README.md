# Agork

**Orquestrador de agentes de IA para desktop.**  
Combine múltiplos provedores e CLIs de IA em um único workspace com chat em threads, streaming em tempo real, inspeção de ferramentas, controle de arquivos alterados, workflows visuais, terminal integrado, Git e gestão segura de segredos.

Núcleo em **Rust**, interface desktop em **Tauri 2 + React + Mantine + React Flow + xterm.js**.

---

## Screenshots

> Adicione os prints do app em `docs/screenshots/` com os nomes abaixo para exibição automática no README:

| Workspace & Chat com Threads | Atividade de Ferramentas & Diffs |
|---|---|
| ![Workspace e Chat](docs/screenshots/chat-workspace.png) | ![Ferramentas e Alterações](docs/screenshots/tools-and-changes.png) |

| Canvas de Workflows | Configurações & Agentes |
|---|---|
| ![Workflows](docs/screenshots/workflow-canvas.png) | ![Configurações](docs/screenshots/settings-agents.png) |

---

## Como o Agork funciona

1. **Multi-provedor e Multi-CLI:** conecte agentes usando **Claude Code** (`claude`), **Codex** (`codex`), **Antigravity** (`agy`), **OpenCode** (`opencode`) ou provedores **OpenAI-compatible** (Google AI Studio, NVIDIA NIM, Z.ai, Cloudflare Workers AI, OpenRouter e endpoints customizados).
2. **Chat por projeto com Threads e Ciclo de Vida:**
   - Cada conversa inicia uma thread **Em progresso** (indicador amarelo) no chat principal e no menu lateral.
   - Feche a thread quando concluir (clicando no indicador ou escrevendo *"pode fechar essa thread"*) para marcá-la como **Concluída** (check verde) — e reabra quando quiser.
   - Fixe mensagens importantes (**Pin**) no topo do chat principal para acesso rápido.
3. **Streaming & Atividade de Ferramentas:**
   - Respostas em streaming em tempo real (`text-delta`).
   - Painel retrátil de atividade de ferramentas com cronômetro ao vivo, visualização do comando/entrada em monospace, saída completa e botões de cópia.
   - Card de arquivos alterados com diff visual e reversão individual ou em lote (*Undo*).
4. **Workflows, Skills, MCP e Segurança:**
   - Fluxos visuais com múltiplos agentes, delegação e aprovação humana.
   - Skills globais (`~/.agork/skills/`) e por projeto (`<projeto>/.agork/skills/`).
   - Servidores MCP (`stdio` e `http`) e armazenamento local criptografado de credenciais. As chaves de provedores ficam em `~/.agork/secrets.enc`, com chave derivada do usuário e do diretório pessoal. Os segredos do ambiente ficam em `~/.agork/vault.enc`, protegido por senha mestra.

---

## Instalação

Baixe o instalador da versão mais recente na página de **[Releases](../../releases)**:

- **macOS (Apple Silicon arm64):** `Agork-<versão>-macos-arm64.dmg`
  - *Nota:* enquanto os pacotes não forem assinados/notarizados, na primeira abertura use **Clique direito → Abrir** ou execute:
    ```bash
    xattr -dr com.apple.quarantine /Applications/Agork.app
    ```
- **Windows (x86_64):** `Agork_<versão>_x64-setup.exe` (NSIS) ou `Agork_<versão>_x64_en-US.msi`
- **Linux (x86_64):** `Agork_<versão>_amd64.deb` ou `Agork-<versão>-linux-x86_64.AppImage`

---

## Estrutura do Projeto

```text
agork/
├── apps/desktop/           # App Tauri 2 (src/ = React/Mantine, src-tauri/ = backend Rust)
├── crates/
│   ├── agork-core/         # Domínio, skills, projetos, harness e motor de workflows
│   ├── agork-store/        # Persistência SQLite (~/.agork/agork.db) e cofre de chaves
│   └── agork-adapters/     # Adaptadores de CLIs e APIs OpenAI-compatible (SSE + tools)
├── packaging/              # Scripts de empacotamento (macOS .dmg, Linux .deb/AppImage)
├── scripts/                # Scripts auxiliares locais (ex.: build-e-rodar.sh)
└── .github/workflows/      # CI (macOS/Linux/Windows) e Release multiplataforma
```

O contrato de comandos e eventos entre backend Rust e frontend React está documentado em [`apps/desktop/CONTRATO.md`](apps/desktop/CONTRATO.md).

---

## Desenvolvimento

### Pré-requisitos

- **Rust stable** (definido em `rust-toolchain.toml`)
- **Node.js 22+** e `npm`
- **Linux:** dependências do WebKitGTK 4.1:
  ```bash
  sudo apt-get install -y libwebkit2gtk-4.1-dev librsvg2-dev libdbus-1-dev build-essential file patchelf
  ```
- **Windows:** WebView2 (já presente no Windows 10/11) e Visual Studio C++ Build Tools.

### Comandos principais

```bash
# Instalar dependências do frontend (uma vez)
npm --prefix apps/desktop ci

# Rodar em modo desenvolvimento (Vite + Tauri)
npm --prefix apps/desktop run tauri dev

# Validar frontend (TypeScript + Vite build)
npm --prefix apps/desktop run build

# Rodar testes e lint do workspace Rust
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

No macOS, para gerar o build release, criar o `.dmg` em `dist/` e abrir o app automaticamente:

```bash
./scripts/build-e-rodar.sh
```

---

## Como gerar uma Release

A pipeline em [`.github/workflows/release.yml`](.github/workflows/release.yml) gera automaticamente os instaladores para **macOS arm64**, **Linux x86_64** e **Windows x86_64** e publica a GitHub Release com changelog:

- **Via Tag (recomendado):**
  ```bash
  git tag v0.3.0
  git push origin v0.3.0
  ```
- **Manual:** na aba **Actions → Release → Run workflow**, informando a versão desejada.

---

## Como Contribuir

1. Faça um fork e crie uma branch a partir da `main`: `git checkout -b feat/minha-melhoria`
2. Mantenha o código formatado e sem avisos:
   - `cargo fmt --all`
   - `cargo clippy --workspace --all-targets -- -D warnings`
   - `cargo test --workspace`
   - `npm --prefix apps/desktop run build`
3. Se alterar comandos ou eventos Tauri, atualize [`apps/desktop/CONTRATO.md`](apps/desktop/CONTRATO.md).
4. Abra um Pull Request descrevendo o contexto, a mudança e como testar (inclua screenshots para mudanças de UI).

---

## Licença

Dual-licensed sob **MIT** ou **Apache-2.0**. Veja [`LICENSE-MIT`](LICENSE-MIT) e [`LICENSE-APACHE`](LICENSE-APACHE).
