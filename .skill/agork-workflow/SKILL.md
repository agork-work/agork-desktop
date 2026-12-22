---
name: agork-workflow
description: Padrão oficial da organização agork-work para GitHub Issues, versionamento, branches de release, qualidade (CI multiplataforma), changelog e higiene de repositório.
---

# Fluxo de Trabalho — agork-work

Este documento define as regras obrigatórias para todos os repositórios da organização [`agork-work`](https://github.com/agork-work/):

- `agork-desktop` (`https://github.com/agork-work/agork-desktop`)
- `agork-server` (`https://github.com/agork-work/agork-server`)
- `agork-editor` (`https://github.com/agork-work/agork-editor`)
- `README` (`https://github.com/agork-work/README`)

---

## 1. Todo trabalho começa em uma GitHub Issue

- Nenhuma alteração de código, correção ou novo recurso deve ser iniciada sem uma **Issue** aberta no repositório correspondente no GitHub.
- A Issue deve conter:
  - **Contexto / Problema** ou objetivo da funcionalidade.
  - **Critérios de aceite** claros.
  - **Classificação de release**: `minor`, `major` ou `release`.
- O número da Issue (`ticket-number`) é obrigatório no nome da branch e referenciado nos commits/PRs (ex.: `Closes #42`).
- Ao usar `gh` CLI em máquinas com múltiplas contas, garanta que a conta com acesso à organização `agork-work` esteja ativa (`gh auth status` / `gh auth switch`).

---

## 2. Versionamento e Nomenclatura de Branches

Todo pedido segue uma versão e uma branch criada a partir de `main` (nunca commitar ou dar push direto na `main`):

| Tipo de pedido | Classificação | Padrão da branch | Exemplo |
| --- | --- | --- | --- |
| Pedidos pequenos (ajustes, correções pontuais) | `minor` | `release-v0.x.y-<ticket-number>` | `release-v0.4.2-5` |
| Pedidos médios (melhorias relevantes, refatorações) | `major` | `release-v0.x.0-<ticket-number>` | `release-v0.5.0-27` |
| Novos recursos (features completas / marcos) | `release` | `release-vx.0.0-<ticket-number>` | `release-v1.0.0-35` |

### Regra importante para `minor`
- Uma `minor` **não precisa ser apenas um pedido isolado**: enquanto o PR da branch `release-v...` ainda não foi mergeado na `main`, novas correções pequenas e ajustes solicitados fazem parte da **mesma release** e devem ser commitados na mesma branch, atualizando `CHANGELOG.md` e o PR.

---

## 3. Arquivos obrigatórios em todo repositório

Todo repositório da organização `agork-work` deve manter atualizados:

1. **`AGENTS.md`**: regras operacionais e arquiteturais do repositório para contribuidores e assistentes.
2. **`CHANGELOG.md`**: histórico cronológico das alterações por versão/release.
3. **`BUILD.md`**: instruções claras de pré-requisitos, desenvolvimento e build.
4. **`.gitignore`**: bloqueio explícito de arquivos sensíveis, segredos, dados locais e artefatos de build (`.env*`, `.secrets/`, `.agork/`, `target/`, instaladores, logs).
5. **`.skill/`**: skills oficiais do repositório (`agork-workflow`, `agork-release`, etc.).

---

## 4. Checklist obrigatório antes de Push / PR

- [ ] Issue aberta e vinculada ao PR (`Closes #<ticket-number>`).
- [ ] Branch seguindo o padrão `release-v<versao>-<ticket-number>` criada a partir de `main`.
- [ ] `CHANGELOG.md` atualizado com todas as mudanças e issues da versão.
- [ ] `BUILD.md` atualizado caso algum passo de build tenha mudado.
- [ ] Nenhum arquivo sensível, temporário ou artefato de build incluído no commit (`.gitignore` respeitado).
- [ ] Validação local completa executada com sucesso:
  - `npm --prefix apps/desktop run build` (`tsc --noEmit && vite build`)
  - `cargo fmt --all -- --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test --workspace`
- [ ] Código específico de plataforma protegido corretamente com `#[cfg(...)]` (compatível com macOS, Ubuntu e Windows no CI).
- [ ] Documentação, screenshots (`docs/media/releases/v<versao>/`) e GitHub Discussion atualizados quando houver mudança visual ou nova release (ver `.skill/agork-release/SKILL.md`).
