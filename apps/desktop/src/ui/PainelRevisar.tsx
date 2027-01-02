import { memo, useEffect, useMemo, useState } from "react";
import { ActionIcon, Box, Button, Group, Loader, ScrollArea, Stack, Text, UnstyledButton } from "@mantine/core";
import { IconAlertCircle, IconChevronDown, IconChevronRight, IconCircleX, IconSettings } from "@tabler/icons-react";
import { carregarDiff } from "../api/messages_db";
import { montarPedidoDeCorrecao, type QualityGateRecord } from "../api/quality-gate";
import { CartaoQualityGate, useQualidadeDaThread } from "./CartaoQualityGate";
import { CodeDiffViewer, computeDiffLines, type DiffLineComment } from "./CodeDiffViewer";
import { useT } from "./i18n";
import { mensagensStore } from "./mensagens-store";
import { parseQualityOutput, qualityCheckName } from "./quality-output";
import { agruparPorArquivo, separarApontamentos, type Apontamento, type ArquivoRevisado } from "./revisao";
import { useConteudoDaThread } from "./use-conteudo-thread";

const SEM_APONTAMENTOS: Apontamento[] = [];

function apontamentosDe(gates: QualityGateRecord[]): Apontamento[] {
  return gates.filter((gate) => !gate.stale && gate.status !== "running").flatMap((gate) => gate.checks
    .filter((check) => ["failed", "timed_out"].includes(check.status))
    .flatMap((check) => parseQualityOutput(check.output).diagnostics.map((item) => ({
      ...item, gateId: gate.id, checkId: check.checkId, repoPath: gate.repoPath, verificacao: qualityCheckName(check.kind), saida: `${check.label}\n${check.output}`,
    }))));
}

export function PainelRevisar({ projectRoot, messageKey, threadId }: { projectRoot: string; messageKey: string; threadId: string }) {
  const t = useT();
  const { alteracoes, gateIds } = useConteudoDaThread(messageKey, threadId);
  const { atuais, ids, status } = useQualidadeDaThread(gateIds);
  const arquivos = useMemo(() => agruparPorArquivo(alteracoes, projectRoot), [alteracoes, projectRoot]);
  const { porArquivo, fora } = useMemo(() => separarApontamentos(arquivos, apontamentosDe(atuais)), [arquivos, atuais]);
  const podeCorrigir = status === "failed";
  // Evita mandar a mesma falha duas vezes enquanto o agente trabalha.
  const [enviados, setEnviados] = useState<Set<string>>(() => new Set());

  const corrigir = (prompt: string, label: string, gateId: string) => {
    const alvo = mensagensStore.get(messageKey).find((message) => message.qualityGateIds?.includes(gateId));
    window.dispatchEvent(new CustomEvent("agork:thread-send", { detail: {
      threadId, text: prompt, selectedAgentId: alvo?.agentId, direct: true, preserveDraft: true, qualityCorrection: label,
    } }));
  };
  const corrigirApontamento = (item: Apontamento) => {
    setEnviados((atual) => new Set(atual).add(chaveDoApontamento(item)));
    const gate = atuais.find((g) => g.id === item.gateId);
    if (!gate) return;
    void montarPedidoDeCorrecao(gate, { checkId: item.checkId, texto: `${item.path}:${item.line}\n${item.message}\n\n${item.saida}` })
      .then((prompt) => corrigir(prompt, item.verificacao, item.gateId)).catch(console.error);
  };

  return (
    <ScrollArea h="100%" type="auto" className="painel-revisar">
      <Stack gap={0} pb="md">
        <Group px="sm" py={6} justify="space-between" wrap="nowrap" align="flex-start">
          <Box style={{ flex: 1, minWidth: 0 }}>
            {ids.length ? <CartaoQualityGate ids={ids} showOpen={false} recolhido onOpen={() => {}}
              onFix={(prompt, label, gate) => corrigir(prompt, label, gate.id)}
              onAddGate={(id, anterior) => mensagensStore.set(messageKey, (atual) => atual.map((message) =>
                message.qualityGateIds?.includes(anterior)
                  ? { ...message, qualityGateIds: message.qualityGateIds.map((antigo) => antigo === anterior ? id : antigo) } : message))} />
              : <Text size="sm" c="dimmed" py={4}>{t("Nenhuma verificação nesta thread.")}</Text>}
          </Box>
          <ActionIcon variant="subtle" color="gray" size="sm" aria-label={t("Configurar Quality Gate")} title={t("Configurar Quality Gate")}
            onClick={() => window.dispatchEvent(new CustomEvent("agork:open-quality", { detail: { threadId } }))}>
            <IconSettings size={15} />
          </ActionIcon>
        </Group>
        {fora.map((item, i) => (
          <Group key={i} className="revisar-fora" gap="xs" px="sm" py={6} wrap="nowrap" align="flex-start">
            <NotaDeFalha item={item} local enviado={enviados.has(chaveDoApontamento(item))} onCorrigir={podeCorrigir ? corrigirApontamento : undefined} />
          </Group>
        ))}
        {arquivos.length === 0 && <Text size="sm" c="dimmed" ta="center" px="md" py="xl">{t("Nenhum arquivo alterado nesta thread ainda.")}</Text>}
        {arquivos.map((arquivo, i) => (
          <ArquivoDoDiff key={arquivo.chave} arquivo={arquivo} inicialAberto={i === 0}
            apontamentos={porArquivo.get(arquivo.chave) ?? SEM_APONTAMENTOS}
            threadId={threadId} enviados={enviados} onCorrigir={podeCorrigir ? corrigirApontamento : undefined} />
        ))}
      </Stack>
    </ScrollArea>
  );
}

