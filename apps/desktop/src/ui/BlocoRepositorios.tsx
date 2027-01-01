import { useState } from "react";
import { Box, Group, ScrollArea, Stack, Text, Tooltip, UnstyledButton } from "@mantine/core";
import { IconGitBranch, IconGitPullRequest, IconShield, IconShieldCheck, IconShieldX, IconX } from "@tabler/icons-react";
import { useT } from "./i18n";
import { ordenarRepositorios, type Repositorio } from "./repositorios";

const VISIVEIS = 4;

/** Verificação do Quality Gate de um repositório, quando há uma. */
export interface VerificacaoDoRepo {
  gateId: string;
  state: "passou" | "falhou" | "desatualizado" | "verificando" | "nao_verificado";
  label: string;
}

export function BlocoRepositorios({ repos, daConversa, onAbrir, verificacoes = {}, onVerificar }: {
  repos: Repositorio[];
  daConversa: Set<string>;
  onAbrir: (path: string) => void;
  verificacoes?: Record<string, VerificacaoDoRepo>;
  onVerificar?: (gateId: string) => void;
}) {
  const t = useT();
  const [todos, setTodos] = useState(false);
  if (repos.length === 0) return null;

  const ordenados = ordenarRepositorios(repos, daConversa);
  // Os da conversa nunca ficam escondidos.
  const limite = Math.max(VISIVEIS, daConversa.size);
  const lista = todos ? ordenados : ordenados.slice(0, limite);
  const restantes = ordenados.length - limite;

  return (
    <Stack gap={2} className="agork-repos" style={{ flexShrink: 0, minWidth: 0, overflow: "hidden" }}>
      <Text size="xs" fw={600} c="dimmed" px={8}>{repos.length === 1 ? t("Repositório") : t("Repositórios")}</Text>
      <ScrollArea.Autosize
        mah="28vh"
        type="auto"
        scrollbars="y"
        styles={{ content: { display: "block", width: "100%", minWidth: 0 } }}
      >
        <Stack gap={2} style={{ width: "100%", minWidth: 0 }}>
          {lista.map((repo) => {
            const usado = daConversa.has(repo.path);
            return (
              <UnstyledButton
                key={repo.path}
                className="agork-repo"
                data-conversa={usado || undefined}
                title={usado ? t("Alterado nesta conversa") : repo.remoteRepo ?? repo.path}
                onClick={() => onAbrir(repo.path)}
              >
                {/* Uma linha por repositório, para não tomar o espaço das conversas. */}
                <Text size="sm" truncate="end" style={{ flexShrink: 0, maxWidth: "55%" }}>{repo.name}</Text>
                <Group gap={3} wrap="nowrap" c="dimmed" style={{ flex: 1, minWidth: 0 }}>
                  {repo.branch && <IconGitBranch size={11} style={{ flexShrink: 0 }} />}
                  <Text size="xs" truncate="end">{repo.branch}</Text>
                </Group>
                {verificacoes[repo.path] && onVerificar && (() => {
                  const verificacao = verificacoes[repo.path];
                  const Icone = verificacao.state === "passou" ? IconShieldCheck : verificacao.state === "falhou" ? IconShieldX : IconShield;
                  const cor = verificacao.state === "falhou" ? "red" : verificacao.state === "passou" ? "green" : "dimmed";
                  return (
                    <Tooltip label={verificacao.label} withinPortal>
                      <Box
                        component="span"
                        role="button"
                        tabIndex={0}
                        aria-label={verificacao.label}
                        c={cor}
                        style={{ display: "flex", flexShrink: 0 }}
                        onClick={(event) => { event.stopPropagation(); onVerificar(verificacao.gateId); }}
                      >
                        <Icone size={14} />
                      </Box>
                    </Tooltip>
                  );
                })()}
                {repo.pipelineBroken && (
                  <Tooltip label={t("Pipeline quebrado")} withinPortal>
                    <Box component="span" role="img" aria-label={t("Pipeline quebrado")} c="red" style={{ display: "flex" }}>
                      <IconX size={14} />
                    </Box>
                  </Tooltip>
                )}
                {!!repo.openPrs && (
                  <Group gap={3} wrap="nowrap" c={repo.branchPr ? "green" : "dimmed"} style={{ flexShrink: 0 }}>
                    <IconGitPullRequest size={13} />
                    <Text size="xs">{repo.branchPr ? `#${repo.branchPr}` : repo.openPrs}</Text>
                  </Group>
                )}
              </UnstyledButton>
            );
          })}
        </Stack>
      </ScrollArea.Autosize>
      {restantes > 0 && (
        <UnstyledButton className="agork-repo" onClick={() => setTodos((atual) => !atual)}>
          <Text size="xs" c="dimmed">{todos ? t("Ver menos") : t("Ver os outros {n}", { n: restantes })}</Text>
        </UnstyledButton>
      )}
    </Stack>
  );
}
