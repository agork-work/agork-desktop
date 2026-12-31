import { ActionIcon, Badge, Box, Stack, Text, Tooltip } from "@mantine/core";
import { useT } from "./i18n";
import { IconAlertCircleFilled, IconCheck, IconChevronDown, IconChevronRight, IconCircleCheckFilled, IconCopy } from "@tabler/icons-react";
import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";
import type { ToolActivityItem } from "./chat-types";

interface Props {
  tools: ToolActivityItem[];
  projectRoot?: string;
  t: (key: string) => string;
}

function formatDuration(ms: number): string {
  const totalSeconds = Math.max(0, Math.floor(ms / 1000));
  if (totalSeconds < 60) return `${totalSeconds}s`;
  const minutes = Math.floor(totalSeconds / 60);
  const seconds = totalSeconds % 60;
  return seconds > 0 ? `${minutes}m ${seconds}s` : `${minutes}m`;
}

function isShellTool(name: string): boolean {
  return /^(?:run_command|bash|sh|shell|exec|terminal|command)$/i.test(name.trim());
}

function shortLabel(tool: ToolActivityItem, projectRoot?: string): string {
  const raw = (tool.summary?.trim() || tool.input?.split("\n")[0]?.trim() || tool.name).trim();
  const stripped = projectRoot && raw.startsWith(`${projectRoot}/`) ? raw.slice(projectRoot.length + 1) : raw;
  return stripped.length > 64 ? `${stripped.slice(0, 61)}…` : stripped;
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

export function ToolActivityCard({ tools, projectRoot, t }: Props) {
  const activeTool = [...tools].reverse().find((item) => item.status === "running");
  const [cardOpen, setCardOpen] = useState<boolean>(Boolean(activeTool));
  const [expandedKeys, setExpandedKeys] = useState<Record<string, boolean>>({});
  const [now, setNow] = useState<number>(() => Date.now());

  useEffect(() => {
    if (!activeTool) return;
    setCardOpen(true);
    const id = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(id);
  }, [activeTool?.callId, activeTool?.name, Boolean(activeTool)]);

  const toggleItem = (key: string) => {
    setExpandedKeys((prev) => ({ ...prev, [key]: !prev[key] }));
  };

  const elapsedMs = activeTool?.startedAt ? Math.max(0, now - activeTool.startedAt) : 0;

  return (
    <Box mt="sm" w="100%">
      <Box
        component="button"
        type="button"
        onClick={() => setCardOpen((open) => !open)}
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
          {activeTool ? (
            <>
              <Text size="xs" fw={500} c="dimmed">{t("Executando")}</Text>
              <Text size="xs" fw={600} c="var(--mantine-color-text)">{shortLabel(activeTool, projectRoot)}</Text>
              {elapsedMs > 0 && (
                <Text size="xs" c="dimmed" style={{ fontVariantNumeric: "tabular-nums" }}>
                  {formatDuration(elapsedMs)}
                </Text>
              )}
            </>
          ) : (
            <>
              <Text size="xs" fw={600} c="dimmed" style={{ flexShrink: 0 }}>{t("Atividade de ferramentas")}</Text>
              <Badge size="xs" variant="light" color="gray" style={{ flexShrink: 0 }}>{tools.length}</Badge>
              {!cardOpen && tools.length > 0 && (
                <Text size="xs" c="dimmed" truncate style={{ minWidth: 0 }}>
                  · {shortLabel(tools[tools.length - 1], projectRoot)}
                </Text>
              )}
            </>
          )}
        </Box>
        <Box style={{ display: "flex", alignItems: "center", gap: 6, flexShrink: 0 }}>
          {!activeTool && tools.length > 0 && (
            tools.some((tool) => tool.status === "failed")
              ? <IconAlertCircleFilled size={16} color="var(--mantine-color-red-6)" aria-label={t("Falhou")} />
              : <IconCircleCheckFilled size={16} color="var(--mantine-color-green-5)" aria-label={t("Concluído")} />
          )}
          {cardOpen ? <IconChevronDown size={14} /> : <IconChevronRight size={14} />}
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
          }}
        >
          <Stack gap={0}>
            {tools.map((tool, index) => {
              const key = tool.callId || `${tool.name}-${index}`;
              const isRunning = tool.status === "running";
              const isExpanded = Boolean(expandedKeys[key]);
              const rawSummary = tool.summary?.trim() ?? "";
              const label = shortLabel(tool, projectRoot);
              const commandText = tool.input?.trim() || (rawSummary && rawSummary !== tool.name ? rawSummary : "");
              const outputText = tool.output?.trim() ?? "";
              const hasDetails = Boolean(commandText || outputText);
              const shell = isShellTool(tool.name);
              const isLocalPath = Boolean(rawSummary) && !/\s/.test(rawSummary) && (
                /^(\/|\.\.?\/|[a-zA-Z0-9._-]+\/[a-zA-Z0-9._/@:-]+)$/.test(rawSummary) ||
                /^(?:read|view|open|edit|write|multiedit|file_change|apply_patch|replace_file_content|write_to_file|list_dir|read_file|view_file)/i.test(tool.name.trim())
              );

              return (
                <Box
                  key={key}
                  style={{
                    borderTop: index > 0 ? "1px solid var(--mantine-color-default-border)" : undefined,
                  }}
                >
                  <Box
                    component="button"
                    type="button"
                    onClick={() => hasDetails && toggleItem(key)}
                    style={{
                      width: "100%",
                      display: "flex",
                      alignItems: "center",
                      gap: 6,
                      padding: "8px 12px",
                      background: "transparent",
                      border: "none",
                      cursor: hasDetails ? "pointer" : "default",
                      textAlign: "left",
                    }}
                  >
                    <Text size="xs" c={tool.status === "failed" ? "red" : "dimmed"} fw={500} style={{ flexShrink: 0 }}>
                      {isRunning ? t("Executando") : tool.status === "failed" ? t("Falhou") : t("Executou")}
                    </Text>
                    <Text
                      size="xs"
                      fw={600}
                      truncate
                      style={{ minWidth: 0, flexShrink: 1 }}
                      title={rawSummary || tool.name}
                    >
                      {label}
                    </Text>
                    {/^(?:mcp__|mcp:)/i.test(tool.name) && (
                      <Badge size="xs" variant="light" color="teal" style={{ flexShrink: 0 }}>MCP</Badge>
                    )}
                    {hasDetails && (
                      <Box style={{ display: "inline-flex", color: "var(--mantine-color-dimmed)", flexShrink: 0 }}>
                        {isExpanded ? <IconChevronDown size={13} /> : <IconChevronRight size={13} />}
                      </Box>
                    )}
                    {isLocalPath && (
                      <Box
                        component="span"
                        ml="auto"
                        onClick={(event) => {
                          event.stopPropagation();
                          void invoke("open_local_path", { path: rawSummary }).catch(() => {});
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
                  </Box>

                  {hasDetails && isExpanded && (
                      <Stack gap="xs" px={12} pb={12}>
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
                              c="dimmed"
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
            })}
          </Stack>
        </Box>
      )}
    </Box>
  );
}
