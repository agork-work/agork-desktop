import { useEffect, useMemo, useRef, useState, type RefObject } from "react";
import { Badge, Button, Code, Group, Loader, Modal, Paper, ScrollArea, Stack, Text, Tooltip } from "@mantine/core";
import { IconAlertCircle, IconCheck, IconChevronDown, IconCircleX, IconClock, IconPlayerStop, IconRefresh, IconShieldCheck, IconX } from "@tabler/icons-react";
import {
  cancelQualityGate, getQualityGate, listenQualityGates, previewQualityGate, readQualityGateFile,
  montarPedidoDeCorrecao, refreshQualityGate, startQualityGate, type QualityGateRecord, type QualityFixCycle,
  getQualityFixCycle, listenQualityFixes, stopQualityFix, continueQualityFix, acceptQualityFix, getQualityFixFiles, loadQualityPreferences, type QualityFixFile,
} from "../api/quality-gate";
import { lerPerfil } from "../api/settings";
import { CodeDiffViewer } from "./CodeDiffViewer";
import { useConfirmar } from "./Confirmacao";
import { useT, useTextoDoErro } from "./i18n";
import { parseQualityOutput, qualityCheckName } from "./quality-output";

function useGates(ids: string[], refresh: boolean, element?: RefObject<HTMLDivElement | null>) {
  const key = [...new Set(ids)].join(",");
  const [gates, setGates] = useState<Record<string, QualityGateRecord>>({});
  useEffect(() => {
    if (!key) { setGates({}); return; }
    const wanted = key.split(",");
    let live = true;
    let stop: (() => void) | undefined;
    const update = (gate: QualityGateRecord | null) => {
      if (live && gate) setGates((prev) => ({ ...prev, [gate.id]: gate }));
    };
    const reload = (verify = false) => {
      for (const id of wanted) {
        void (verify ? refreshQualityGate(id) : getQualityGate(id)).then(update).catch(console.error);
      }
    };
    const onFocus = () => {
      const rect = element?.current?.getBoundingClientRect();
      const visible = !rect || (rect.bottom >= 0 && rect.top <= window.innerHeight);
      reload(refresh && visible);
    };
    const observer = refresh && element?.current && typeof IntersectionObserver !== "undefined"
      ? new IntersectionObserver((entries) => { if (entries.some((entry) => entry.isIntersecting)) reload(true); })
      : null;
    if (observer && element?.current) observer.observe(element.current);
    void listenQualityGates((event) => { if (wanted.includes(event.gateId)) update(event.gate); })
      .then((unlisten) => { if (live) stop = unlisten; else unlisten(); });
    reload();
    window.addEventListener("focus", onFocus);
    window.addEventListener("agork:quality-code-changed", onFocus);
    return () => { live = false; stop?.(); observer?.disconnect(); window.removeEventListener("focus", onFocus); window.removeEventListener("agork:quality-code-changed", onFocus); };
  }, [key, refresh, element]);
  return useMemo(() => key ? key.split(",").flatMap((id) => gates[id] ? [gates[id]] : []) : [], [key, gates]);
}

function statusInfo(gate: QualityGateRecord): { color: string; icon: React.ReactNode; label: string; vars?: Record<string, string | number> } {
  if (gate.stale && gate.status !== "running") return { color: "gray", icon: <IconClock size={16} />, label: "O código mudou depois desta verificação" };
  const total = gate.checks.length;
  const done = gate.checks.filter((c) => !["queued", "running"].includes(c.status)).length;
  const failed = gate.checks.filter((c) => ["failed", "timed_out"].includes(c.status)).length;
  if (gate.status === "running") return { color: "blue", icon: <Loader size={14} />, label: "Verificando o código · {done} de {total}", vars: { done: Math.min(done + 1, total), total } };
  const warnings = gate.checks.filter(c => c.status === "warning").length;
  if (gate.status === "passed" && warnings) return { color: "yellow", icon: <IconAlertCircle size={16} />, label: "{count} verificações com aviso", vars: { count: warnings } };
  if (gate.status === "passed") return { color: "green", icon: <IconCheck size={16} />, label: "{total} verificações passaram", vars: { total } };
  if (gate.status === "failed") return { color: "red", icon: <IconCircleX size={16} />, label: "{failed} de {total} falhou", vars: { failed, total } };
  if (gate.status === "cancelled") return { color: "gray", icon: <IconX size={16} />, label: "Verificação cancelada" };
  const missing = gate.checks.find((c) => c.status === "unavailable");
  return { color: "yellow", icon: <IconAlertCircle size={16} />, label: "Não foi possível rodar: {check}", vars: { check: missing?.label ?? "—" } };
}

