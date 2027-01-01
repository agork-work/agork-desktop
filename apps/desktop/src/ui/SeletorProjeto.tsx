import { useEffect, useState } from "react";
import { Box, Combobox, Group, Loader, ScrollArea, Text, UnstyledButton, useCombobox } from "@mantine/core";
import { IconCheck, IconMessage, IconPin, IconPinnedFilled, IconPlus, IconSelector, IconSettings, IconTrash } from "@tabler/icons-react";
import type { ProjectInfo } from "../api/types";
import { useConfirmar } from "./Confirmacao";
import { useT } from "./i18n";
import { plataforma } from "./plataforma";
import { corDoProjeto, iconeDoProjeto } from "./project-appearance";
import { ordenarProjetos } from "./projetos-fixados";

/** O que acontece num projeto que não está na tela: algo esperando você ou um agente rodando. */
export type AvisoDoProjeto = "atencao" | "rodando";

interface Props {
  projetos: ProjectInfo[];
  projetoAtual: ProjectInfo | null;
  fixados: string[];
  avisos: Record<string, AvisoDoProjeto>;
  onSelecionar: (projeto: ProjectInfo) => void;
  onNovo: () => void;
  onAlternarPin: (root: string) => void;
  onEditar?: (projeto: ProjectInfo) => void;
  onExcluir: (projeto: ProjectInfo) => void;
  modoChatAtivo: boolean;
  onEscolherChat: () => void;
}

const nomeDe = (projeto: ProjectInfo) => projeto.appearance?.displayName || projeto.name;

function Aviso({ tipo }: { tipo?: AvisoDoProjeto }) {
  const t = useT();
  if (!tipo) return null;
  if (tipo === "rodando") return <Loader size={10} aria-label={t("Em progresso")} />;
  return (
    <Box
      component="span"
      role="img"
      aria-label={t("Precisa de atenção")}
      w={8}
      h={8}
      style={{ borderRadius: "50%", background: "var(--mantine-color-orange-6)", flexShrink: 0 }}
    />
  );
}

