import { Box, Stack, Text } from "@mantine/core";
import type { DiffLineComment } from "./CodeDiffViewer";
import type { ToolActivityItem } from "./chat-types";
import { separarAtividades } from "./ferramentas";
import { ToolActivityCard } from "./ToolActivityCard";
import { LinhaDeEdicao } from "./LinhaDeEdicao";

export function ToolActivitySequence({ tools, projectRoot, t, onCommentLine }: {
  tools: ToolActivityItem[]; projectRoot?: string;
  t: (key: string, vars?: Record<string, string | number>) => string;
  onCommentLine?: (payload: DiffLineComment) => void;
}) {
  const entries = separarAtividades(tools);
  const edicoes = entries.filter((entry) => entry.kind === "edit");
  const porComandos = edicoes.some((entry) => entry.tools.some((tool) => tool.callId.startsWith("command-change:")));
  const ocultos = edicoes.some((entry) => entry.edits.some((item) => item.redacted));
  return <Box my="xs" w="100%">
    {(porComandos || ocultos) && <Stack gap={2} mb={4}>
      {porComandos && <Text size="xs" c="dimmed">{t("Alterado por comandos")}</Text>}
      {ocultos && <Text size="xs" c="dimmed">{t("Valores ocultos. A reversão automática está indisponível.")}</Text>}
    </Stack>}
    {entries.map((entry, index) => entry.kind === "edit"
      ? <LinhaDeEdicao key={index} edits={entry.edits} tools={entry.tools} projectRoot={projectRoot} onCommentLine={onCommentLine} />
      : <ToolActivityCard key={index} tools={entry.tools} projectRoot={projectRoot} t={t} />)}
  </Box>;
}
