import { useEffect, useRef, useState } from "react";
import { Box, Button, Group, Popover, ScrollArea, Text, UnstyledButton } from "@mantine/core";
import { IconCheck, IconChevronDown, IconChevronRight, IconClock, IconGitMerge, IconGitPullRequest, IconGitPullRequestClosed, IconX } from "@tabler/icons-react";
import { LinkExterno } from "./LinkExterno";
import { buscarSituacao } from "./consultar-pr";
import { useT } from "./i18n";
import { agruparPrs, prAberto, type PrComSituacao, type PrRef, type PrSituacao } from "./prs-da-conversa";

function IconePr({ situacao, size = 15 }: { situacao?: PrSituacao; size?: number }) {
  const detalhes = situacao?.detalhes;
  if (detalhes?.mergedAt) return <IconGitMerge size={size} color="var(--mantine-color-violet-6)" style={{ flexShrink: 0 }} />;
  if (detalhes && !prAberto(detalhes)) return <IconGitPullRequestClosed size={size} color="var(--mantine-color-red-6)" style={{ flexShrink: 0 }} />;
  return <IconGitPullRequest size={size} style={{ flexShrink: 0 }}
    color={detalhes && !detalhes.isDraft ? "var(--mantine-color-green-6)" : "var(--mantine-color-dimmed)"} />;
}

function Ci({ ci }: { ci: PrSituacao["ci"] }) {
  const t = useT();
  if (!ci) return null;
  const [Icone, cor, texto] = ci === "falhou" ? [IconX, "red", "CI falhou"] as const
    : ci === "rodando" ? [IconClock, "dimmed", "CI rodando"] as const : [IconCheck, "green", "CI passou"] as const;
  return <Group component="span" gap={3} wrap="nowrap" c={cor} style={{ flexShrink: 0 }}>
    <Icone size={13} /><Text span size="xs">{t(texto)}</Text>
  </Group>;
}

function LinhaPr({ pr, consultavel }: { pr: PrComSituacao; consultavel: boolean }) {
  const t = useT();
  const detalhes = pr.situacao?.detalhes;
  const repo = `${pr.repo} #${pr.numero}`;
  const complemento = detalhes?.isDraft && prAberto(detalhes) ? t("Rascunho")
    : consultavel && pr.situacao && !detalhes ? t("Não foi possível consultar") : null;
  return <LinkExterno url={pr.url} className="agork-pr-linha"
    ariaLabel={[detalhes?.title, t("Abrir PR {number} de {repo} no navegador", { number: pr.numero, repo: `${pr.owner}/${pr.repo}` }),
      pr.situacao?.ci ? t(`CI ${pr.situacao.ci}`) : null].filter(Boolean).join(" · ")}>
    <IconePr situacao={pr.situacao} />
    <Box component="span" style={{ flex: 1, minWidth: 0 }}>
      <Text span display="block" size="sm" truncate>{detalhes?.title ?? repo}</Text>
      {(detalhes || complemento) && <Text span display="block" size="xs" c="dimmed" truncate>
        {[detalhes ? repo : null, complemento].filter(Boolean).join(" · ")}
      </Text>}
    </Box>
    <Ci ci={pr.situacao?.ci ?? null} />
  </LinkExterno>;
}

