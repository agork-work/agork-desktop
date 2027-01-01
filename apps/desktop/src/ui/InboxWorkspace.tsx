import { LinkExterno } from "./LinkExterno";
import { useEffect, useState, type ReactNode } from "react";
import {
  ActionIcon,
  Badge,
  Box,
  Button,
  Divider,
  Group,
  Paper,
  ScrollArea,
  Stack,
  Text,
  Textarea,
  TextInput,
  Tooltip,
} from "@mantine/core";
import {
  IconCheck,
  IconCopy,
  IconExternalLink,
  IconInbox,
  IconMail,
  IconMailOpened,
  IconPlus,
  IconTrash,
  IconX,
} from "@tabler/icons-react";
import type { InboxItem } from "./inbox-types";
import type { PlannedStep } from "./step-plan";
import { useLanguage, useT } from "./i18n";

interface Props {
  item: InboxItem | null;
  onToggleRead: (id: string) => void;
  onUpdateSteps: (id: string, steps: PlannedStep[]) => void;
  onApprove: (item: InboxItem, editedSteps?: PlannedStep[]) => void;
  onReject: (item: InboxItem, feedback: string) => void;
  onOpenInChat: (item: InboxItem) => void;
  onQualityAction: (item: InboxItem, action: "fix" | "accept") => void;
  onDelete: (id: string) => void;
}

function statusBadgeMeta(status: InboxItem["status"]): { label: string; color: string } {
  switch (status) {
    case "pending":
      return { label: "Aguardando aprovação", color: "yellow" };
    case "approved":
      return { label: "Aprovado", color: "green" };
    case "rejected":
      return { label: "Reprovado", color: "red" };
    case "completed":
      return { label: "Entrega concluída", color: "teal" };
  }
}

