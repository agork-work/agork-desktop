import { useCallback, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Button, Group, Modal, ScrollArea, Stack, Text } from "@mantine/core";
import { resumoPr } from "./resumo-pr";
import { useConfirmar } from "./Confirmacao";
import { useT } from "./i18n";
import {
  cancelQualityGate, getQualityGate, listenQualityGates, loadQualityPreferences, previewQualityGate,
  saveQualityPreferences, startQualityGate, type GatePreview, type GateRequest, type QualityCheckRecord,
} from "../api/quality-gate";

type Plan = { request: GateRequest; preview: GatePreview; fingerprint: string | null; reused: QualityCheckRecord[] };
export type PrDecision = { action: "create" | "fix" | "cancel"; summary: string; checks?: QualityCheckRecord[] };

export function usePrepararPr() {
  const t = useT();
  const confirmar = useConfirmar();
  const [progress, setProgress] = useState<{ done: number; total: number } | null>(null);
  const [decision, setDecision] = useState<{ failed: boolean; summary: string } | null>(null);
  const gateRef = useRef<string | null>(null);
  const [background, setBackground] = useState(false);
  const resolver = useRef<((a: PrDecision["action"]) => void) | null>(null);
  const busy = useRef(false);
  const answer = (action: PrDecision["action"]) => {
    resolver.current?.(action);
    resolver.current = null;
    setDecision(null);
  };
  const preparar = useCallback(async (projectRoot: string, repoPath: string, automatic = false): Promise<PrDecision> => {
    if (busy.current) return { action: "cancel", summary: "" };
    busy.current = true;
    setBackground(automatic);
    let checks: QualityCheckRecord[] = [];
    let summary = "";
    const decide = async (failed: boolean) => {
      if (automatic) return "cancel" as const;
      setDecision({ failed, summary });
      return await new Promise<PrDecision["action"]>((resolve) => { resolver.current = resolve; });
    };
    try {
      const plan = await invoke<Plan>("plan_pr_quality", { projectRoot, repoPath });
      const reused = new Map(plan.reused.map((c) => [c.checkId, c]));
      checks = plan.preview.checks.map((c) => reused.get(c.id) ?? {
        checkId: c.id, label: c.label, kind: c.kind, status: "skipped", exitCode: null, durationMs: 0, output: "",
      });
      const missing = plan.preview.checks.filter((c) => !reused.has(c.id));
      if (!plan.fingerprint) throw new Error(t("Não foi possível identificar o conteúdo do repositório."));
      if (missing.length) {
        const prefs = await loadQualityPreferences(projectRoot);
        if (prefs.approvedSignatures?.[plan.request.root] !== plan.preview.signature) {
          const approved = await confirmar({
            titulo: t("Confirmar comandos do Quality Gate"),
            texto: (plan.preview.approvalCommands?.length ? plan.preview.approvalCommands : plan.preview.checks.map((c) => `${c.cwd}: ${c.command} ${c.args.join(" ")}`)).join("\n"),
            acao: t("Executar"),
          });
          if (!approved) {
            summary = resumoPr(checks);
            return { action: await decide(false), summary };
          }
          await saveQualityPreferences(projectRoot, {
            ...prefs, approvedSignatures: { ...prefs.approvedSignatures, [plan.request.root]: plan.preview.signature },
          });
        }
        const request = { ...plan.request, checkIds: missing.map((c) => c.id) };
        const preview = await previewQualityGate(request);
        setProgress({ done: reused.size, total: checks.length });
        let unsubscribe: (() => void) | undefined;
        try {
          let finish: ((record: Awaited<ReturnType<typeof getQualityGate>>) => void) | null = null;
          const finished = new Promise<Awaited<ReturnType<typeof getQualityGate>>>((resolve) => { finish = resolve; });
          const apply = (gate: NonNullable<Awaited<ReturnType<typeof getQualityGate>>>) => {
            setProgress({ done: reused.size + gate.checks.filter((c) => !["queued", "running"].includes(c.status)).length, total: checks.length });
            if (gate.status !== "running") finish?.(gate);
          };
          unsubscribe = await listenQualityGates((e) => { if (e.gateId === gateRef.current) apply(e.gate); });
          const id = await startQualityGate({ ...request, approvedSignature: preview.signature });
          gateRef.current = id;
          const initial = await getQualityGate(id);
          if (initial) apply(initial);
          const result = await finished;
          if (result) {
            for (const c of result.checks) reused.set(c.checkId, c);
            checks = checks.map((c) => reused.get(c.checkId) ?? c);
            if (result.stale || !result.fingerprint || result.fingerprint !== plan.fingerprint) {
              checks = checks.map((c) => ({ ...c, status: "skipped" }));
            }
          }
        } finally { unsubscribe?.(); gateRef.current = null; setProgress(null); }
      }
      summary = checks.length ? resumoPr(checks) : `## Verificações\n- ${t("Nenhuma verificação disponível")}`;
      const failed = checks.some((c) => ["failed", "timed_out"].includes(c.status));
      const incomplete = !checks.length || checks.some((c) => !["passed", "warning"].includes(c.status));
      return { action: failed || incomplete ? await decide(failed) : "create", summary, checks };
    } catch (e) {
      summary = `## Verificações\n- ${t("Verificação não executada")}`;
      return { action: await decide(false), summary };
    } finally { busy.current = false; setBackground(false); }
  }, [confirmar, t]);
  const dialog = <>
    <Modal opened={!!decision} onClose={() => answer("cancel")} title={t("Verificações antes do PR")} centered>
      <Stack>
        <ScrollArea.Autosize mah={300}><Text size="sm" style={{ whiteSpace: "pre-wrap" }}>{decision?.summary}</Text></ScrollArea.Autosize>
        <Group justify="flex-end">
          <Button variant="default" onClick={() => answer("cancel")}>{t("Cancelar")}</Button>
          {decision?.failed && <Button variant="light" onClick={() => answer("fix")}>{t("Corrigir e criar PR")}</Button>}
          <Button onClick={() => answer("create")}>{t("Criar PR assim mesmo")}</Button>
        </Group>
      </Stack>
    </Modal>
    <Modal opened={!!progress && !background} onClose={() => { if (gateRef.current) void cancelQualityGate(gateRef.current); }} title={t("Verificando")} centered>
      <Group justify="space-between">
        <Text>{t("Verificando · {done} de {total}", { done: progress?.done ?? 0, total: progress?.total ?? 0 })}</Text>
        <Button variant="default" onClick={() => { if (gateRef.current) void cancelQualityGate(gateRef.current); }}>{t("Cancelar")}</Button>
      </Group>
    </Modal>
  </>;
  return { preparar, progress, dialog };
}
