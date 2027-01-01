import { useEffect, useState } from "react";
import { ActionIcon, Button, Group, Loader, Menu, Text, Tooltip } from "@mantine/core";
import { IconClipboardList, IconCpu, IconDots, IconFileDiff, IconServer2, IconTerminal2 } from "@tabler/icons-react";
import { getProjectEnvironments } from "../api/vault";
import type { PainelId } from "./Cabecalho";
import { useQualidadeDaThread } from "./CartaoQualityGate";
import { useT } from "./i18n";
import { agruparPorArquivo } from "./revisao";
import { useConteudoDaThread } from "./use-conteudo-thread";

interface Props {
  projectRoot: string;
  messageKey: string;
  threadId: string | null;
  aberto: PainelId | null;
  onAlternar: (painel: PainelId) => void;
}

/** Painéis ao lado da conversa. Um por vez, para a tela não encher. */
export function BotoesDoPainel({ projectRoot, messageKey, threadId, aberto, onAlternar }: Props) {
  const t = useT();
  const [ambiente, setAmbiente] = useState<string | null>(null);
  useEffect(() => {
    let vivo = true;
    const carregar = () => void getProjectEnvironments(projectRoot)
      .then((config) => { if (vivo) setAmbiente(config.environments.find((item) => item.id === config.activeId)?.name ?? null); })
      .catch(() => { if (vivo) setAmbiente(null); });
    carregar();
    window.addEventListener("agork:environments-changed", carregar);
    return () => { vivo = false; window.removeEventListener("agork:environments-changed", carregar); };
  }, [projectRoot]);

  const botao = (painel: PainelId) => ({
    size: "compact-xs" as const,
    variant: aberto === painel ? "light" : "subtle",
    color: aberto === painel ? "blue" : "gray",
    "aria-pressed": aberto === painel,
    onClick: () => onAlternar(painel),
  });
  return (
    <Group gap={4} wrap="nowrap" className="painel-botoes">
      {threadId && <BotaoRevisar projectRoot={projectRoot} messageKey={messageKey} threadId={threadId} props={botao("revisar")} />}
      <Tooltip label={t("Ambiente, repositórios e integrações")} withinPortal>
        <Button {...botao("ambiente")} leftSection={<IconServer2 size={15} />} maw={180} aria-label={ambiente ?? t("Ambiente")}><span className="painel-rotulo">{ambiente ?? t("Ambiente")}</span></Button>
      </Tooltip>
      <Button {...botao("terminal")} leftSection={<IconTerminal2 size={15} />} aria-label="Terminal"><span className="painel-rotulo">Terminal</span></Button>
      <Menu position="bottom-end" withinPortal>
        <Menu.Target>
          <ActionIcon size="sm" variant={aberto === "tasks" || aberto === "agents" ? "light" : "subtle"}
            color={aberto === "tasks" || aberto === "agents" ? "blue" : "gray"} aria-label={t("Mais painéis")}>
            <IconDots size={16} />
          </ActionIcon>
        </Menu.Target>
        <Menu.Dropdown>
          <Menu.Item leftSection={<IconClipboardList size={15} />} onClick={() => onAlternar("tasks")}>{t("Lista de tarefas")}</Menu.Item>
          <Menu.Item leftSection={<IconCpu size={15} />} onClick={() => onAlternar("agents")}>{t("Agentes")}</Menu.Item>
        </Menu.Dropdown>
      </Menu>
    </Group>
  );
}

function BotaoRevisar({ projectRoot, messageKey, threadId, props }: {
  projectRoot: string; messageKey: string; threadId: string; props: Record<string, unknown>;
}) {
  const t = useT();
  const { alteracoes, gateIds } = useConteudoDaThread(messageKey, threadId);
  const { status, falhas } = useQualidadeDaThread(gateIds);
  const total = agruparPorArquivo(alteracoes, projectRoot).length;
  const trabalhando = status === "running" || status === "fixing";
  const aviso = status === "fixing" ? t("Corrigindo") : status === "running" ? t("Verificando")
    : status === "failed" ? falhas ? t("{n} com falha", { n: falhas }) : t("Precisa de você") : null;
  return (
    <Button {...props} leftSection={trabalhando ? <Loader size={13} /> : <IconFileDiff size={15} />}>
      {total === 0 ? t("Revisar") : total === 1 ? t("Revisar 1 arquivo") : t("Revisar {n} arquivos", { n: total })}
      {aviso && <Text component="span" inherit c={status === "failed" ? "red" : "dimmed"}>&nbsp;· {aviso}</Text>}
    </Button>
  );
}
