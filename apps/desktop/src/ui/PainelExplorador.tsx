import { useEffect, useState } from "react";
import { Alert, Breadcrumbs, Anchor, NavLink, ScrollArea, Stack, Text } from "@mantine/core";
import { IconFile, IconFolder } from "@tabler/icons-react";
import { listarDiretorio } from "../api/project";
import { useT, useTextoDoErro } from "./i18n";
import type { FileEntry } from "../api/types";

interface Props {
  projetoAberto: boolean;
  onAbrirArquivo: (caminho: string) => void;
}

// Navegador de arquivos do projeto. Clicar em um arquivo o abre no painel de documento.
export function PainelExplorador({ projetoAberto, onAbrirArquivo }: Props) {
  const t = useT();
  const textoDoErro = useTextoDoErro();
  const [pasta, setPasta] = useState("");
  const [itens, setItens] = useState<FileEntry[]>([]);
  const [erro, setErro] = useState<string | null>(null);

  useEffect(() => {
    setPasta("");
  }, [projetoAberto]);

  useEffect(() => {
    if (!projetoAberto) return setItens([]);
    listarDiretorio(pasta)
      .then((lista) => {
        setItens(lista);
        setErro(null);
      })
      .catch((e) => setErro(textoDoErro(e)));
  }, [pasta, projetoAberto]);

  const partes = pasta ? pasta.split("/") : [];

  if (!projetoAberto) {
    return <Text p="md" size="sm" c="dimmed">{t("Abra um projeto para ver os arquivos.")}</Text>;
  }

  return (
    <Stack gap="xs" p="sm" h="100%">
      <Breadcrumbs>
        <Anchor size="sm" onClick={() => setPasta("")}>{t("raiz")}</Anchor>
        {partes.map((parte, indice) => (
          <Anchor key={indice} size="sm" onClick={() => setPasta(partes.slice(0, indice + 1).join("/"))}>
            {parte}
          </Anchor>
        ))}
      </Breadcrumbs>
      {erro && <Alert color="red" variant="light">{erro}</Alert>}
      <ScrollArea flex={1} mih={0}>
        {itens.map((item) => (
          <NavLink
            key={item.path}
            label={item.name}
            leftSection={item.isDir ? <IconFolder size={16} /> : <IconFile size={16} />}
            onClick={() => (item.isDir ? setPasta(item.path) : onAbrirArquivo(item.path))}
          />
        ))}
      </ScrollArea>
    </Stack>
  );
}
