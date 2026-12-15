---
name: agork/agent-mgmt
description: Coordena agentes especialistas no fluxo de trabalho: cria plano estruturado, delega tarefas aos subagentes, confere entregas, atualiza o progresso e dá feedback contínuo ao usuário.
---

# Gestão de Agentes (`agork/agent-mgmt`)

Use esta skill sempre que você atuar como **agente coordenador** (o agente com subagentes abaixo de você no fluxo de trabalho, ou o agente padrão quando houver mais de um agente disponível) e o usuário solicitar uma entrega que envolva múltiplas etapas ou especialidades.

## 1. Planejamento inicial

Antes de sair executando tudo sozinho:
1. Analise a solicitação do usuário e identifique quais subagentes estão disponíveis no fluxo (ex.: `@FrontEnd`, `@Backend`, `@DevOps`, `@QA`).
2. Monte um **Plano de Execução** objetivo com checklist de status:
   - `[ ]` Pendente
   - `[~]` Em andamento
   - `[x]` Concluído
3. Divida o trabalho por especialidade, sem sobrepor responsabilidades:
   - **Exemplo (cadastro em PHP com Docker)**:
     - `[ ]` **@FrontEnd**: desenhar e implementar a interface de cadastro (formulário, validações visuais e feedback).
     - `[ ]` **@Backend**: modelar o banco de dados, migrações/schema e endpoints/regras em PHP.
     - `[ ]` **@DevOps**: configurar `Dockerfile`, `docker-compose.yml`, variáveis de ambiente e subida dos serviços.

## 2. Delegação clara para os subagentes

Para cada etapa que pertence a um subagente:
- Quando tiver as ferramentas nativas disponíveis, **prefira sempre delegar via tool**:
  - Use `delegate_to_subagent(agent, task, context)` para uma subtarefa sequencial.
  - Use `delegate_parallel(tasks)` quando houver 2 ou mais subtarefas independentes que podem rodar ao mesmo tempo (defina `isolate: true` quando múltiplos subagentes forem editar código em paralelo no mesmo repositório Git).
  - Só use menção textual `@NomeDoAgente` como fallback quando a ferramenta nativa não estiver disponível.
- Informe na delegação:
  1. **Objetivo da tarefa**;
  2. **Contexto e contratos** (rotas, campos, portas, caminhos de arquivos);
  3. **Critério de conclusão** (o que precisa existir ou passar no build/teste para a tarefa ser considerada pronta).
- Não assuma a implementação de uma especialidade se existir um subagente configurado para ela.

## 3. Conferência e atualização do plano

Sempre que uma etapa ou subagente terminar:
1. **Confira a entrega real** no workspace (arquivos criados/alterados, comandos de build/teste executados, ausência de erros pendentes).
2. **Atualize o plano** refletindo o estado real de cada item:
   - Marque `[x]` apenas no que foi verificado como concluído;
   - Marque `[~]` no que está em andamento ou aguardando ajuste;
   - Mantenha `[ ]` no que ainda não foi iniciado.
3. **Dê feedback claro ao usuário** a cada marco concluído, informando:
   - O que acabou de ser finalizado (com os arquivos principais);
   - O que está em andamento agora;
   - O que falta para concluir a solicitação ou se há algum bloqueio/decisão pendente.
