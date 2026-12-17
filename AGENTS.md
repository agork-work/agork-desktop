# Agork — Orientações para Assistentes

Este projeto segue as orientações gerais do workspace raiz (`../../AGENTS.md`) e as regras específicas abaixo:

## Regras de Git

- **É proibido fazer commit ou push direto na branch `main`.**
- Toda alteração deve ser feita em uma **feature branch** (ex.: `feat/<descricao>`, `fix/<descricao>`, `chore/<descricao>`) criada a partir de `main`, e integrada via Pull Request.

## Versionamento

- **Minor** (ex.: `0.2.x` -> `0.2.x+1`): cada mudança, correção ou melhoria incremental.
- **Major** (ex.: `0.x.0` -> `0.x+1.0`): quando um recurso novo é adicionado.
- **Release** (ex.: `x.0.0` -> `x+1.0.0`): quando vários recursos novos são adicionados e consolidados.
