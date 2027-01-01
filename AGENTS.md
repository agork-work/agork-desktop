# Agork — Orientações para Contribuidores e Assistentes

Este documento define as regras obrigatórias para qualquer alteração no repositório **Agork Desktop** (`https://github.com/agork-work/agork-desktop`). Antes de modificar qualquer arquivo, leia este guia e consulte as skills em `.skill/`.

## Skills do Repositório

- **Fluxo de desenvolvimento, Issues, branches e CI**: `.skill/agork-workflow/SKILL.md`
- **Checklist completo de release, screenshots e GitHub Discussions**: `.skill/agork-release/SKILL.md`

---

## 1. Regras de Git e GitHub Issues

- **Todo trabalho começa em uma GitHub Issue** aberta em `agork-work/agork-desktop` contendo:
  - **Contexto / Problema** (ou objetivo da funcionalidade)
  - **Critérios de aceite** claros
  - **Classificação de release**: `minor`, `major` ou `release`
- **É proibido fazer commit ou push direto na branch `main`.**
- Toda alteração deve ser feita em uma **branch de release** criada a partir de `main`, seguindo o padrão:
  - `minor` (ajustes, correções pontuais): `release-v0.x.y-<ticket-number>` (ex.: `release-v0.4.2-5`)
  - `major` (melhorias relevantes, novos recursos médios): `release-v0.x.0-<ticket-number>` (ex.: `release-v0.5.0-12`)
  - `release` (marcos / consolidação de vários recursos): `release-vx.0.0-<ticket-number>` (ex.: `release-v1.0.0-35`)
- **Agrupamento em `minor`**: enquanto o Pull Request da `minor` estiver aberto (antes do merge na `main`), novas correções pequenas e ajustes solicitados continuam sendo commitados e enviados na **mesma branch de release**.
- Todo Pull Request deve referenciar a Issue (`Closes #<ticket-number>`).

---

## 2. Versionamento e Arquivos Sincronizados

Ao preparar uma nova versão, mantenha a versão sincronizada em todos estes arquivos:

1. `Cargo.toml` (`[workspace.package] version`)
2. `apps/desktop/package.json` (`"version"`)
3. `apps/desktop/src-tauri/tauri.conf.json` (`"version"`)
4. `CHANGELOG.md` (nova seção `## [vX.Y.Z] - AAAA-MM-DD` com as mudanças e referências `#<ticket>`)
5. `apps/desktop/src/generated/release-notes.json` (regenerado automaticamente via `npm --prefix apps/desktop run build`)

---

## 3. Portões de Qualidade Obrigatórios (Antes de Push / PR)

O CI (`ci.yml`) executa em **macOS, Ubuntu 24.04 e Windows** com `-D warnings`. Antes de fazer push ou abrir/atualizar PR, execute localmente:

```bash
npm --prefix apps/desktop run build
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

- **Atenção multiplataforma (`#[cfg(...)]`)**: funções usadas apenas em um SO (ex.: macOS) devem usar `#[cfg(target_os = "macos")]` — ou `#[cfg(any(target_os = "macos", test))]` quando forem testadas em `#[cfg(test)]` — para evitar falhas de `dead_code` no Ubuntu e no Windows.
- **Higiene de repositório**: nunca commite segredos, `.env*`, `.agork/`, logs ou binários/instaladores (`target/`, `*.dmg`, `*.AppImage`, `*.msi`).

---

## 4. Fluxo de Release e Comunicação (Pós-Merge)

- O merge na `main` dispara o workflow de validação (`ci.yml`); quando o `CI` conclui com sucesso na `main` e a tag `vX.Y.Z` (versão de `tauri.conf.json`) ainda não existe, a publicação da release (`release.yml`) é disparada automaticamente via `workflow_run`.
- Também é possível disparar `release.yml` por **tag `vX.Y.Z`** ou manualmente via **Actions → Release (`workflow_dispatch`)**.
- Para mudanças visuais ou novas versões:
  - Salve os screenshots em `docs/media/releases/vX.Y.Z/`.
  - Publique/atualize uma **GitHub Discussion** na categoria **Announcements** com o resumo do que mudou, o que foi corrigido, os prints (apontando para a branch `main`) e o link direto da release publicada.

---

## 5. Invariantes Arquiteturais do Agork

- **Independência de provedores**: o Agork não deve depender de proxies externos ou serviços locais de terceiros (como FreeLLMAPI em `127.0.0.1:31415`). Cada provedor OpenAI-compatible conecta diretamente ao seu endpoint HTTPS oficial com chave isolada no armazenamento criptografado local (`~/.agork/secrets.enc`, AES-256-GCM, chave `openai-compatible:<provider>`). A chave de criptografia desse arquivo deriva do usuário e do diretório pessoal. Os segredos de ambientes usam `~/.agork/vault.enc`, protegido por senha mestra.
- **Persistência em disco**: dados autoritativos do usuário (histórico de chats e conversas de projetos) ficam em `~/.agork/` (ex.: `~/.agork/chat-history.json`, `~/.agork/project-chats/`), garantindo consistência entre desenvolvimento (`tauri dev`) e produção (`Agork.app`).
- **UI React / Mantine**: respeite `--agork-font-size` (configurado em Settings) e os temas claros/escuros em `apps/desktop/src/ui/themes.css`.