function useFixCycles(gates: QualityGateRecord[]) {
  const origins = JSON.stringify([...new Set(gates.flatMap((g) => g.originRunId ? [JSON.stringify([g.originRunId, g.repoPath])] : []))]);
  const [cycles, setCycles] = useState<Record<string, QualityFixCycle>>({});
  useEffect(() => {
    const keys: string[] = JSON.parse(origins);
    if (!keys.length) { setCycles({}); return; }
    let live = true;
    let stop: (() => void) | undefined;
    const update = (cycle: QualityFixCycle | null) => {
      if (live && cycle) {
        const key = JSON.stringify([cycle.originRunId, cycle.root]);
        if (keys.includes(key)) setCycles((prev) => ({ ...prev, [key]: cycle }));
      }
    };
    for (const key of keys) {
      const [origin, root] = JSON.parse(key) as [string, string];
      void getQualityFixCycle(origin, root).then(update).catch(console.error);
    }
    void listenQualityFixes(update).then((unlisten) => { if (live) stop = unlisten; else unlisten(); });
    return () => { live = false; stop?.(); };
  }, [origins]);
  return cycles;
}

export type StatusDaQualidade = "fixing" | "running" | "failed" | "passed" | "incomplete" | null;

/** Última verificação de cada repositório da thread, já contando as da correção automática. */
export function useQualidadeDaThread(ids: string[], element?: RefObject<HTMLDivElement | null>) {
  const base = useGates(ids, true, element);
  const cycles = useFixCycles(base);
  const extras = useGates(Object.values(cycles).flatMap((c) => c.gateId && !ids.includes(c.gateId) ? [c.gateId] : []), false);
  return useMemo(() => {
    const recentes = (gates: QualityGateRecord[]) => {
      const porRepo = new Map<string, QualityGateRecord>();
      for (const gate of gates) {
        if (!porRepo.has(gate.repoPath) || porRepo.get(gate.repoPath)!.startedAt <= gate.startedAt) porRepo.set(gate.repoPath, gate);
      }
      return [...porRepo.values()];
    };
    const daThread = recentes(base);
    const atuais = recentes([...base, ...extras]);
    const fixes = daThread.flatMap((g) => {
      const cycle = cycles[JSON.stringify([g.originRunId, g.repoPath])];
      return cycle ? [cycle] : [];
    });
    const status: StatusDaQualidade = !atuais.length ? null
      : fixes.some((c) => c.state === "fixing") ? "fixing"
      : fixes.some((c) => c.state === "verifying") ? "running"
      : fixes.some((c) => ["review", "exhausted", "interrupted"].includes(c.state)) ? "failed"
      : atuais.some((g) => g.status === "running") ? "running"
      : atuais.some((g) => g.status === "failed" && !g.stale) ? "failed"
      : atuais.every((g) => g.status === "passed" && !g.stale) ? "passed" : "incomplete";
    const falhas = atuais.filter((g) => !g.stale).flatMap((g) => g.checks)
      .filter((c) => ["failed", "timed_out"].includes(c.status)).length;
    return { atuais, ids: daThread.map((g) => g.id), status, falhas };
  }, [base, extras, cycles]);
}

export function ThreadQualityStatus({ ids, onOpen }: { ids: string[]; onOpen?: () => void }) {
  const t = useT();
  const badgeRef = useRef<HTMLDivElement>(null);
  const { status } = useQualidadeDaThread(ids, badgeRef);
  if (!ids.length) return null;
  if (!status) return <div ref={badgeRef} />;
  const label = status === "fixing" ? "Corrigindo" : status === "running" ? "Verificando o código" : status === "failed" ? "Precisa de você"
    : status === "passed" ? "Sua vez · Código verificado" : "Sua vez";
  if (onOpen) {
    const resultado = { fixing: "Corrigindo", running: "Verificando", failed: "Com falha", passed: "Passou", incomplete: "Incompleto" }[status];
    return <div ref={badgeRef} aria-live="polite"><Button size="compact-xs" variant="subtle" color={status === "failed" ? "red" : "gray"}
      leftSection={status === "running" || status === "fixing" ? <Loader size={13} /> : <IconShieldCheck size={15} />} onClick={onOpen}>
      Quality Gate · {t(resultado)}
    </Button></div>;
  }
  return <div ref={badgeRef} aria-live="polite"><Badge size="sm" variant="light" color={status === "running" || status === "fixing" ? "blue" : status === "failed" ? "red" : "gray"}>{t(label)}</Badge></div>;
}

