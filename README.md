# Agork

Orquestrador de agentes de IA para desktop. O núcleo é em Rust; a interface é [Tauri 2](https://tauri.app/) com React, [Mantine](https://mantine.dev/), [React Flow](https://reactflow.dev/) e [xterm.js](https://xtermjs.org/).

Os agentes rodam por meio das ferramentas que você já usa: Claude Code, Codex e Antigravity (`agy`). Cada agente tem um papel, uma ferramenta, um modelo, um modo de permissão e skills. Os agentes são ligados em workflows com aprovação humana do plano.

**Status:** Fase 1 em andamento. Veja o roteiro de aceitação em `documentos/agork/aceitacao-fase-1.md`.

## Requisitos

- macOS arm64 (Apple Silicon) ou Linux x86_64
- Rust stable (o `rust-toolchain.toml` define o canal)
- Node.js com npm (frontend e CLI do Tauri, em `apps/desktop`)
- Linux: WebKitGTK 4.1 e afins (`sudo apt-get install -y libwebkit2gtk-4.1-dev librsvg2-dev libdbus-1-dev build-essential file patchelf`)
- Para usar o app: as CLIs das ferramentas instaladas e autenticadas (`claude`, `codex`, `agy`)

## Desenvolvimento

```bash
npm --prefix apps/desktop ci                # dependências do frontend (uma vez)
npm --prefix apps/desktop run tauri dev     # abre o app (Vite com recarga + backend Rust)
cargo test --workspace                      # testes
cargo clippy --workspace --all-targets -- -D warnings
npm --prefix apps/desktop run build         # tipos e build do frontend
```

O contrato entre o backend e o frontend (comandos, eventos e códigos de erro) está em `apps/desktop/CONTRATO.md`.

O teste do cofre de chaves do sistema não roda por padrão (pede permissão ao usuário):

```bash
cargo test -p agork-store -- --ignored
```

## Dados do usuário

- `~/.agork/agork.db`: agentes, workflows e configurações (SQLite).

Projetos novos recebem um `AGENTS.md` com o modo de desenvolvimento básico: o agente conversa e só altera arquivos quando solicitado. Skills associadas ao agente continuam ativas. Edite o `AGENTS.md` do projeto para personalizar as instruções.
- `~/.agork/skills/`: skills globais.
- `<projeto>/.agork/skills/`: skills de cada projeto.
- Chaves de API: no cofre do sistema (Keychain no macOS, Secret Service no Linux), nunca em arquivos.

## Instaladores

```bash
./packaging/macos/build-dmg.sh      # dist/Agork-<versão>-macos-arm64.dmg
./packaging/linux/build-deb.sh      # dist/Agork_<versão>_amd64.deb
./packaging/linux/build-appimage.sh # dist/Agork-<versão>-linux-x86_64.AppImage
```

Ao atualizar e compilar o app no macOS, use `./scripts/build-e-rodar.sh`: além de gerar e abrir
o build atualizado, o script cria automaticamente um novo `.dmg` versionado em `dist/`. Para
gerar o build e o `.dmg` sem abrir o aplicativo, use `./scripts/build-e-rodar.sh --so-build`.

Os três usam o build do Tauri (`tauri build`), que compila o frontend e o backend em release. No Linux o Tauri monta o pacote; no macOS ele gera o `Agork.app` e o script cria o `.dmg` com `hdiutil create`, porque o `.dmg` do Tauri falha de forma intermitente ao desmontar o volume. Ícones em `apps/desktop/src-tauri/icons`; versão, categoria e metadados em `apps/desktop/src-tauri/tauri.conf.json`. No Linux não precisa de `cargo-deb` nem `appimagetool`: o Tauri baixa o linuxdeploy na primeira vez.

Após um push de merge para `main`, a release é criada automaticamente quando o workflow `CI` termina com sucesso. Cada release publica o `.dmg` para macOS arm64 e os pacotes `.deb` e AppImage para Linux x86_64. A página da release inclui links diretos para cada instalador. A versão usa a linha major/minor de `tauri.conf.json` e o número sequencial da execução de release.

Os pacotes não são assinados nem notarizados. No macOS, na primeira abertura, use clique direito > Abrir, ou remova o atributo de quarentena:

```bash
xattr -dr com.apple.quarantine /Applications/Agork.app
```

O `.dmg` foi gerado e conferido no macOS arm64. O AppImage e o `.deb` ainda precisam ser gerados e testados num Linux x86_64.

## Estrutura

- `crates/agork-core`: domínio, skills, projetos, configurações, contrato das ferramentas e motor de workflow. Sem interface nem banco.
- `crates/agork-store`: persistência em SQLite e cofre de chaves.
- `crates/agork-adapters`: adaptadores das CLIs (Claude Code, Codex, Antigravity).
- `apps/desktop`: app Tauri. `src/` é o frontend (React); `src-tauri/` é o backend que expõe os comandos.
- `packaging/`: scripts de geração dos instaladores.
- `archive/agork-app-gpui`: a interface GPUI anterior e seus arquivos de empacotamento, guardados para consulta.
- `.github/workflows/`: CI (testes e lint em macOS arm64 e Linux x86_64) e release (após CI bem-sucedido na `main`).

## Licença

MIT OR Apache-2.0. O repositório permanece privado até decisão de abrir o código.
