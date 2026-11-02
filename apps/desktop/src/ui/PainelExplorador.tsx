import { useEffect, useState, type MouseEvent } from "react";
import { ActionIcon, Alert, Anchor, Breadcrumbs, Box, Button, Group, Modal, NavLink, ScrollArea, Stack, Text, TextInput } from "@mantine/core";
import { IconClipboard, IconCopy, IconCut, IconFile, IconFolder, IconPlus, IconTrash, IconX } from "@tabler/icons-react";
import { criarArquivoProjeto, excluirItemProjeto, listarDiretorio, transferirItemProjeto } from "../api/project";
import { useT, useTextoDoErro } from "./i18n";
import type { FileEntry } from "../api/types";

interface Props {
  projetoAberto: boolean;
  onAbrirArquivo: (caminho: string) => void;
}

interface ContextMenuState {
  x: number;
  y: number;
  path: string | null;
  isDir: boolean;
}

interface ClipboardItem {
  path: string;
  cut: boolean;
}

function pastaPai(path: string): string {
  const indice = path.lastIndexOf("/");
  return indice < 0 ? "" : path.slice(0, indice);
}

// Navegador de arquivos do projeto. Clicar abre; o botão direito oferece operações de arquivo.
export function PainelExplorador({ projetoAberto, onAbrirArquivo }: Props) {
  const t = useT();
  const textoDoErro = useTextoDoErro();
  const [pasta, setPasta] = useState("");
  const [itens, setItens] = useState<FileEntry[]>([]);
  const [erro, setErro] = useState<string | null>(null);
  const [contexto, setContexto] = useState<ContextMenuState | null>(null);
  const [areaTransferencia, setAreaTransferencia] = useState<ClipboardItem | null>(null);
  const [criarNaPasta, setCriarNaPasta] = useState<string | null>(null);
  const [nomeNovoArquivo, setNomeNovoArquivo] = useState("");
  const [excluirCaminho, setExcluirCaminho] = useState<string | null>(null);
  const [versaoLista, setVersaoLista] = useState(0);

  useEffect(() => {
    setPasta("");
    setAreaTransferencia(null);
    setContexto(null);
  }, [projetoAberto]);

  useEffect(() => {
    if (!projetoAberto) return setItens([]);
    listarDiretorio(pasta)
      .then((lista) => {
        setItens(lista);
        setErro(null);
      })
      .catch((e) => setErro(textoDoErro(e)));
  }, [pasta, projetoAberto, versaoLista]);

  const partes = pasta ? pasta.split("/") : [];
  const destinoColar = contexto?.path
    ? contexto.isDir ? contexto.path : pastaPai(contexto.path)
    : pasta;

  const abrirMenuContextual = (event: MouseEvent<HTMLElement>, path: string | null, isDir = false) => {
    event.preventDefault();
    event.stopPropagation();
    setContexto({
      x: Math.max(8, Math.min(event.clientX, window.innerWidth - 220)),
      y: Math.max(8, Math.min(event.clientY, window.innerHeight - 270)),
      path,
      isDir,
    });
  };

  const atualizarLista = () => setVersaoLista((atual) => atual + 1);

  const iniciarCriacao = () => {
    setCriarNaPasta(destinoColar);
    setNomeNovoArquivo("");
    setContexto(null);
  };

  const criarArquivo = async () => {
    if (criarNaPasta === null) return;
    try {
      const path = await criarArquivoProjeto(criarNaPasta, nomeNovoArquivo);
      setCriarNaPasta(null);
      setNomeNovoArquivo("");
      setPasta(criarNaPasta);
      atualizarLista();
      onAbrirArquivo(path);
      setErro(null);
    } catch (e) {
      setErro(textoDoErro(e));
    }
  };

  const excluir = async () => {
    if (!excluirCaminho) return;
    try {
      await excluirItemProjeto(excluirCaminho);
      setExcluirCaminho(null);
      atualizarLista();
      setErro(null);
    } catch (e) {
      setErro(textoDoErro(e));
    }
  };

  const colar = async () => {
    if (!areaTransferencia || !contexto) return;
    try {
      await transferirItemProjeto(areaTransferencia.path, destinoColar, areaTransferencia.cut);
      if (areaTransferencia.cut) setAreaTransferencia(null);
      setContexto(null);
      atualizarLista();
      setErro(null);
    } catch (e) {
      setErro(textoDoErro(e));
      setContexto(null);
    }
  };

  if (!projetoAberto) {
    return <Text p="md" size="sm" c="dimmed">{t("Abra um projeto para ver os arquivos.")}</Text>;
  }

  return (
    <Stack gap="xs" p="sm" h="100%" onContextMenu={(event) => abrirMenuContextual(event, null)}>
      <Breadcrumbs>
        <Anchor size="sm" onClick={() => setPasta("")}>{t("raiz")}</Anchor>
        {partes.map((parte, indice) => (
          <Anchor key={indice} size="sm" onClick={() => setPasta(partes.slice(0, indice + 1).join("/"))}>
            {parte}
          </Anchor>
        ))}
      </Breadcrumbs>
      {erro && <Alert color="red" variant="light" withCloseButton onClose={() => setErro(null)}>{erro}</Alert>}
      <ScrollArea flex={1} mih={0} onContextMenu={(event) => abrirMenuContextual(event, null)}>
        {itens.map((item) => (
          <NavLink
            key={item.path}
            label={item.name}
            leftSection={item.isDir ? <IconFolder size={16} /> : <IconFile size={16} />}
            onClick={() => (item.isDir ? setPasta(item.path) : onAbrirArquivo(item.path))}
            onContextMenu={(event) => abrirMenuContextual(event, item.path, item.isDir)}
          />
        ))}
      </ScrollArea>

      {contexto && (
        <>
          <Box style={{ position: "fixed", inset: 0, zIndex: 300 }} onClick={() => setContexto(null)} />
          <Stack
            gap={2}
            p={6}
            role="menu"
            aria-label={t("File actions")}
            onClick={(event) => event.stopPropagation()}
            style={{ position: "fixed", left: contexto.x, top: contexto.y, width: 210, zIndex: 301, background: "var(--mantine-color-body)", border: "1px solid var(--mantine-color-default-border)", borderRadius: "var(--mantine-radius-md)", boxShadow: "var(--mantine-shadow-md)" }}
          >
            {contexto.path && <>
              <Button variant="subtle" color="gray" justify="flex-start" size="compact-sm" leftSection={<IconCopy size={16} />} onClick={() => { setAreaTransferencia({ path: contexto.path!, cut: false }); setContexto(null); }}>{t("Copy")}</Button>
              <Button variant="subtle" color="gray" justify="flex-start" size="compact-sm" leftSection={<IconCut size={16} />} onClick={() => { setAreaTransferencia({ path: contexto.path!, cut: true }); setContexto(null); }}>{t("Cut")}</Button>
              <Button variant="subtle" color="red" justify="flex-start" size="compact-sm" leftSection={<IconTrash size={16} />} onClick={() => { setExcluirCaminho(contexto.path); setContexto(null); }}>{t("Delete")}</Button>
            </>}
            <Button variant="subtle" color="gray" justify="flex-start" size="compact-sm" leftSection={<IconPlus size={16} />} onClick={iniciarCriacao}>{t("Create new file")}</Button>
            <Button variant="subtle" color="gray" justify="flex-start" size="compact-sm" leftSection={<IconClipboard size={16} />} disabled={!areaTransferencia} onClick={() => void colar()}>{t("Paste")}</Button>
          </Stack>
        </>
      )}

      <Modal opened={criarNaPasta !== null} onClose={() => setCriarNaPasta(null)} title={t("Create new file")} centered>
        <Stack>
          <TextInput autoFocus label={t("File name")} value={nomeNovoArquivo} onChange={(event) => setNomeNovoArquivo(event.currentTarget.value)} onKeyDown={(event) => { if (event.key === "Enter") void criarArquivo(); }} />
          <Group justify="flex-end">
            <Button variant="default" onClick={() => setCriarNaPasta(null)}>{t("Cancel")}</Button>
            <Button onClick={() => void criarArquivo()} disabled={!nomeNovoArquivo.trim()}>{t("Create")}</Button>
          </Group>
        </Stack>
      </Modal>

      <Modal opened={excluirCaminho !== null} onClose={() => setExcluirCaminho(null)} title={t("Delete item?")} centered>
        <Stack>
          <Text size="sm">{t("This removes the file or folder from the project and cannot be undone.")}</Text>
          <Group justify="flex-end">
            <Button variant="default" onClick={() => setExcluirCaminho(null)}>{t("Cancel")}</Button>
            <Button color="red" onClick={() => void excluir()}>{t("Delete")}</Button>
          </Group>
        </Stack>
      </Modal>
      {areaTransferencia && <Group gap={6}><Text size="xs" c="dimmed">{areaTransferencia.cut ? t("Cut") : t("Copied")}: {areaTransferencia.path}</Text><ActionIcon size="xs" variant="subtle" aria-label={t("Clear file selection")} onClick={() => setAreaTransferencia(null)}><IconX size={12} /></ActionIcon></Group>}
    </Stack>
  );
}
