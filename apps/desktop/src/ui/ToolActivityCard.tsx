import { ActionIcon, Badge, Box, Group, Loader, Stack, Text, Tooltip } from "@mantine/core";
import { useLanguage, useT } from "./i18n";
import {
  IconAlertCircleFilled,
  IconCheck,
  IconChevronDown,
  IconChevronRight,
  IconCircleCheckFilled,
  IconCopy,
  IconMinus,
  IconPlayerStop,
  IconX,
} from "@tabler/icons-react";
import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";
import type { ToolActivityItem } from "./chat-types";
import {
  alvoDaFerramenta,
  caminhoLocalDaFerramenta,
  categoriaDaFerramenta,
  iconeDaCategoria,
  resumirGrupoDeFerramentas,
  verboDaFerramenta,
} from "./ferramentas";

interface Props {
  tools: ToolActivityItem[];
  projectRoot?: string;
  /** Quando verdadeiro, omite o contador de tempo próprio do cabeçalho porque a resposta já exibe o tempo (#137). */
  hideHeaderTimer?: boolean;
  t: (key: string, vars?: Record<string, string | number>) => string;
}

function formatDuration(ms: number, locale: string): string {
  const safeMs = Math.max(0, ms);
  if (safeMs < 10_000) {
    const tenths = Math.max(0.1, Math.round(safeMs / 100) / 10);
    return `${tenths.toLocaleString(locale, { minimumFractionDigits: tenths % 1 === 0 ? 0 : 1, maximumFractionDigits: 1 })}s`;
  }
  const totalSeconds = Math.floor(safeMs / 1000);
  if (totalSeconds < 60) return `${totalSeconds}s`;
  const minutes = Math.floor(totalSeconds / 60);
  const seconds = totalSeconds % 60;
  return seconds > 0 ? `${minutes}m ${seconds}s` : `${minutes}m`;
}

function CopyButton({ value }: { value: string }) {
  const t = useT();
  const [copied, setCopied] = useState(false);
  return (
    <Tooltip label={copied ? t("Copiado") : t("Copiar")} withArrow position="left">
      <ActionIcon
        size="xs"
        variant="subtle"
        color={copied ? "teal" : "gray"}
        aria-label={t("Copiar")}
        onClick={(event) => {
          event.stopPropagation();
          void navigator.clipboard.writeText(value).then(() => {
            setCopied(true);
            window.setTimeout(() => setCopied(false), 1500);
          }).catch(() => {});
        }}
      >
        {copied ? <IconCheck size={13} /> : <IconCopy size={13} />}
      </ActionIcon>
    </Tooltip>
  );
}

function StatusIcon({
  status,
  t,
}: {
  status: ToolActivityItem["status"];
  t: (key: string, vars?: Record<string, string | number>) => string;
}) {
  if (status === "running") {
    return <Loader size={12} role="status" aria-label={t("Em execução")} />;
  }
  if (status === "failed") {
    return (
      <Box component="span" role="img" aria-label={t("Falhou")} style={{ display: "inline-flex", flexShrink: 0 }}>
        <IconX size={14} color="var(--mantine-color-red-6)" />
      </Box>
    );
  }
  if (status === "interrupted") {
    return (
      <Box component="span" role="img" aria-label={t("Interrompida")} style={{ display: "inline-flex", flexShrink: 0 }}>
        <IconPlayerStop size={13} color="var(--mantine-color-dimmed)" />
      </Box>
    );
  }
  if (status === "unknown" || !status) {
    return (
      <Box component="span" role="img" aria-label={t("Sem confirmação de término")} style={{ display: "inline-flex", flexShrink: 0 }}>
        <IconMinus size={13} color="var(--mantine-color-dimmed)" />
      </Box>
    );
  }
  return (
    <Box component="span" role="img" aria-label={t("Concluída")} style={{ display: "inline-flex", flexShrink: 0 }}>
      <IconCheck size={14} color="var(--mantine-color-teal-6)" />
    </Box>
  );
}

