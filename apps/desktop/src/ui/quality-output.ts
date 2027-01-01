export interface QualityDiagnostic { path: string; line: number; message: string }

export function cleanQualityOutput(output: string): string {
  return output.replace(/\x1b\[[0-?]*[ -/]*[@-~]/g, "").replace(/\r/g, "");
}

export function parseQualityOutput(output: string): { diagnostics: QualityDiagnostic[]; fallback: string } {
  const lines = cleanQualityOutput(output).split("\n");
  const diagnostics: QualityDiagnostic[] = [];
  let rustMessage = "";
  let eslintPath = "";
  for (const line of lines) {
    const trimmed = line.trim();
    const rustError = trimmed.match(/^(?:error(?:\[[^\]]+\])?|warning):\s*(.+)/);
    if (rustError) rustMessage = rustError[1];
    const rust = trimmed.match(/^-->\s+(.+?):(\d+):\d+/);
    const panic = trimmed.match(/panicked at (.+?):(\d+):\d+/);
    const ts = trimmed.match(/^(.+?)\((\d+),\d+\):\s*(.+)/);
    const colon = trimmed.match(/^(.+?):(\d+)(?::\d+)?(?::|\s)\s*(.+)/);
    if (/^\S.*\.[\w]+$/.test(trimmed) && !trimmed.includes(":")) eslintPath = trimmed;
    const eslint = trimmed.match(/^(\d+):(\d+)\s+((?:error|warning)\s+.+)/);
    const item = rust ? { path: rust[1], line: +rust[2], message: rustMessage || trimmed }
      : panic ? { path: panic[1], line: +panic[2], message: trimmed }
      : ts ? { path: ts[1], line: +ts[2], message: ts[3] }
      : eslint && eslintPath ? { path: eslintPath, line: +eslint[1], message: eslint[3] }
      : colon ? { path: colon[1], line: +colon[2], message: colon[3] }
      : null;
    if (item && !diagnostics.some((d) => d.path === item.path && d.line === item.line && d.message === item.message)) {
      diagnostics.push(item);
      if (diagnostics.length === 5) break;
    }
  }
  return { diagnostics, fallback: lines.filter((line) => line.trim()).slice(-15).join("\n") };
}

export function qualityCheckName(kind: string): string {
  return ({ format: "Formatação", lint: "Lint", typecheck: "Tipos", test: "Testes", build: "Build" } as Record<string, string>)[kind] ?? "Verificação";
}