/** PRs de uma conversa no chat principal: o link direto quando há um, um botão com a lista quando há vários. */
export function PrsDaConversa({ prs, projectRoot }: { prs: PrRef[]; projectRoot: string | null }) {
  const t = useT();
  const ref = useRef<HTMLSpanElement>(null);
  const prsAtuais = useRef(prs);
  prsAtuais.current = prs;
  const atualizar = useRef<() => void>(() => {});
  const [situacoes, setSituacoes] = useState<ReadonlyMap<string, PrSituacao>>(new Map());
  const [aberto, setAberto] = useState(false);
  const [verEncerrados, setVerEncerrados] = useState(false);
  const urls = prs.map((pr) => pr.url).join("\n");

  useEffect(() => {
    setSituacoes(new Map());
    if (!projectRoot || !urls) return;
    let vivo = true, visivel = false;
    const carregar = (force = false) => {
      if (!visivel) return;
      for (const pr of prsAtuais.current) {
        const consulta = new URL(pr.url).hostname === "github.com"
          ? buscarSituacao(pr, projectRoot, force) : Promise.resolve<PrSituacao>({ detalhes: null, ci: null });
        void consulta.then((situacao) => {
          if (!vivo) return;
          // Uma falha passageira não apaga o que já se sabia.
          setSituacoes((atual) => !situacao.detalhes && atual.get(pr.url)?.detalhes ? atual : new Map(atual).set(pr.url, situacao));
        });
      }
    };
    atualizar.current = () => carregar(true);
    let observer: IntersectionObserver | undefined;
    if (typeof IntersectionObserver === "undefined") { visivel = true; carregar(); }
    else {
      observer = new IntersectionObserver((entries) => {
        visivel = entries.some((entry) => entry.isIntersecting);
        carregar();
      });
      if (ref.current) observer.observe(ref.current);
    }
    const aoFocar = () => carregar(true);
    window.addEventListener("focus", aoFocar);
    return () => { vivo = false; observer?.disconnect(); window.removeEventListener("focus", aoFocar); };
  }, [urls, projectRoot]);

  if (!prs.length) return null;
  if (prs.length === 1) {
    const [pr] = prs;
    return <span ref={ref} style={{ display: "inline-flex" }}><LinkExterno url={pr.url} ariaLabel={t("Abrir PR {number} de {repo} no navegador", { number: pr.numero, repo: `${pr.owner}/${pr.repo}` })}>
      <Button component="span" size="compact-xs" variant="subtle" leftSection={<IconePr situacao={situacoes.get(pr.url)} size={14} />}>PR #{pr.numero}</Button>
    </LinkExterno></span>;
  }

  const { abertos, semInformacao, encerrados, mesclados, falhas, completo } = agruparPrs(prs, situacoes);
  const fechados = encerrados.length - mesclados;
  const contar = (n: number, um: string, varios: string) => n === 1 ? t(um) : t(varios, { n });
  const textoAbertos = contar(abertos.length, "1 aberto", "{n} abertos");
  const textoEncerrados = [
    mesclados ? contar(mesclados, "1 mesclado", "{n} mesclados") : null,
    fechados ? contar(fechados, "1 fechado", "{n} fechados") : null,
  ].filter(Boolean).join(" · ");
  const consultavel = Boolean(projectRoot);

  return <span ref={ref} style={{ display: "inline-flex" }}>
    <Popover opened={aberto} onChange={setAberto} position="bottom-start" shadow="md" radius="md" width={380} withinPortal trapFocus>
      <Popover.Target>
        <Button size="compact-xs" variant={aberto ? "light" : "subtle"} leftSection={<IconGitPullRequest size={14} />}
          rightSection={<IconChevronDown size={12} />}
          onClick={() => { if (!aberto) atualizar.current(); setAberto(!aberto); }}>
          {t("{n} PRs", { n: prs.length })}
          {completo && abertos.length > 0 && ` · ${textoAbertos}`}
          {falhas > 0 && <Text span inherit c="red">&nbsp;· {contar(falhas, "1 falhou", "{n} falharam")}</Text>}
        </Button>
      </Popover.Target>
      <Popover.Dropdown p={6} aria-label={t("Pull requests da conversa")}>
        <ScrollArea.Autosize mah="min(360px, 50vh)" type="auto" scrollbars="y" offsetScrollbars="present" styles={{ content: { display: "block", minWidth: 0 } }}>
          {abertos.length > 0 && <Text size="xs" fw={600} c="dimmed" px={8} py={4}>{textoAbertos}</Text>}
          {abertos.map((pr) => <LinhaPr key={pr.url} pr={pr} consultavel={consultavel} />)}
          {semInformacao.map((pr) => <LinhaPr key={pr.url} pr={pr} consultavel={consultavel} />)}
          {encerrados.length > 0 && <Box className={abertos.length + semInformacao.length > 0 ? "agork-pr-encerrados" : undefined}>
            <UnstyledButton className="agork-pr-linha" aria-expanded={verEncerrados} onClick={() => setVerEncerrados(!verEncerrados)}>
              <IconGitMerge size={15} color="var(--mantine-color-violet-6)" style={{ flexShrink: 0 }} />
              <Text span size="sm" style={{ flex: 1 }}>{textoEncerrados}</Text>
              {verEncerrados ? <IconChevronDown size={14} /> : <IconChevronRight size={14} />}
            </UnstyledButton>
            {verEncerrados && encerrados.map((pr) => <LinhaPr key={pr.url} pr={pr} consultavel={consultavel} />)}
          </Box>}
        </ScrollArea.Autosize>
      </Popover.Dropdown>
    </Popover>
  </span>;
}
