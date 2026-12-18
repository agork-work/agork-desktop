---
name: agork-workflow
description: Padrão oficial da organização agork-work para versionamento, branches de release, GitHub Issues, changelog, build e higiene de repositório.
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

---

## 2. Versionamento e Nomenclatura de Branches

Todo pedido segue uma versão e uma branch criada a partir de `main`:

| Tipo de pedido | Classificação | Padrão da branch | Exemplo |
| --- | --- | --- | --- |
| Pedidos pequenos (ajustes, correções pontuais) | `minor` | `release-v0.1.x-<ticket-number>` | `release-v0.1.2-14` |
| Pedidos médios (melhorias relevantes, refatorações) | `major` | `release-v0.x.x-<ticket-number>` | `release-v0.2.0-27` |
| Novos recursos (features completas / marcos) | `release` | `release-vx.x.x-<ticket-number>` | `release-v1.0.0-35` |

### Regra importante para `minor`
- Uma `minor` **não precisa nem deve ser apenas um pedido isolado**: várias requests pequenas podem ser agrupadas na mesma `minor` antes de fechar a release, referenciando todas as issues incluídas no `CHANGELOG.md` e no Pull Request.

---

## 3. Arquivos obrigatórios em todo repositório

Todo repositório da organização `agork-work` deve manter atualizados:

1. **`CHANGELOG.md`**: histórico cronológico das alterações por versão/release.
2. **`BUILD.md`**: instruções claras de pré-requisitos, desenvolvimento e build (no `agork-server`, foco em build local).
3. **`.gitignore`**: bloqueio explícito de arquivos sensíveis, segredos, dados locais e artefatos que não podem ir em uma release (`.env*`, `.secrets/`, `.agork/`, builds, logs, etc.).
4. **`.skill/`**: esta definição de fluxo e quaisquer skills específicas do repositório.

---

## 4. Checklist antes de abrir PR / gerar Release

- [ ] Issue aberta e vinculada ao PR (`Closes #<ticket-number>`).
- [ ] Branch seguindo o padrão `release-v<versao>-<ticket-number>`.
- [ ] `CHANGELOG.md` atualizado com todas as mudanças e issues da versão.
- [ ] `BUILD.md` atualizado caso algum passo de build tenha mudado.
- [ ] Nenhum arquivo sensível, temporário ou artefato de build incluído no commit (`.gitignore` respeitado).
- [ ] Build e testes locais executados com sucesso conforme `BUILD.md`.
- [ ] Documentação e screenshots atualizados no repositório `agork-work/README` quando houver mudança visual ou de recurso.
