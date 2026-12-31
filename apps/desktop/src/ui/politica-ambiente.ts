import type { EnvironmentSafetyPolicy } from "../api/vault";

export const SAFETY_POLICIES: { value: EnvironmentSafetyPolicy; label: string }[] = [
  { value: "read-only", label: "Somente leitura (read-only)" },
  { value: "require-approval", label: "Pedir aprovação para escrita" },
  { value: "allow-writes", label: "Escrita livre" },
];

/** Texto-fonte da política de segurança; quem mostra passa por `t(...)`. */
export const rotuloPolitica = (policy: EnvironmentSafetyPolicy) =>
  SAFETY_POLICIES.find((item) => item.value === policy)?.label ?? policy;
