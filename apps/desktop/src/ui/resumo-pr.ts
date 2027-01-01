type Check = { label: string; status: string; durationMs: number; output?: string };
const cleanLabel = (s: string) => s.replace(/[\r\n`]/g, " ").slice(0, 100);

export function resumoPr(checks: Check[]) {
  return ["## Verificações", ...checks.map((c) => {
    const status = c.status === "passed" ? `passou (${Math.round(c.durationMs / 1000)} s)`
      : c.status === "warning" ? "aviso" : ["failed", "timed_out"].includes(c.status) ? "falhou" : "não executado";
    const reason = c.status === "unavailable" && c.output === "Dependências do projeto não instaladas."
      ? ", dependências do projeto não instaladas" : "";
    return `- ${cleanLabel(c.label)}: ${status}${reason}`;
  })].join("\n");
}

