import { Box, Button, Group, Modal, Text } from "@mantine/core";
import { IconCheck, IconChevronDown, IconChevronRight, IconPencil, IconFilePlus, IconTrash, IconX } from "@tabler/icons-react";
import { invoke } from "@tauri-apps/api/core";
import { lazy, Suspense, useState } from "react";
import type { DiffLineComment } from "./CodeDiffViewer";
import type { FileEditItem, ToolActivityItem } from "./chat-types";
import { useT } from "./i18n";

const CodeDiffViewer = lazy(() => import("./CodeDiffViewer").then(module => ({ default: module.CodeDiffViewer })));

export function LinhaDeEdicao({ edits, tools, projectRoot, onCommentLine }: {
  edits: FileEditItem[];
  tools: ToolActivityItem[];
  projectRoot?: string;
  onCommentLine?: (payload: DiffLineComment) => void;
}) {
  const t = useT();
  const [open, setOpen] = useState(false);
  const [expanded, setExpanded] = useState(false);
  const edit = edits[0];
  if (!edit) return null;
  const failed = tools.some(tool => tool.status === "failed");
  const running = tools.some(tool => tool.status === "running");
  const Icon = edit.kind === "created" ? IconFilePlus : edit.kind === "deleted" ? IconTrash : IconPencil;
  const verb = failed ? t("Não conseguiu editar") : edit.kind === "created" ? t(running ? "Criando" : "Criou")
    : edit.kind === "deleted" ? t("Excluiu") : t(running ? "Editando" : "Editou");
  const patchAvailable = !failed && edits.some(item => item.patch || item.fullPatch);
  const additions = edits.every(item => item.additions !== null) ? edits.reduce((sum, item) => sum + (item.additions ?? 0), 0) : null;
  const deletions = edits.every(item => item.deletions !== null) ? edits.reduce((sum, item) => sum + (item.deletions ?? 0), 0) : null;
  const path = edit.path;
  const fullPath = /^(?:\/|[A-Za-z]:[\\/])/.test(path) || !projectRoot ? path : projectRoot.replace(/[\\/]+$/, "") + "/" + path;
  const viewers = (embedded: boolean) => edits.filter((item, index) => !item.fullPatch || edits.findIndex(e => e.fullPatch) === index).map((item, index) => item.patch || item.fullPatch ? (
    <Suspense key={index} fallback={<Text size="xs" c="dimmed">{t("Carregando…")}</Text>}>
      <CodeDiffViewer path={path} patch={item.patch ?? item.fullPatch} embedded={embedded} onCommentLine={onCommentLine} />
    </Suspense>
  ) : <Text key={index} size="xs" c="dimmed">{t("Mudança completa do arquivo indisponível")}</Text>);
  return <Box mt={4}>
    <Box component="button" type="button" aria-expanded={patchAvailable ? open : undefined}
      onClick={() => patchAvailable && setOpen(!open)}
      style={{ display: "flex", alignItems: "center", gap: 7, width: "100%", padding: "6px 8px", textAlign: "left", color: "inherit",
        background: "transparent", border: "1px solid var(--mantine-color-default-border)", borderRadius: 6, cursor: patchAvailable ? "pointer" : "default" }}>
      <Icon size={15} aria-hidden="true" color="var(--mantine-color-dimmed)" />
      <Text size="xs" fw={500}>{verb}</Text>
      <Text size="xs" fw={600} truncate title={fullPath} style={{ flex: 1, minWidth: 0 }}>{path}</Text>
      {edits.length > 1 && <Text size="xs" c="dimmed">· {t("{count} vezes", { count: edits.length })}</Text>}
      {edit.reverted && <Text size="xs" c="dimmed">{t("Revertido")}</Text>}
      {!failed && !running && additions !== null && additions > 0 && <Text size="xs" c="green">+{additions}</Text>}
      {!failed && !running && deletions !== null && deletions > 0 && <Text size="xs" c="red">−{deletions}</Text>}
      {failed ? <IconX size={14} color="var(--mantine-color-red-6)" aria-label={t("Falhou")} /> : !running && <IconCheck size={14} color="var(--mantine-color-teal-6)" aria-label={t("Concluída")} />}
      {patchAvailable && (open ? <IconChevronDown size={14} aria-hidden="true" /> : <IconChevronRight size={14} aria-hidden="true" />)}
    </Box>
    {tools.some(tool => tool.callId.startsWith("command-change:")) && <Text size="xs" c="dimmed">{t("Alterado por comandos")}</Text>}
    {edits.some(item => item.redacted) && <Text size="xs" c="dimmed">{t("Valores ocultos. A reversão automática está indisponível.")}</Text>}
    {open && patchAvailable && <Box mt={4}>
      {edits.some(item => item.fullPatch) && <Text size="xs" c="dimmed">{t("Ver a mudança completa do arquivo")}</Text>}
      {viewers(true)}
      <Group justify="flex-end" gap="xs" mt={4}>
        <Button size="compact-xs" variant="subtle" onClick={() => setExpanded(true)}>{t("Ampliar")}</Button>
        <Button size="compact-xs" variant="subtle" onClick={() => void invoke("open_local_path", { path: fullPath }).catch(() => {})}>{t("Abrir arquivo")}</Button>
      </Group>
    </Box>}
    <Modal opened={expanded} onClose={() => setExpanded(false)} title={path} size="90%">
      {expanded && viewers(false)}
    </Modal>
  </Box>;
}
