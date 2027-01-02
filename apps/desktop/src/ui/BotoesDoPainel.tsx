import { useEffect, useState } from "react";
import { ActionIcon, Group, Indicator, Loader, Menu, Tooltip } from "@mantine/core";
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
      <Tooltip label={ambiente ? `${t("Ambiente")}: ${ambiente}` : t("Ambiente, repositórios e integrações")} withinPortal>
        <ActionIcon {...botao("ambiente")} size="md" aria-label={ambiente ?? t("Ambiente")}><IconServer2 size={17} /></ActionIcon>
      </Tooltip>
      <Tooltip label="Terminal" withinPortal>
        <ActionIcon {...botao("terminal")} size="md" aria-label="Terminal"><IconTerminal2 size={17} /></ActionIcon>
      </Tooltip>
      <Tooltip label={t("Mais painéis")} withinPortal>
        <span className="painel-mais">
          <Menu position="bottom-end" withinPortal>
            <Menu.Target>
              <ActionIcon size="md" variant={aberto === "tasks" || aberto === "agents" ? "light" : "subtle"}
                color={aberto === "tasks" || aberto === "agents" ? "blue" : "gray"} aria-label={t("Mais painéis")}>
                <IconDots size={17} />
              </ActionIcon>
            </Menu.Target>
            <Menu.Dropdown>
              <Menu.Item leftSection={<IconClipboardList size={15} />} onClick={() => onAlternar("tasks")}>{t("Lista de tarefas")}</Menu.Item>
              <Menu.Item leftSection={<IconCpu size={15} />} onClick={() => onAlternar("agents")}>{t("Agentes")}</Menu.Item>
            </Menu.Dropdown>
          </Menu>
        </span>
      </Tooltip>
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
  const rotulo = (total === 0 ? t("Revisar") : total === 1 ? t("Revisar 1 arquivo") : t("Revisar {n} arquivos", { n: total })) + (aviso ? ` · ${aviso}` : "");
  return (
    <Tooltip label={rotulo} withinPortal>
      <Indicator label={total > 0 ? total : undefined} size={14} offset={4} disabled={total === 0 && !trabalhando} color={status === "failed" ? "red" : "blue"} withBorder>
        <ActionIcon {...props} size="md" aria-label={rotulo}>
          {trabalhando ? <Loader size={14} /> : <IconFileDiff size={17} />}
        </ActionIcon>
      </Indicator>
    </Tooltip>
  );
}
