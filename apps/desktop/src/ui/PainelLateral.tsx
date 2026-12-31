import type { ReactNode } from "react";
import { ActionIcon, Group, Paper, Text, Tooltip, Box } from "@mantine/core";
import { IconArrowsMaximize, IconArrowsMinimize, IconX } from "@tabler/icons-react";
import { useT } from "./i18n";

/** Largura do painel quando não está maximizado. */
export const LARGURA_PAINEL = 420;

interface Props {
  titulo: string;
  ocultarCabecalho?: boolean;
  onFechar: () => void;
  maximizado: boolean;
  onAlternarMaximizado: () => void;
  children: ReactNode;
}

// Painel lateral (drawer) que abre pelos ícones da barra superior. Fica do lado escolhido nas
// configurações. Maximizar ocupa toda a área útil, mantendo a sidebar visível.
export function PainelLateral({ titulo, ocultarCabecalho = false, onFechar, maximizado, onAlternarMaximizado, children }: Props) {
  const t = useT();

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
      }}
    >
      {!ocultarCabecalho && <Group className="agork-top-header" data-tauri-drag-region h={40} px="sm" justify="space-between" wrap="nowrap">
        <Text size="sm" fw={600}>{t(titulo)}</Text>
        <Group gap={4} wrap="nowrap">
          <Tooltip label={maximizado ? t("Restaurar drawer") : t("Maximizar drawer")}>
            <ActionIcon
              variant={maximizado ? "light" : "subtle"}
              color={maximizado ? "blue" : "gray"}
              aria-label={maximizado ? t("Restaurar drawer") : t("Maximizar drawer")}
              aria-pressed={maximizado}
              onClick={onAlternarMaximizado}
            >
              {maximizado ? <IconArrowsMinimize size={16} stroke={1.6} /> : <IconArrowsMaximize size={16} stroke={1.6} />}
            </ActionIcon>
          </Tooltip>
          <Tooltip label={t("Fechar")}>
            <ActionIcon variant="subtle" color="gray" aria-label={t("Fechar painel")} onClick={onFechar}>
              <IconX size={16} stroke={1.6} />
            </ActionIcon>
          </Tooltip>
        </Group>
      </Group>}
      <Box style={{ flex: 1, minHeight: 0, minWidth: 0, position: "relative" }}>{children}</Box>
    </Paper>
  );
}
