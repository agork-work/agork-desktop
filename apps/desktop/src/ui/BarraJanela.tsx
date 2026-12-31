import { ActionIcon, Box, Tooltip } from "@mantine/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { IconLayoutSidebarLeftExpand, IconMinus, IconSquare, IconX } from "@tabler/icons-react";
import { useT } from "./i18n";
import { plataforma } from "./plataforma";

export const ALTURA_BARRA_JANELA = 40;

// No Linux a janela não tem decoração nativa, então os botões são do app.
export function ControlesJanela() {
  const t = useT();
  const botoes = [
    { label: t("Minimizar"), icone: <IconMinus size={14} stroke={2} />, acao: () => getCurrentWindow().minimize() },
    { label: t("Maximizar"), icone: <IconSquare size={11} stroke={2} />, acao: () => getCurrentWindow().toggleMaximize() },
    { label: t("Fechar"), icone: <IconX size={14} stroke={2} />, acao: () => getCurrentWindow().close() },
  ];
  return (
    <Box style={{ display: "flex", gap: 6, flexShrink: 0 }}>
      {botoes.map((botao) => (
        <Tooltip key={botao.label} label={botao.label} position="bottom">
          <button type="button" className="gnome-window-btn" aria-label={botao.label} onClick={() => void botao.acao()}>
            {botao.icone}
          </button>
        </Tooltip>
      ))}
    </Box>
  );
}

interface Props {
  /** Espaço ocupado pelas colunas laterais, que têm cabeçalho próprio. */
  esquerda: number;
  direita: number;
  controles: boolean;
  onExpandirSidebar?: () => void;
}

// Faixa acima do conteúdo: área de arraste, botões da janela no Linux e, com a coluna da
// esquerda fora da tela, o espaço dos botões nativos do macOS e o botão de reabrir.
export function BarraJanela({ esquerda, direita, controles, onExpandirSidebar }: Props) {
  const t = useT();
  return (
    <Box
      className="agork-window-bar"
      data-tauri-drag-region
      style={{
        left: esquerda,
        right: direita,
        height: ALTURA_BARRA_JANELA,
        paddingLeft: esquerda === 0 && plataforma() === "macos" ? 88 : 8,
      }}
    >
      {onExpandirSidebar && (
        <Tooltip label={t("Expandir sidebar")} position="bottom">
          <ActionIcon variant="subtle" color="gray" size="sm" onClick={onExpandirSidebar} aria-label={t("Expandir sidebar")}>
            <IconLayoutSidebarLeftExpand size={16} stroke={1.7} />
          </ActionIcon>
        </Tooltip>
      )}
      <Box data-tauri-drag-region style={{ flex: 1, alignSelf: "stretch" }} />
      {controles && <ControlesJanela />}
    </Box>
  );
}
