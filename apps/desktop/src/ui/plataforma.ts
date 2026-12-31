export type Plataforma = "macos" | "windows" | "linux";

export function plataforma(): Plataforma {
  const agente = typeof navigator === "undefined" ? "" : navigator.userAgent;
  if (/linux/i.test(agente)) return "linux";
  return /mac/i.test(agente) ? "macos" : "windows";
}
