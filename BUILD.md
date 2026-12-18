# BUILD — agork-desktop

Guia para preparar o ambiente, rodar em desenvolvimento e gerar o build do **Agork Desktop** (Tauri + Rust + React/Vite).

## Pré-requisitos

- **Rust**: toolchain definida em `rust-toolchain.toml` (MSRV `1.85`)
- **Node.js**: `>= 22`
- **Gerenciador de pacotes**: `npm` (ou `pnpm` conforme lockfile em `apps/desktop`)
- **Dependências do sistema para Tauri v2**:
  - **macOS**: Xcode Command Line Tools (`xcode-select --install`)
  - **Linux (Debian/Ubuntu)**: `libwebkit2gtk-4.1-dev`, `build-essential`, `curl`, `wget`, `file`, `libxdo-dev`, `libssl-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev`
  - **Windows**: WebView2 e Visual Studio C++ Build Tools

## Instalação de dependências

```bash
cd apps/desktop
npm install
```

## Desenvolvimento local

```bash
cd apps/desktop
npm run tauri dev
```

## Build de produção (local)

### 1. Validar workspace Rust

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets
cargo test --workspace
```

### 2. Gerar build do frontend e pacote Tauri

```bash
cd apps/desktop
npm run build
npm run tauri build
```

Os artefatos gerados ficam em `target/release/bundle/` (nunca commitar artefatos de build ou instaladores no repositório).

## Notas de release

- Antes de gerar uma release, atualize `CHANGELOG.md` e confira a versão em `Cargo.toml`, `apps/desktop/package.json` e `apps/desktop/src-tauri/tauri.conf.json`.
- Siga as regras de versionamento e branches em `.skill/agork-workflow/SKILL.md`.