function renderInlineMarkdown(text: string): ReactNode[] {
  const parts: ReactNode[] = [];
  const regex = /(\*\*[^*]+\*\*|`[^`]+`|\[[^\]]+\]\([^)]+\))/g;
  let lastIndex = 0;
  let match: RegExpExecArray | null;
  let key = 0;

  while ((match = regex.exec(text)) !== null) {
    if (match.index > lastIndex) {
      parts.push(text.slice(lastIndex, match.index));
    }
    const token = match[0];
    if (token.startsWith("**") && token.endsWith("**")) {
      parts.push(<strong key={key++}>{token.slice(2, -2)}</strong>);
    } else if (token.startsWith("`") && token.endsWith("`")) {
      parts.push(
        <code
          key={key++}
          style={{
            padding: "1px 5px",
            borderRadius: 4,
            fontSize: "0.88em",
            fontFamily: "var(--mantine-font-family-monospace)",
            background: "var(--mantine-color-default-hover)",
          }}
        >
          {token.slice(1, -1)}
        </code>,
      );
    } else {
      const linkMatch = token.match(/^\[([^\]]+)\]\(([^)]+)\)$/);
      if (linkMatch) {
        parts.push(
          <code
            key={key++}
            style={{
              padding: "1px 5px",
              borderRadius: 4,
              fontSize: "0.88em",
              fontFamily: "var(--mantine-font-family-monospace)",
              background: "var(--mantine-color-default-hover)",
            }}
          >
            {linkMatch[1]}
          </code>,
        );
      } else {
        parts.push(token);
      }
    }
    lastIndex = regex.lastIndex;
  }

  if (lastIndex < text.length) {
    parts.push(text.slice(lastIndex));
  }
  return parts;
}

function FormattedInboxBody({ body }: { body: string }) {
  const lines = body.split("\n");
  return (
    <Stack gap={6}>
      {lines.map((rawLine, idx) => {
        const line = rawLine.trim();
        if (!line) return <Box key={idx} h={4} />;
        if (line.startsWith("### ")) {
          return (
            <Text key={idx} size="sm" fw={700} mt={idx > 0 ? 6 : 0}>
              {renderInlineMarkdown(line.slice(4))}
            </Text>
          );
        }
        if (line.startsWith("## ")) {
          return (
            <Text key={idx} size="md" fw={700} mt={idx > 0 ? 8 : 0}>
              {renderInlineMarkdown(line.slice(3))}
            </Text>
          );
        }
        if (line.startsWith("![")) {
          const imgMatch = line.match(/^!\[([^\]]*)\]\(([^)]+)\)$/);
          if (imgMatch) {
            return (
              <Box key={idx} my={6}>
                <img
                  src={imgMatch[2]}
                  alt={imgMatch[1]}
                  style={{
                    maxWidth: "100%",
                    borderRadius: 8,
                    border: "1px solid var(--mantine-color-default-border)",
                    display: "block",
                  }}
                />
              </Box>
            );
          }
        }
        if (line.startsWith("- ") || line.startsWith("* ")) {
          return (
            <Group key={idx} align="flex-start" gap={8} wrap="nowrap" pl={4}>
              <Text size="sm" c="dimmed" lh={1.6}>•</Text>
              <Text size="sm" lh={1.6} style={{ flex: 1 }}>
                {renderInlineMarkdown(line.slice(2))}
              </Text>
            </Group>
          );
        }
        return (
          <Text key={idx} size="sm" lh={1.6}>
            {renderInlineMarkdown(line)}
          </Text>
        );
      })}
    </Stack>
  );
}

export function InboxWorkspace({
  item,
  onToggleRead,
  onUpdateSteps,
  onApprove,
  onReject,
  onOpenInChat,
  onQualityAction,
  onDelete,
}: Props) {
  const t = useT();
  const language = useLanguage();
  const [editedSteps, setEditedSteps] = useState<PlannedStep[]>([]);
  const [feedback, setFeedback] = useState("");
  const [copiedId, setCopiedId] = useState(false);

  useEffect(() => {
    setEditedSteps(item?.steps ? item.steps.map((s) => ({ ...s })) : []);
    setFeedback(item?.feedback ?? "");
    setCopiedId(false);
  }, [item?.id]);

  if (!item) {
    return (
      <Box
        className="chat-central"
        style={{
          display: "flex",
          flexDirection: "column",
          alignItems: "center",
          justifyContent: "center",
          height: "100%",
          padding: 32,
          color: "var(--mantine-color-dimmed)",
        }}
      >
        <IconInbox size={40} stroke={1.4} />
        <Text size="md" fw={600} mt="sm" c="var(--mantine-color-text)">
          {t("Caixa de entrada")}
        </Text>
        <Text size="sm" c="dimmed" ta="center" maw={420} mt={4}>
          {t("Selecione um plano ou entrega na lista à esquerda para ler com calma, editar passos, aprovar ou pedir ajustes.")}
        </Text>
      </Box>
    );
  }

  const badge = statusBadgeMeta(item.status);
  const canReview = item.status === "pending";
  const hasSteps = item.kind === "step-plan";

  const updateStepField = (index: number, field: "title" | "prompt", value: string) => {
    const next = editedSteps.map((step, i) => (i === index ? { ...step, [field]: value } : step));
    setEditedSteps(next);
    onUpdateSteps(item.id, next);
  };

  const addStep = () => {
    const next: PlannedStep[] = [
      ...editedSteps,
      { id: `step-${Date.now()}`, title: t("Passo {valor}", { valor: editedSteps.length + 1 }), prompt: "" },
    ];
    setEditedSteps(next);
    onUpdateSteps(item.id, next);
  };

  const removeStep = (index: number) => {
    const next = editedSteps.filter((_, i) => i !== index);
    setEditedSteps(next);
    onUpdateSteps(item.id, next);
  };

  return (
    <Box
      className="chat-central"
      style={{
        display: "flex",
        flexDirection: "column",
        height: "100%",
        minHeight: 0,
      }}
    >
      {/* Cabeçalho do item no estilo e-mail */}
      <Group
        className="agork-top-header" data-tauri-drag-region
        justify="space-between"
        align="center"
        px="md"
        py="sm"
        wrap="nowrap"
        style={{ borderBottom: "1px solid var(--mantine-color-default-border)", flexShrink: 0 }}
      >
        <Group gap="xs" wrap="nowrap" style={{ minWidth: 0 }}>
          <Tooltip label={copiedId ? t("ID copiado") : t("Copiar ID para referenciar no chat")}>
            <Badge
              component="button"
              type="button"
              aria-label={`${t("Copiar ID para referenciar no chat")}: ${item.id}`}
              variant="outline"
              color="gray"
              size="sm"
              style={{ cursor: "pointer", fontFamily: "var(--mantine-font-family-monospace)", flexShrink: 0 }}
              rightSection={copiedId ? <IconCheck size={11} /> : <IconCopy size={11} />}
              onClick={() => {
                void navigator.clipboard.writeText(item.id).then(() => {
                  setCopiedId(true);
                  window.setTimeout(() => setCopiedId(false), 1500);
                }).catch(() => {});
              }}
            >
              {item.id}
            </Badge>
          </Tooltip>
          <Badge size="sm" variant="light" color={badge.color} style={{ flexShrink: 0 }}>
            {t(item.kind === "question" ? "Precisa de você" : item.kind === "release-notes" ? "Notas da versão" : badge.label)}
          </Badge>
          <Text size="sm" fw={600} truncate>
            {item.title}
          </Text>
        </Group>

        <Group gap={6} wrap="nowrap" style={{ flexShrink: 0 }}>
          {item.kind === "ci-check" && /^https:\/\/github\.com\//i.test(item.body) && <LinkExterno url={item.body}><Button component="span" size="compact-xs" variant="subtle">{t("Ver no GitHub")}</Button></LinkExterno>}
          {item.kind !== "release-notes" && item.kind !== "ci-check" && (
          <Button
            size="compact-xs"
            variant="subtle"
            color="gray"
            leftSection={<IconExternalLink size={14} />}
            onClick={() => onOpenInChat(item)}
          >
            {t(item.kind === "question" ? "Responder" : item.kind === "quality-gate" ? "Abrir thread" : "Abrir no chat")}
          </Button>
          )}
          <Tooltip label={item.read ? t("Marcar como não lida") : t("Marcar como lida")}>
            <ActionIcon variant="subtle" color="gray" size="sm" aria-label={item.read ? t("Marcar como não lida") : t("Marcar como lida")} onClick={() => onToggleRead(item.id)}>
              {item.read ? <IconMail size={16} /> : <IconMailOpened size={16} />}
            </ActionIcon>
          </Tooltip>
          <Tooltip label={t("Remover da caixa de entrada")}>
            <ActionIcon variant="subtle" color="red" size="sm" aria-label={t("Remover da caixa de entrada")} onClick={() => onDelete(item.id)}>
              <IconTrash size={16} />
            </ActionIcon>
          </Tooltip>
        </Group>
      </Group>

      {/* Corpo do plano / entrega */}
      <ScrollArea flex={1} mih={0} type="auto" px="md" py="md" viewportProps={{ tabIndex: 0, role: "region", "aria-label": item.title }}>
        <Stack gap="md" maw={820} mx="auto">
          <Group gap="xs" c="dimmed">
            <Text size="xs" fw={600}>{item.projectName}</Text>
            {item.agentName && <Text size="xs">· @{item.agentName}</Text>}
            <Text size="xs">· {new Date(item.createdAt).toLocaleString(language, { dateStyle: "short", timeStyle: "short" })}</Text>
          </Group>

          {item.summary && (
            <Paper p="md" radius="md" withBorder bg="var(--mantine-color-body)">
              <Text size="xs" fw={600} c="dimmed" mb={4}>{t("Resumo")}</Text>
              <Text size="sm" style={{ whiteSpace: "pre-wrap" }}>{item.summary}</Text>
            </Paper>
          )}

          {hasSteps && (
            <Stack gap="sm">
              <Group justify="space-between" align="center">
                <Text size="sm" fw={600}>
                  {t("Passos do plano")} ({editedSteps.length})
                </Text>
                {canReview && (
                  <Button size="compact-xs" variant="subtle" leftSection={<IconPlus size={14} />} onClick={addStep}>
                    {t("Adicionar passo")}
                  </Button>
                )}
              </Group>
              {editedSteps.map((step, index) => (
                <Paper key={step.id} p="sm" radius="md" withBorder bg="var(--mantine-color-body)">
                  <Group justify="space-between" align="center" mb={6}>
                    <Text size="xs" fw={600} c="dimmed">
                      {t("Passo")} {index + 1}
                    </Text>
                    {canReview && editedSteps.length > 1 && (
                      <ActionIcon size="xs" variant="subtle" color="red" onClick={() => removeStep(index)} aria-label={t("Remover passo")}>
                        <IconTrash size={13} />
                      </ActionIcon>
                    )}
                  </Group>
                  {canReview ? (
                    <Stack gap="xs">
                      <TextInput
                        size="xs"
                        value={step.title}
                        onChange={(e) => updateStepField(index, "title", e.currentTarget.value)}
                        placeholder={t("Título do passo")}
                      />
                      <Textarea
                        size="xs"
                        autosize
                        minRows={2}
                        maxRows={6}
                        value={step.prompt}
                        onChange={(e) => updateStepField(index, "prompt", e.currentTarget.value)}
                        placeholder={t("Descrição e critérios do passo")}
                      />
                    </Stack>
                  ) : (
                    <Stack gap={4}>
                      <Text size="sm" fw={600}>{step.title}</Text>
                      <Text size="xs" c="dimmed" style={{ whiteSpace: "pre-wrap" }}>{step.prompt}</Text>
                    </Stack>
                  )}
                </Paper>
              ))}
            </Stack>
          )}

          {item.body && (
            <Paper p="md" radius="md" withBorder bg="var(--mantine-color-body)">
              <Text size="xs" fw={600} c="dimmed" mb={8}>
                {item.kind === "release-notes"
                  ? t("Notas da versão")
                  : item.kind === "delivery"
                    ? t("Detalhes da entrega")
                    : t("Conteúdo completo")}
              </Text>
              <FormattedInboxBody body={item.body} />
            </Paper>
          )}

          {item.changedFiles && item.changedFiles.length > 0 && (
            <Paper p="md" radius="md" withBorder bg="var(--mantine-color-body)">
              <Text size="xs" fw={600} c="dimmed" mb={6}>
                {t("Arquivos alterados")} ({item.changedFiles.length})
              </Text>
              <Stack gap={2}>
                {item.changedFiles.map((file) => (
                  <Text key={file} size="xs" ff="monospace">
                    {file}
                  </Text>
                ))}
              </Stack>
            </Paper>
          )}

          {item.feedback && !canReview && (
            <Paper p="md" radius="md" withBorder bg="var(--mantine-color-body)">
              <Text size="xs" fw={600} c="dimmed" mb={4}>{t("Comentário enviado")}</Text>
              <Text size="sm" style={{ whiteSpace: "pre-wrap" }}>{item.feedback}</Text>
            </Paper>
          )}
        </Stack>
      </ScrollArea>

      {/* Barra de decisão no rodapé (quando pendente de aprovação) */}
      {canReview && item.kind === "quality-gate" && <>
        <Divider />
        <Group justify="flex-end" p="md">
          <Button variant="default" onClick={() => onQualityAction(item, "accept")}>{t("Seguir assim mesmo")}</Button>
          <Button onClick={() => onQualityAction(item, "fix")}>{t("Tentar corrigir")}</Button>
        </Group>
      </>}
      {canReview && item.kind !== "quality-gate" && item.kind !== "ci-check" && item.kind !== "question" && (
        <>
          <Divider />
          <Box px="md" py="sm" style={{ flexShrink: 0 }}>
            <Stack gap="xs" maw={820} mx="auto">
              <Textarea
                autosize
                minRows={1}
                maxRows={4}
                placeholder={t("Comentário para reprovar ou pedir ajustes no plano…")}
                value={feedback}
                onChange={(e) => setFeedback(e.currentTarget.value)}
              />
              <Group justify="flex-end" gap="xs">
                <Button
                  size="xs"
                  variant="default"
                  color="red"
                  leftSection={<IconX size={14} />}
                  disabled={!feedback.trim()}
                  onClick={() => onReject(item, feedback.trim())}
                >
                  {t("Reprovar e pedir ajustes")}
                </Button>
                <Button
                  size="xs"
                  leftSection={<IconCheck size={14} />}
                  onClick={() => onApprove(item, hasSteps ? editedSteps : undefined)}
                >
                  {t("Aprovar e executar")}
                </Button>
              </Group>
            </Stack>
          </Box>
        </>
      )}
    </Box>
  );
}