export function LinhaDeFerramenta({
  tool,
  projectRoot,
  isExpanded,
  onToggle,
  hasTopBorder,
  now,
  t,
}: {
  tool: ToolActivityItem;
  projectRoot?: string;
  isExpanded: boolean;
  onToggle: () => void;
  hasTopBorder: boolean;
  now: number;
  t: (key: string, vars?: Record<string, string | number>) => string;
}) {
  const language = useLanguage();
  const categoria = categoriaDaFerramenta(tool.name);
  const IconeTipo = iconeDaCategoria(categoria);
  const isRunning = tool.status === "running";
  const verbo = tool.status === "failed" && (categoria === "editar" || categoria === "criar")
    ? t("Não conseguiu editar") : verboDaFerramenta(categoria, isRunning, t);
  const alvo = alvoDaFerramenta(tool, projectRoot);
  const mostrarAlvo = Boolean(alvo) && !(categoria === "tarefas" && alvo.toLowerCase() === tool.name.trim().toLowerCase());
  const caminhoLocal = caminhoLocalDaFerramenta(tool, projectRoot);

  const rawSummary = tool.summary?.trim() ?? "";
  const commandText = tool.input?.trim() || (rawSummary && rawSummary !== tool.name ? rawSummary : "");
  const outputText = tool.output?.trim() ?? "";
  const hasDetails = Boolean(commandText || outputText || tool.name);
  const shell = categoria === "comando";

  const durationMs =
    isRunning && tool.startedAt
      ? Math.max(0, now - tool.startedAt)
      : tool.startedAt && tool.finishedAt && tool.finishedAt > tool.startedAt
        ? tool.finishedAt - tool.startedAt
        : null;

  return (
    <Box
      style={{
        borderTop: hasTopBorder ? "1px solid var(--mantine-color-default-border)" : undefined,
      }}
    >
      <Box
        component="button"
        type="button"
        aria-expanded={hasDetails ? isExpanded : undefined}
        onClick={() => hasDetails && onToggle()}
        title={`${tool.name}${alvo && alvo !== tool.name ? ` — ${alvo}` : ""}`}
        style={{
          width: "100%",
          display: "flex",
          alignItems: "center",
          gap: 7,
          padding: "7px 10px",
          background: "transparent",
          border: "none",
          cursor: hasDetails ? "pointer" : "default",
          textAlign: "left",
          color: "inherit",
        }}
      >
        <Box
          component="span"
          aria-hidden="true"
          style={{
            display: "inline-flex",
            alignItems: "center",
            color: tool.status === "failed" ? "var(--mantine-color-red-6)" : "var(--mantine-color-dimmed)",
            flexShrink: 0,
          }}
        >
          <IconeTipo size={14} aria-hidden="true" />
        </Box>

        <Text
          size="xs"
          c={tool.status === "failed" ? "red" : "dimmed"}
          fw={500}
          style={{ flexShrink: 0 }}
        >
          {verbo}
        </Text>

        {mostrarAlvo && (
          <Text
            size="xs"
            fw={600}
            truncate
            style={{ minWidth: 0, flex: 1 }}
          >
            {alvo}
          </Text>
        )}
        {!mostrarAlvo && <Box style={{ flex: 1 }} />}

        {tool.subagentName && (
          <Badge size="xs" variant="outline" color="gray" style={{ flexShrink: 0 }}>
            @{tool.subagentName}
          </Badge>
        )}

        {caminhoLocal && (
          <Box
            component="span"
            role="link"
            tabIndex={0}
            onClick={(event) => {
              event.stopPropagation();
              void invoke("open_local_path", { path: caminhoLocal }).catch(() => {});
            }}
            onKeyDown={(event) => {
              if (event.key === "Enter" || event.key === " ") {
                event.preventDefault();
                event.stopPropagation();
                void invoke("open_local_path", { path: caminhoLocal }).catch(() => {});
              }
            }}
            style={{
              fontSize: 11,
              color: "var(--mantine-color-anchor)",
              textDecoration: "underline",
              cursor: "pointer",
              flexShrink: 0,
            }}
          >
            {t("abrir")}
          </Box>
        )}

        {durationMs !== null && durationMs > 0 && (
          <Text
            size="xs"
            c="dimmed"
            style={{ fontVariantNumeric: "tabular-nums", flexShrink: 0 }}
          >
            {formatDuration(durationMs, language)}
          </Text>
        )}

        <StatusIcon status={tool.status} t={t} />

        {hasDetails && (
          <Box
            component="span"
            aria-hidden="true"
            style={{ display: "inline-flex", color: "var(--mantine-color-dimmed)", flexShrink: 0 }}
          >
            {isExpanded ? <IconChevronDown size={13} /> : <IconChevronRight size={13} />}
          </Box>
        )}
      </Box>

      {hasDetails && isExpanded && (
        <Stack gap="xs" px={12} pb={10}>
          <Group justify="space-between" gap="xs">
            <Text size="xs" c="dimmed" ff="monospace">
              {tool.name}
            </Text>
          </Group>
          {commandText && (
            <Box
              style={{
                position: "relative",
                border: "1px solid var(--mantine-color-default-border)",
                borderRadius: "var(--mantine-radius-sm)",
                padding: "8px 32px 8px 10px",
                background: "var(--mantine-color-default)",
              }}
            >
              <Box style={{ position: "absolute", top: 6, right: 6 }}>
                <CopyButton value={commandText} />
              </Box>
              <Text
                component="pre"
                size="xs"
                ff="monospace"
                m={0}
                style={{
                  whiteSpace: "pre-wrap",
                  wordBreak: "break-word",
                  maxHeight: 220,
                  overflowY: "auto",
                }}
              >
                {shell ? `$ ${commandText}` : commandText}
              </Text>
            </Box>
          )}

          {outputText && (
            <Box style={{ position: "relative", paddingRight: 28 }}>
              <Box style={{ position: "absolute", top: 0, right: 0 }}>
                <CopyButton value={outputText} />
              </Box>
              <Text
                component="pre"
                size="xs"
                ff="monospace"
                c={tool.status === "failed" ? "red" : "dimmed"}
                m={0}
                style={{
                  whiteSpace: "pre-wrap",
                  wordBreak: "break-word",
                  maxHeight: 260,
                  overflowY: "auto",
                }}
              >
                {outputText}
              </Text>
            </Box>
          )}
        </Stack>
      )}
    </Box>
  );
}

