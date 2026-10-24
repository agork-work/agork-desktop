import type { ReactNode } from "react";
import { ActionIcon, Group, Paper, Text, Tooltip, Box } from "@mantine/core";
import { IconX } from "@tabler/icons-react";
import type { PanelSide } from "./SettingsModal";
import { useT } from "./i18n";

/** Largura do painel quando não está maximizado. */
export const LARGURA_PAINEL = 420;

interface Props {
  titulo: string;
  lado: PanelSide;
  onFechar: () => void;
  children: ReactNode;
}

// Painel lateral (drawer) que abre pelos ícones da barra superior. Fica do lado escolhido nas
// configurações. Maximizar ocupa toda a área útil, mantendo a sidebar visível.
export function PainelLateral({ titulo, lado, onFechar, children }: Props) {
  const t = useT();
  const borda = lado === "left" ? { borderRight: "1px solid var(--mantine-color-default-border)" } : { borderLeft: "1px solid var(--mantine-color-default-border)" };

  return (
    <Paper
      radius={0}
      style={{
        width: "100%",
        flex: "1 1 auto",
        display: "flex",
        flexDirection: "column",
        minWidth: 0,
        height: "100%",
        ...borda,
      }}
    >
      <Group h={40} px="sm" justify="space-between" wrap="nowrap" style={{ borderBottom: "1px solid var(--mantine-color-default-border)" }}>
        <Text size="sm" fw={600}>{t(titulo)}</Text>
        <Tooltip label={t("Fechar")}>
          <ActionIcon variant="subtle" color="gray" aria-label={t("Fechar painel")} onClick={onFechar}>
            <IconX size={16} stroke={1.6} />
          </ActionIcon>
        </Tooltip>
      </Group>
      <Box style={{ flex: 1, minHeight: 0, minWidth: 0, position: "relative" }}>{children}</Box>
    </Paper>
  );
}
