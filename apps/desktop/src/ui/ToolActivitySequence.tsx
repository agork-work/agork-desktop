import { Box } from "@mantine/core";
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
  return <Box my="xs" w="100%">{separarAtividades(tools).map((entry, index) => entry.kind === "edit"
    ? <LinhaDeEdicao key={index} edits={entry.edits} tools={entry.tools} projectRoot={projectRoot} onCommentLine={onCommentLine} />
    : <ToolActivityCard key={index} tools={entry.tools} projectRoot={projectRoot} t={t} />)}</Box>;
}
