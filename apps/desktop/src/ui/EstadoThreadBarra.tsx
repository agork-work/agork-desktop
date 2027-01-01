import { Button, Group, Loader, Text } from "@mantine/core";
import { IconAlertCircle, IconCircleCheck, IconClock, IconHandStop, IconMessageCheck, IconPlayerStop } from "@tabler/icons-react";
import type { EstadoThread } from "./estado-thread";
import { useT } from "./i18n";

export function rotuloEstadoThread(estado: EstadoThread): string {
  return ({ trabalhando: "Trabalhando", na_fila: "Na fila", precisa_de_voce: "Precisa de você", sua_vez: "Sua vez",
    falhou: "Falhou", cancelada: "Cancelada", concluida: "Concluída" })[estado];
}
export function IconeEstadoThread({ estado }: { estado: EstadoThread }) {
  const t = useT();
  const label = t(rotuloEstadoThread(estado));
  if (estado === "trabalhando") return <Loader size={14} aria-label={label} role="img" />;
  const Icon = ({ na_fila: IconClock, precisa_de_voce: IconHandStop, sua_vez: IconMessageCheck,
    falhou: IconAlertCircle, cancelada: IconPlayerStop, concluida: IconCircleCheck })[estado];
  const color = estado === "falhou" ? "red" : estado === "precisa_de_voce" ? "orange"
    : estado === "concluida" ? "green" : estado === "sua_vez" ? "blue" : "gray";
  return <Icon size={15} color={`var(--mantine-color-${color}-6)`} role="img" aria-label={label} />;
}
export function EstadoThreadBarra({ estado, agente, motivo, duracao, onAction }: {
  estado: EstadoThread; agente?: string; motivo?: string; duracao?: string;
  onAction?: () => void;
}) {
  const t = useT();
  const label = estado === "trabalhando" && agente ? t("{name} está trabalhando", { name: agente })
    : estado === "precisa_de_voce" && agente ? t("{name} precisa da sua resposta", { name: agente })
    : estado === "falhou" && motivo ? t("A execução falhou: {reason}", { reason: motivo })
    : estado === "cancelada" ? t("Você parou a execução")
    : estado === "concluida" ? t("Conversa concluída")
    : estado === "sua_vez" && agente ? t("{name} terminou", { name: agente }) : t(rotuloEstadoThread(estado));
  const action = estado === "sua_vez" ? "Concluir conversa" : estado === "concluida" ? "Reabrir"
    : estado === "falhou" || estado === "cancelada" ? "Tentar novamente" : estado === "precisa_de_voce" ? "Responder"
    : estado === "trabalhando" ? "Parar" : estado === "na_fila" ? "Cancelar" : null;
  return <Group justify="space-between" gap="xs" wrap="wrap" px="sm" py={6}
    style={{ borderTop: "1px solid var(--mantine-color-default-border)" }}>
    <Group gap={6} role="status" aria-live="polite">
      <IconeEstadoThread estado={estado} />
      <Text size="xs" c="dimmed">{label}{duracao ? ` · ${duracao}` : ""}</Text>
    </Group>
    {action && onAction && <Button size="compact-xs" variant="subtle" onClick={onAction}>{t(action)}</Button>}
  </Group>;
}