export function SeletorProjeto({ projetos, projetoAtual, fixados, avisos, onSelecionar, onNovo, onAlternarPin, onEditar, onExcluir, modoChatAtivo, onEscolherChat }: Props) {
  const t = useT();
  const confirmar = useConfirmar();
  const [busca, setBusca] = useState("");
  const combobox = useCombobox({
    onDropdownClose: () => {
      combobox.resetSelectedOption();
      combobox.focusTarget();
      setBusca("");
    },
    onDropdownOpen: () => combobox.focusSearchInput(),
  });

  // Ao filtrar, Enter já abre o primeiro resultado.
  useEffect(() => {
    if (busca) combobox.selectFirstOption();
  }, [busca]);

  const ordenados = ordenarProjetos(projetos, fixados);
  const termo = busca.trim().toLowerCase();
  const visiveis = ordenados.filter((projeto) => nomeDe(projeto).toLowerCase().includes(termo));
  const tecla = plataforma() === "macos" ? "⌘" : "Ctrl+";

  const avisoDeFora = Object.entries(avisos).filter(([root]) => root !== projetoAtual?.root);
  const resumo = avisoDeFora.some(([, tipo]) => tipo === "atencao") ? "atencao" : avisoDeFora.length > 0 ? "rodando" : undefined;
  const Icone = iconeDoProjeto(projetoAtual?.appearance?.icon);
  const fixado = projetoAtual ? fixados.includes(projetoAtual.root) : false;

  const escolher = (valor: string) => {
    combobox.closeDropdown();
    if (valor === "chat") onEscolherChat();
    else if (valor === "novo") onNovo();
    else if (valor === "fixar" && projetoAtual) onAlternarPin(projetoAtual.root);
    else if (valor === "editar" && projetoAtual) onEditar?.(projetoAtual);
    else if (valor === "remover" && projetoAtual) {
      const projeto = projetoAtual;
      void (async () => {
        const ok = await confirmar({
          titulo: t("Remover projeto da lista?"),
          texto: t("\"{nome}\" sai da lista do Agork. Os arquivos da pasta continuam no computador.", { nome: nomeDe(projeto) }),
          acao: t("Remover"),
        });
        if (ok) onExcluir(projeto);
      })();
    } else {
      const projeto = projetos.find((item) => item.root === valor);
      if (projeto) onSelecionar(projeto);
    }
  };

  const acao = (value: string, icone: React.ReactNode, texto: string, color?: string) => (
    <Combobox.Option value={value} key={value}>
      <Group gap={9} wrap="nowrap" c={color}>
        {icone}
        <Text size="sm">{texto}</Text>
      </Group>
    </Combobox.Option>
  );

  return (
    <Combobox store={combobox} onOptionSubmit={escolher} withinPortal>
      <Combobox.Target targetType="button">
        <UnstyledButton
          className="agork-project-switch"
          onClick={() => combobox.toggleDropdown()}
          aria-label={t("Trocar de projeto")}
          title={projetoAtual?.description ?? projetoAtual?.root}
        >
          <Box className="agork-project-switch__icon">
            {modoChatAtivo
              ? <IconMessage size={17} />
              : <Icone size={17} color={corDoProjeto(projetoAtual?.appearance?.color)} />}
          </Box>
          <Box style={{ flex: 1, minWidth: 0 }}>
            <Text size="sm" fw={600} truncate="end">{modoChatAtivo ? t("Chat (sem projeto)") : projetoAtual ? nomeDe(projetoAtual) : t("Escolher projeto")}</Text>
            {!modoChatAtivo && projetoAtual && (
              <Text size="xs" c="dimmed" truncate="end">{projetoAtual.description || projetoAtual.root}</Text>
            )}
          </Box>
          <Aviso tipo={resumo} />
          <IconSelector size={15} style={{ flexShrink: 0 }} />
        </UnstyledButton>
      </Combobox.Target>

      <Combobox.Dropdown>
        <Combobox.Search value={busca} onChange={(event) => setBusca(event.currentTarget.value)} placeholder={t("Buscar projeto…")} />
        <Combobox.Options>
          <ScrollArea.Autosize mah={280} type="auto">
            {(!termo || t("Chat (sem projeto)").toLowerCase().includes(termo)) && (
              <Combobox.Option value="chat" active={modoChatAtivo}>
                <Group gap={9} wrap="nowrap">
                  <IconMessage size={16} style={{ flexShrink: 0 }} />
                  <Text size="sm" truncate="end" style={{ flex: 1 }}>{t("Chat (sem projeto)")}</Text>
                  {modoChatAtivo && <IconCheck size={14} style={{ flexShrink: 0 }} />}
                </Group>
              </Combobox.Option>
            )}
            {visiveis.length === 0 && <Combobox.Empty>{t("Nenhum resultado")}</Combobox.Empty>}
            {visiveis.map((projeto) => {
              const IconeItem = iconeDoProjeto(projeto.appearance?.icon);
              const posicao = ordenados.indexOf(projeto) + 1;
              const atual = !modoChatAtivo && projeto.root === projetoAtual?.root;
              return (
                <Combobox.Option value={projeto.root} key={projeto.root} active={atual}>
                  <Group gap={9} wrap="nowrap">
                    <IconeItem size={16} color={corDoProjeto(projeto.appearance?.color)} style={{ flexShrink: 0 }} />
                    <Text size="sm" truncate="end" style={{ flex: 1 }}>{nomeDe(projeto)}</Text>
                    {fixados.includes(projeto.root) && <IconPinnedFilled size={11} style={{ flexShrink: 0 }} />}
                    {!atual && <Aviso tipo={avisos[projeto.root]} />}
                    {atual ? (
                      <IconCheck size={14} style={{ flexShrink: 0 }} />
                    ) : posicao <= 9 ? (
                      <Text size="xs" c="dimmed" style={{ flexShrink: 0 }}>{tecla}{posicao}</Text>
                    ) : null}
                  </Group>
                </Combobox.Option>
              );
            })}
          </ScrollArea.Autosize>
          {/* Uma lista só: com duas, o teclado do Mantine navega apenas na última. */}
          <Combobox.Footer>
            {acao("novo", <IconPlus size={15} />, t("Novo projeto"))}
            {projetoAtual && !modoChatAtivo && acao("fixar", fixado ? <IconPinnedFilled size={15} /> : <IconPin size={15} />, fixado ? t("Desafixar projeto") : t("Fixar no topo"))}
            {projetoAtual && !modoChatAtivo && onEditar && projetoAtual.kind !== "google-drive" && acao("editar", <IconSettings size={15} />, t("Propriedades do projeto"))}
            {projetoAtual && !modoChatAtivo && acao("remover", <IconTrash size={15} />, t("Remover da lista"), "red")}
          </Combobox.Footer>
        </Combobox.Options>
      </Combobox.Dropdown>
    </Combobox>
  );
}
