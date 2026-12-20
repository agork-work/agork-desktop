---
name: agork-release
description: Procedimento passo a passo para preparar, validar, publicar e anunciar uma nova release do Agork Desktop (versionamento, CI multiplataforma, screenshots, tag/workflow e GitHub Discussion).
---

# Processo de Release — Agork Desktop

Use esta skill sempre que for preparar, fechar ou publicar uma nova versão (`minor`, `major` ou `release`) em `agork-work/agork-desktop`.

---

## 1. Preparação da Versão

1. Garanta que `main` está atualizada (`git checkout main && git pull --ff-only origin main`).
2. Abra a GitHub Issue em `agork-work/agork-desktop` (se ainda não existir) com contexto, critérios de aceite e classificação (`minor`, `major` ou `release`).
3. Crie a branch a partir de `main`: `release-v<versao>-<ticket-number>`.
4. Atualize a versão nos arquivos:
   - `Cargo.toml` (`[workspace.package] version`)
   - `apps/desktop/package.json` (`"version"`)
   - `apps/desktop/src-tauri/tauri.conf.json` (`"version"`)
   - `CHANGELOG.md` (nova seção `## [v<versao>] - AAAA-MM-DD`)
5. Execute `npm --prefix apps/desktop run build` para regenerar `apps/desktop/src/generated/release-notes.json`.

---

## 2. Validação Pré-PR (Local + Multiplataforma)

Execute todos os portões obrigatórios antes do push:

```bash
npm --prefix apps/desktop run build
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

- Verifique se qualquer código condicional de SO (`macos`, `linux`, `windows`) não gera `dead_code` ou erro de compilação nos outros sistemas (especialmente em alvos `#[cfg(test)]`).

---

## 3. Screenshots e Pull Request

1. Para mudanças visuais relevantes, salve screenshots limpos em `docs/media/releases/v<versao>/` (preferencialmente capturados do app nativo buildado, sem banners de erro de IPC).
2. Faça push da branch `release-v<versao>-<ticket-number>` e abra o Pull Request para `main` contendo:
   - Resumo objetivo do que mudou e do que foi corrigido.
   - `Closes #<ticket-number>`.
   - Checklist de validação.
3. Aguarde **todos os 3 checks do CI** (`macos-latest`, `ubuntu-24.04`, `windows-latest`) ficarem verdes.
4. Enquanto o PR estiver aberto, qualquer ajuste adicional da mesma versão entra na mesma branch.

---

## 4. Publicação da Release (Pós-Merge)

1. Após o merge do PR na `main`, lembre-se de que o merge dispara apenas `ci.yml` (validação da `main`), **não** `release.yml`.
2. Dispare a release por um dos dois caminhos:
   - **Tag**: `git checkout main && git pull --ff-only && git tag v<versao> && git push origin v<versao>`
   - **Manual**: **GitHub Actions → Release → Run workflow** (`workflow_dispatch`).
3. Confirme que a release `Agork v<versao>` foi publicada em `https://github.com/agork-work/agork-desktop/releases/tag/v<versao>`.

---

## 5. Anúncio no GitHub Discussions

1. Crie (ou atualize) uma discussão na categoria **Announcements** em `agork-work/agork-desktop/discussions`:
   - Título: `Release v<versao> — <resumo curto>`
   - Link direto para a release publicada (`releases/tag/v<versao>`).
   - Lista clara do que mudou e do que foi corrigido.
   - Screenshots embutidos apontando para a branch **`main`** (`https://raw.githubusercontent.com/agork-work/agork-desktop/main/docs/media/releases/v<versao>/...`), nunca para a branch temporária de release.