export function CartaoQualityGate({ ids, onOpen, onFix, onAddGate, showOpen = true, recolhido = false }: {
  ids: string[]; onOpen: () => void; showOpen?: boolean; recolhido?: boolean; onFix: (prompt: string, label: string, gate: QualityGateRecord) => void; onAddGate: (id: string, previousId: string) => void;
}) {
  const t = useT();
  const textoDoErro = useTextoDoErro();
  const confirmar = useConfirmar();
  const cardRef = useRef<HTMLDivElement>(null);
  const gates = useGates(ids, true, cardRef);
  const cycles = useFixCycles(gates);
  const [finalGates, setFinalGates] = useState<Record<string, QualityGateRecord>>({});
  const [limits, setLimits] = useState<Record<string, number>>({});
  const projects = JSON.stringify([...new Set(gates.map((g) => g.projectRoot))]);
  useEffect(() => {
    let live = true;
    for (const project of JSON.parse(projects) as string[]) void loadQualityPreferences(project).then((p) => {
      if (live) setLimits((prev) => ({ ...prev, [project]: p.maxFixAttempts ?? 2 }));
    }).catch(console.error);
    return () => { live = false; };
  }, [projects]);
  const cycleGateIds = [...new Set(Object.values(cycles).flatMap((c) => c.gateId ? [c.gateId] : []))].join(",");
  useEffect(() => {
    let live = true;
    for (const id of cycleGateIds.split(",").filter(Boolean)) void getQualityGate(id).then((g) => {
      if (live && g) setFinalGates((prev) => ({ ...prev, [id]: g }));
    }).catch(console.error);
    return () => { live = false; };
  }, [cycleGateIds]);
  const [file, setFile] = useState<{ path: string; line: number; content: string } | null>(null);
  const selectedLine = useRef<HTMLDivElement>(null);
  useEffect(() => { selectedLine.current?.scrollIntoView({ block: "center" }); }, [file]);
  const [output, setOutput] = useState<{ label: string; text: string } | null>(null);
  const [fixFiles, setFixFiles] = useState<QualityFixFile[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const mounted = useRef(true);
  useEffect(() => { mounted.current = true; return () => { mounted.current = false; }; }, []);
  const grouped = useMemo(() => gates, [gates]);

  const rerun = async (gate: QualityGateRecord) => {
    if (!gate.request) return;
    setBusy(gate.id); setError(null);
    try {
      const plan = await previewQualityGate(gate.request);
      if (plan.signature !== gate.request.approvedSignature && !(await confirmar({
        titulo: t("Verificar o código depois de cada entrega?"),
        texto: t("O Agork executará os comandos abaixo neste projeto.") + "\n\n" + plan.checks.map((c) => c.label).join("\n"),
        acao: t("Ativar"),
      }))) return;
      const id = await startQualityGate({ ...gate.request, approvedSignature: plan.signature });
      onAddGate(id, gate.id);
    } catch (e) { setError(textoDoErro(e)); } finally { setBusy(null); }
  };
  const openFile = async (id: string, path: string, line: number) => {
    try { setFile({ path, line, content: await readQualityGateFile(id, path) }); }
    catch (e) { setError(textoDoErro(e)); }
  };
  if (!grouped.length) return <div ref={cardRef} />;
  return <Paper ref={cardRef} withBorder={!recolhido} p={recolhido ? 0 : "sm"} radius="md" mt={recolhido ? 0 : "sm"} bg={recolhido ? "transparent" : undefined}>
    <Stack gap="xs">
      {showOpen && <Group justify="space-between">
        <Button size="compact-xs" variant="subtle" leftSection={<IconShieldCheck size={15} />} onClick={onOpen}>Quality Gate</Button>
      </Group>}
      {grouped.map((gate) => {
        const cycle = cycles[JSON.stringify([gate.originRunId, gate.repoPath])];
        const shown = cycle?.gateId ? finalGates[cycle.gateId] ?? gate : gate;
        const info = statusInfo(shown);
        const failed = shown.checks.filter((c) => ["failed", "timed_out"].includes(c.status));
        const fixing = cycle?.state === "fixing" || cycle?.state === "verifying";
        const review = cycle && ["review", "exhausted", "interrupted", "stopped"].includes(cycle.state);
        const running = gate.status === "running";
        const name = gate.repoPath.split(/[\\/]/).filter(Boolean).at(-1);
        const podeCorrigir = failed.length > 0 && !fixing && !review && !running && !shown.stale;
        const corrigir = () => {
          setBusy(gate.id);
          void montarPedidoDeCorrecao(shown)
            .then((prompt) => onFix(prompt, failed.map((c) => t(qualityCheckName(c.kind))).join(", "), gate))
            .catch((e) => setError(textoDoErro(e))).finally(() => setBusy(null));
        };
        return <Stack key={gate.id} gap={5}>
          {grouped.length > 1 && <Text size="xs" c="dimmed">{name}</Text>}
          <Group gap="xs" justify="space-between">
            <div aria-live="polite"><Group gap={6} wrap="nowrap"><Text component="span" c={info.color} style={{ display: "inline-flex" }}>{info.icon}</Text>
              <Text size="sm" fw={500}>{fixing ? t(cycle.state === "fixing" ? "Corrigindo · tentativa {attempt} de {limit}" : "Verificando o código", { attempt: cycle.attempt, limit: limits[gate.projectRoot] ?? 2 }) : review ? t("Precisa de você") : t(info.label, info.vars)}</Text></Group></div>
            <Group gap={4}>
              {recolhido && podeCorrigir && <Button size="compact-xs" variant="light" disabled={busy === gate.id} onClick={corrigir}>{t("Corrigir tudo")}</Button>}
              {fixing && cycle ? <Button size="compact-xs" variant="subtle" onClick={() => void stopQualityFix(cycle.originRunId).catch((e) => setError(textoDoErro(e)))}>{t("Parar")}</Button>
                : running ? <Button size="compact-xs" variant="subtle" leftSection={<IconPlayerStop size={13} />}
                onClick={() => void cancelQualityGate(gate.id).catch((e) => setError(textoDoErro(e)))}>{t("Cancelar")}</Button>
                : <Button size="compact-xs" variant="subtle" loading={busy === gate.id} leftSection={<IconRefresh size={13} />}
                  onClick={() => void rerun(gate)}>{t(gate.stale || gate.status === "cancelled" ? "Verificar agora" : "Rodar de novo")}</Button>}
            </Group>
          </Group>
          {!running && !recolhido && <Text size="xs" c="dimmed">{(gate.checks.reduce((sum, check) => sum + check.durationMs, 0) / 1000).toFixed(1)}s</Text>}
          {cycle && <Text size="xs" c="dimmed">{t("Correções")}: {cycle.attempt} · {t("Tokens")}: {cycle.tokensInput + cycle.tokensOutput}
            {cycle.state === "accepted" && cycle.acceptedBy ? ` · ${cycle.acceptedBy}` : ""}</Text>}
          {cycle && cycle.attempt > 0 && <Button size="compact-xs" variant="subtle" onClick={() =>
            void getQualityFixFiles(cycle.originRunId).then(setFixFiles).catch((e) => setError(textoDoErro(e)))
          }>{t("Ver alterações da correção")}</Button>}
          {(review || cycle?.state === "passed") && cycle?.detail && <DetalheDoCiclo detail={cycle.detail} cor={review ? "orange" : "dimmed"} />}
          <details open={!recolhido && gate.status === "failed" && !gate.stale ? true : undefined}>
            <summary style={{ cursor: "pointer", display: "flex", alignItems: "center", gap: 4, fontSize: "var(--mantine-font-size-sm)" }}><IconChevronDown size={13} /> {t("Ver verificações")}</summary>
            <Stack gap="xs" mt="xs">
              {shown.checks.map((check) => {
                const parsed = parseQualityOutput(check.output);
                const color = check.status === "passed" ? "green" : check.status === "failed" || check.status === "timed_out" ? "red" : check.status === "warning" ? "yellow" : "gray";
                return <BoxCheck key={check.checkId}>
                  <Group gap="xs" wrap="wrap">
                    <Badge color={color} size="xs">{t(check.status)}</Badge>
                    <Tooltip label={check.label}><Text size="sm" fw={500}>{t(qualityCheckName(check.kind))}</Text></Tooltip>
                    <Text size="xs" c="dimmed">{(check.durationMs / 1000).toFixed(1)}s</Text>
                  </Group>
                  <Code block>{check.label}</Code>
                  {parsed.diagnostics.map((d, i) => <Group key={i} gap="xs">
                    <Button size="compact-xs" variant="subtle" onClick={() => void openFile(gate.id, d.path, d.line)}>{d.path}:{d.line}</Button>
                    <Text size="xs">{d.message}</Text>
                  </Group>)}
                  {!parsed.diagnostics.length && parsed.fallback && <Code block>{parsed.fallback}</Code>}
                  {check.output && <Button size="compact-xs" variant="subtle" onClick={() => setOutput({ label: check.label, text: check.output })}>{t("Ver saída completa")}</Button>}
                </BoxCheck>;
              })}
            </Stack>
          </details>
          {review && cycle && <Group gap="xs">
            <Button size="compact-xs" variant="light" onClick={() => void continueQualityFix(shown.id).catch((e) => setError(textoDoErro(e)))}>{t(cycle.state === "interrupted" ? "Continuar correção" : cycle.attempt === 0 ? "Corrigir" : "Tentar mais uma vez")}</Button>
            {["review", "exhausted"].includes(cycle.state) && <Button size="compact-xs" variant="subtle" onClick={() => void lerPerfil().then((p) => acceptQualityFix(cycle.originRunId, cycle.root, p.name)).catch((e) => setError(textoDoErro(e)))}>{t("Seguir assim mesmo")}</Button>}
          </Group>}
          {podeCorrigir && !recolhido && <Button size="compact-xs" variant="light" disabled={busy === gate.id} onClick={corrigir}>{t("Corrigir")}</Button>}
        </Stack>;
      })}
      {error && <Text size="xs" c="red" role="alert">{error}</Text>}
    </Stack>
    <Modal opened={Boolean(output)} onClose={() => setOutput(null)} title={output?.label} size="lg">
      <Stack><ScrollArea.Autosize mah={450}><Code block>{output?.text}</Code></ScrollArea.Autosize>
        <Button onClick={() => void navigator.clipboard.writeText(output?.text ?? "")}>{t("Copiar")}</Button></Stack>
    </Modal>
    <Modal opened={fixFiles !== null} onClose={() => setFixFiles(null)} title={t("Alterações da correção")} size="xl">
      <ScrollArea.Autosize mah={550}><Stack>{fixFiles?.map((file) => <Stack key={`${file.attempt}:${file.path}`}>
        <Text size="sm" fw={500}>{t("Tentativa")} {file.attempt} · {file.path}</Text>
        <CodeDiffViewer path={file.path} original={file.original} updated={file.updated} />
      </Stack>)}</Stack></ScrollArea.Autosize>
    </Modal>
    <Modal opened={Boolean(file)} onClose={() => setFile(null)} title={file ? `${file.path}:${file.line}` : ""} size="xl">
      <ScrollArea.Autosize mah={500}><Code block>{file?.content.split("\n").map((line, i) =>
        <div key={i} ref={i + 1 === file.line ? selectedLine : undefined} style={{ background: i + 1 === file.line ? "var(--mantine-color-yellow-light)" : undefined }}>{String(i + 1).padStart(4)}  {line}</div>)}</Code></ScrollArea.Autosize>
    </Modal>
  </Paper>;
}

/** Primeira linha: motivo do Agork. O resto é a explicação do agente, que não passa pela tradução. */
function DetalheDoCiclo({ detail, cor }: { detail: string; cor: string }) {
  const t = useT();
  const [motivo, ...resposta] = detail.split("\n");
  return <>
    <Text size="xs" c={cor}>{t(motivo)}</Text>
    {resposta.length > 0 && <Text size="xs" c="dimmed" style={{ whiteSpace: "pre-wrap" }}>{resposta.join("\n")}</Text>}
  </>;
}

function BoxCheck({ children }: { children: React.ReactNode }) {
  return <Paper withBorder p="xs" radius="sm"><Stack gap={4}>{children}</Stack></Paper>;
}