export function ToolActivityCard({ tools, projectRoot, hideHeaderTimer = false, t }: Props) {
  const language = useLanguage();
  const activeTool = [...tools].reverse().find((item) => item.status === "running");
  const hasFailed = tools.some((tool) => tool.status === "failed");
  const [userToggled, setUserToggled] = useState<boolean | null>(null);
  const [expandedKeys, setExpandedKeys] = useState<Record<string, boolean>>({});
  const [now, setNow] = useState<number>(() => Date.now());

  const cardOpen = userToggled ?? Boolean(activeTool || hasFailed);

  useEffect(() => {
    if (!activeTool) return;
    const id = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(id);
  }, [activeTool?.callId, activeTool?.name, Boolean(activeTool)]);

  const toggleItem = (key: string) => {
    setExpandedKeys((prev) => ({ ...prev, [key]: !prev[key] }));
  };

  const elapsedMs = activeTool?.startedAt ? Math.max(0, now - activeTool.startedAt) : 0;
  const activeCategory = activeTool ? categoriaDaFerramenta(activeTool.name) : null;
  const ActiveIcon = activeCategory ? iconeDaCategoria(activeCategory) : null;
  const resumoFechado = resumirGrupoDeFerramentas(tools, t, projectRoot);
  const contagemLabel = tools.length === 1
    ? t("1 ferramenta")
    : t("{count} ferramentas", { count: tools.length });

  return (
    <Box mt="xs" w="100%">
      <Box
        component="button"
        type="button"
        aria-expanded={cardOpen}
        onClick={() => setUserToggled(!cardOpen)}
        style={{
          display: "flex",
          width: "100%",
          justifyContent: "space-between",
          alignItems: "center",
          gap: 6,
          background: "transparent",
          border: "none",
          padding: "2px 0",
          cursor: "pointer",
          color: "var(--mantine-color-dimmed)",
        }}
      >
        <Box style={{ display: "flex", alignItems: "center", gap: 6, minWidth: 0 }}>
          <Box component="span" aria-hidden="true" style={{ display: "inline-flex", flexShrink: 0 }}>
            {cardOpen ? <IconChevronDown size={14} /> : <IconChevronRight size={14} />}
          </Box>
          {activeTool && activeCategory && ActiveIcon && !hideHeaderTimer ? (
            <>
              <Box component="span" aria-hidden="true" style={{ display: "inline-flex", flexShrink: 0 }}>
                <ActiveIcon size={14} aria-hidden="true" />
              </Box>
              <Text size="xs" fw={500} c="dimmed" style={{ flexShrink: 0 }}>
                {verboDaFerramenta(activeCategory, true, t)}
              </Text>
              <Text size="xs" fw={600} c="var(--mantine-color-text)" truncate style={{ minWidth: 0 }}>
                {alvoDaFerramenta(activeTool, projectRoot)}
              </Text>
              {!hideHeaderTimer && elapsedMs > 0 && (
                <Text size="xs" c="dimmed" style={{ fontVariantNumeric: "tabular-nums", flexShrink: 0 }}>
                  {formatDuration(elapsedMs, language)}
                </Text>
              )}
            </>
          ) : (
            <>
              <Text size="xs" fw={600} c="dimmed" style={{ flexShrink: 0 }}>
                {contagemLabel}
              </Text>
              {resumoFechado && (
                <Text size="xs" c="dimmed" truncate style={{ minWidth: 0 }}>
                  · {resumoFechado}
                </Text>
              )}
            </>
          )}
        </Box>
        <Box style={{ display: "flex", alignItems: "center", gap: 6, flexShrink: 0 }}>
          {!activeTool && tools.length > 0 && (
            hasFailed
              ? <IconAlertCircleFilled size={15} color="var(--mantine-color-red-6)" aria-label={t("Falhou")} />
              : tools.every((tl) => tl.status === "completed")
                ? <IconCircleCheckFilled size={15} color="var(--mantine-color-green-5)" aria-label={t("Concluído")} />
                : null
          )}
        </Box>
      </Box>

      {cardOpen && (
        <Box
          mt={6}
          style={{
            border: "1px solid var(--mantine-color-default-border)",
            borderRadius: "var(--mantine-radius-md)",
            background: "var(--mantine-color-body)",
            overflow: "hidden",
            maxHeight: 360,
            overflowY: "auto",
          }}
        >
          <Stack gap={0}>
            {tools.map((tool, index) => {
              const key = tool.callId || `${tool.name}-${index}`;
              return (
                <LinhaDeFerramenta
                  key={key}
                  tool={tool}
                  projectRoot={projectRoot}
                  isExpanded={Boolean(expandedKeys[key])}
                  onToggle={() => toggleItem(key)}
                  hasTopBorder={index > 0}
                  now={now}
                  t={t}
                />
              );
            })}
          </Stack>
        </Box>
      )}
    </Box>
  );
}
