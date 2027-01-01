export interface PlannedStep {
  id: string;
  title: string;
  prompt: string;
}

export interface ParsedStepPlan {
  summary: string;
  steps: PlannedStep[];
}

export interface StepPlanExecution {
  planThreadId: string;
  originalRequest: string;
  summary: string;
  steps: PlannedStep[];
  selectedAgentId?: string;
  attachments: string[];
  currentIndex: number;
  status: "awaiting_approval" | "running" | "paused" | "completed" | "failed" | "cancelled";
  stepThreadIds: Record<string, string>;
  completedStepIds: string[];
  changedFiles: string[];
  qualityBlockedGateId?: string;
}

/**
 * Envolve a solicitação do usuário com instruções para que o agente produza
 * um plano dividido em passos independentes e executáveis em threads separadas.
 */
export function montarPromptPlanejamentoPorPassos(request: string): string {
  return [
    "Você está na fase de **planejamento por passos**.",
    "Analise a solicitação abaixo e quebre a solução em passos pequenos, objetivos e sequenciais.",
    "Cada passo será executado posteriormente em uma **thread separada e com contexto limpo** — portanto, cada passo deve ser autocontido e focado em um único problema por vez.",
    "NÃO implemente nem edite arquivos agora; apenas planeje.",
    "",
    "Ao final da sua resposta, inclua obrigatoriamente um bloco JSON no formato exato abaixo:",
    "```agork-steps",
    "{",
    '  "summary": "Resumo curto do objetivo geral em 1-2 frases",',
    '  "steps": [',
    "    {",
    '      "title": "Título curto e claro do passo 1",',
    '      "prompt": "Instrução completa e autocontida do que deve ser feito neste passo, incluindo arquivos ou critérios de validação."',
    "    }",
    "  ]",
    "}",
    "```",
    "",
    "## Solicitação do usuário",
    request,
  ].join("\n");
}

/**
 * Extrai um plano estruturado da resposta do agente.
 * Tenta primeiro o bloco ```agork-steps (JSON); se não existir, faz fallback
 * para listas numeradas ou cabeçalhos de passos em Markdown.
 */
export function extrairPlanoPorPassos(texto: string): ParsedStepPlan | null {
  const trimmed = texto.trim();
  if (!trimmed) return null;

  // 1) Bloco estruturado ```agork-steps ... ```
  const blocoMatch = trimmed.match(/```(?:agork-steps|json)\s*([\s\S]*?)```/i);
  if (blocoMatch?.[1]) {
    try {
      const parsed = JSON.parse(blocoMatch[1].trim()) as {
        summary?: unknown;
        steps?: Array<{ title?: unknown; prompt?: unknown; description?: unknown }>;
      };
      if (Array.isArray(parsed?.steps) && parsed.steps.length > 0) {
        const steps: PlannedStep[] = parsed.steps
          .map((item, idx) => {
            const title = typeof item?.title === "string" ? item.title.trim() : "";
            const rawPrompt = typeof item?.prompt === "string"
              ? item.prompt.trim()
              : typeof item?.description === "string"
                ? item.description.trim()
                : "";
            if (!title && !rawPrompt) return null;
            return {
              id: `step-${idx + 1}`,
              title: title || `Passo ${idx + 1}`,
              prompt: rawPrompt || title,
            };
          })
          .filter((item): item is PlannedStep => item !== null);

        if (steps.length > 0) {
          const summary = typeof parsed.summary === "string" && parsed.summary.trim()
            ? parsed.summary.trim()
            : `Plano com ${steps.length} passo(s).`;
          return { summary, steps };
        }
      }
    } catch {
      // Continua para o fallback em Markdown.
    }
  }

  // 2) Fallback: itens numerados ("1. **Título**: descrição" ou "1. Título")
  const linhas = trimmed.split(/\r?\n/);
  const steps: PlannedStep[] = [];
  for (const linha of linhas) {
    const match = linha.match(/^\s*(?:\d+[\.\)]\s+)(.+)$/);
    if (!match?.[1]) continue;
    const conteudo = match[1].trim();
    if (conteudo.length < 4) continue;
    const boldMatch = conteudo.match(/^\*\*(.+?)\*\*\s*[:\-–—]?\s*(.*)$/);
    const title = (boldMatch?.[1] ?? conteudo.split(/[:\-–—]/)[0] ?? conteudo).trim().slice(0, 90);
    const prompt = conteudo.replace(/\*\*/g, "").trim();
    steps.push({
      id: `step-${steps.length + 1}`,
      title: title || `Passo ${steps.length + 1}`,
      prompt,
    });
  }

  if (steps.length > 0) {
    return {
      summary: `Plano com ${steps.length} passo(s).`,
      steps,
    };
  }

  return null;
}

/**
 * Monta o prompt enxuto e focado para executar um único passo em uma thread limpa.
 */
export function montarPromptPasso(
  plan: StepPlanExecution,
  stepIndex: number,
): string {
  const step = plan.steps[stepIndex];
  const total = plan.steps.length;
  const concluidos = plan.steps
    .slice(0, stepIndex)
    .map((item, idx) => `- [x] Passo ${idx + 1}: ${item.title}`);

  const secoes: string[] = [
    `Você está executando o **Passo ${stepIndex + 1} de ${total}** de um plano aprovado.`,
    "Foque exclusivamente neste passo, sem antecipar os próximos passos.",
    "",
    `## Objetivo geral`,
    plan.summary,
  ];

  if (concluidos.length > 0) {
    secoes.push("", "## Passos já concluídos", ...concluidos);
  }

  if (plan.changedFiles.length > 0) {
    secoes.push(
      "",
      "## Arquivos alterados nos passos anteriores",
      ...plan.changedFiles.map((path) => `- \`${path}\``),
    );
  }

  secoes.push(
    "",
    `## Passo atual (${stepIndex + 1}/${total}): ${step.title}`,
    step.prompt,
  );

  return secoes.join("\n");
}