const chaveDoApontamento = (item: Apontamento) => JSON.stringify([item.gateId, item.path, item.line, item.message]);

function NotaDeFalha({ item, local = false, enviado = false, onCorrigir }: { item: Apontamento; local?: boolean; enviado?: boolean; onCorrigir?: (item: Apontamento) => void }) {
  const t = useT();
  return (
    <Group className="revisar-nota" gap="xs" wrap="nowrap" align="flex-start" role="note">
      <IconCircleX size={16} color="var(--mantine-color-red-6)" style={{ flexShrink: 0, marginTop: 2 }} />
      <Box style={{ flex: 1, minWidth: 0 }}>
        <Text size="xs" fw={600}>{t(item.verificacao)}{local ? ` · ${item.path}:${item.line}` : ""}</Text>
        <Text size="xs" style={{ overflowWrap: "anywhere", whiteSpace: "pre-wrap" }}>{item.message}</Text>
      </Box>
      {enviado ? <Text size="xs" c="dimmed">{t("Enviado ao agente")}</Text> : onCorrigir && <Button size="compact-xs" variant="light" onClick={() => onCorrigir(item)}>{t("Corrigir")}</Button>}
    </Group>
  );
}

interface Conteudo { original: string | null; updated: string | null; mais: number; menos: number }

const ArquivoDoDiff = memo(function ArquivoDoDiff({ arquivo, inicialAberto, apontamentos, threadId, enviados, onCorrigir }: {
  enviados: Set<string>; arquivo: ArquivoRevisado; inicialAberto: boolean; apontamentos: Apontamento[]; threadId: string; onCorrigir?: (item: Apontamento) => void;
}) {
  const t = useT();
  const [escolha, setEscolha] = useState<boolean | null>(null);
  // Arquivo com falha abre sozinho, até a pessoa decidir.
  const aberto = escolha ?? (inicialAberto || apontamentos.length > 0);
  const [conteudo, setConteudo] = useState<Conteudo | "erro" | null>(null);
  const primeira = arquivo.edicoes[0];
  const ultima = arquivo.edicoes[arquivo.edicoes.length - 1];
  const indisponivel = [primeira, ultima].some((change) => change.diffAvailable === false || change.redacted);
  useEffect(() => {
    if (indisponivel) return;
    let vivo = true;
    void Promise.all([carregarDiff(primeira), primeira === ultima ? null : carregarDiff(ultima)]).then(([antes, depois]) => {
      if (!vivo) return;
      const original = antes.original;
      const updated = (depois ?? antes).updated;
      const linhas = primeira === ultima ? null : computeDiffLines(original, updated);
      setConteudo({ original, updated,
        mais: linhas ? linhas.filter((linha) => linha.tipo === "adicionada").length : primeira.additions,
        menos: linhas ? linhas.filter((linha) => linha.tipo === "removida").length : primeira.deletions });
    }).catch(() => { if (vivo) setConteudo("erro"); });
    return () => { vivo = false; };
  }, [primeira, ultima, indisponivel]);

  const notas = useMemo(() => {
    const porLinha = new Map<number, React.ReactNode>();
    for (const linha of new Set(apontamentos.map((item) => item.line))) {
      porLinha.set(linha, apontamentos.filter((item) => item.line === linha)
        .map((item, i) => <NotaDeFalha key={i} item={item} enviado={enviados.has(chaveDoApontamento(item))} onCorrigir={onCorrigir} />));
    }
    return porLinha;
  }, [apontamentos, enviados, onCorrigir]);
  const comentar = (payload: DiffLineComment) => window.dispatchEvent(new CustomEvent("agork:thread-comment", { detail: { threadId, payload } }));
  const Seta = aberto ? IconChevronDown : IconChevronRight;
  const numeros = conteudo && conteudo !== "erro" ? conteudo : primeira === ultima ? { mais: primeira.additions, menos: primeira.deletions } : null;

  return (
    <Box className="revisar-arquivo">
      <UnstyledButton className="revisar-arquivo__titulo" aria-expanded={aberto} onClick={() => setEscolha(!aberto)}>
        <Seta size={14} style={{ flexShrink: 0 }} />
        <Text size="sm" fw={500} truncate="start" title={arquivo.path} style={{ flex: 1, minWidth: 0 }}>{arquivo.path}</Text>
        {apontamentos.length > 0 && <IconAlertCircle size={15} color="var(--mantine-color-red-6)" role="img" aria-label={t("Com falha")} />}
        {numeros && <Group gap={6} wrap="nowrap"><Text size="xs" c="green">+{numeros.mais}</Text><Text size="xs" c="red">−{numeros.menos}</Text></Group>}
      </UnstyledButton>
      {aberto && (indisponivel || conteudo === "erro"
        ? <Stack gap={6} px="sm" pb="sm">
            <Text size="xs" c="dimmed">{t(indisponivel ? "O conteúdo desta alteração não foi guardado." : "Não foi possível carregar esta alteração.")}</Text>
            {[...notas.values()]}
          </Stack>
        : conteudo ? <CodeDiffViewer path={arquivo.path} original={conteudo.original} updated={conteudo.updated} embedded inteiro notas={notas} onCommentLine={comentar} />
        : <Group px="sm" pb="sm"><Loader size={14} /></Group>)}
    </Box>
  );
});
