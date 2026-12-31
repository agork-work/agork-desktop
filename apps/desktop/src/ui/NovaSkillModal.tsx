import { useState, type ChangeEvent } from "react";
import { Alert, Button, Divider, Group, Modal, SegmentedControl, Stack, Text, Textarea, TextInput } from "@mantine/core";
import { IconFileImport } from "@tabler/icons-react";
import { criarSkillDraft, importarSkillConteudo, instalarSkillsDoRepositorio } from "../api/skills";
import { useT, useTextoDoErro } from "./i18n";
import type { SkillSelection } from "./SkillEditorWorkspace";

interface Props {
  opened: boolean;
  onClose: () => void;
  onCreated: (skill: SkillSelection) => void;
}

type ModoCriacao = "new" | "repo" | "paste";

/** Modal para criar ou importar uma skill diretamente a partir do botão + New. */
export function NovaSkillModal({ opened, onClose, onCreated }: Props) {
  const t = useT();
  const textoDoErro = useTextoDoErro();
  const [modo, setModo] = useState<ModoCriacao>("new");
  const [nome, setNome] = useState("");
  const [repoUrl, setRepoUrl] = useState("");
  const [conteudo, setConteudo] = useState("");
  const [busy, setBusy] = useState(false);
  const [erro, setErro] = useState<string | null>(null);

  const resetar = () => {
    setNome("");
    setRepoUrl("");
    setConteudo("");
    setErro(null);
    setBusy(false);
  };

  const fechar = () => {
    if (busy) return;
    resetar();
    onClose();
  };

  const selecionarArquivo = async (event: ChangeEvent<HTMLInputElement>) => {
    const file = event.currentTarget.files?.[0];
    event.currentTarget.value = "";
    if (!file) return;
    setConteudo(await file.text());
    setErro(null);
  };

  const confirmar = async () => {
    setErro(null);
    setBusy(true);
    try {
      if (modo === "new") {
        const limpo = nome.trim().replace(/^\//, "");
        if (!limpo) return;
        const path = await criarSkillDraft(limpo);
        window.dispatchEvent(new Event("agork:skills-updated"));
        resetar();
        onClose();
        onCreated({ path, name: limpo });
        return;
      }
      if (modo === "repo") {
        const url = repoUrl.trim();
        if (!url) return;
        const instaladas = await instalarSkillsDoRepositorio(url);
        if (instaladas.length === 0) {
          throw new Error(t("Nenhuma skill foi encontrada nesse repositório."));
        }
        window.dispatchEvent(new Event("agork:skills-updated"));
        resetar();
        onClose();
        onCreated({ path: instaladas[0].path, name: instaladas[0].name });
        return;
      }
      const texto = conteudo.trim();
      if (!texto) return;
      const criada = await importarSkillConteudo(texto);
      window.dispatchEvent(new Event("agork:skills-updated"));
      resetar();
      onClose();
      onCreated({ path: criada.path, name: criada.name });
    } catch (failure) {
      setErro(textoDoErro(failure));
    } finally {
      setBusy(false);
    }
  };

  const podeEnviar =
    (modo === "new" && nome.trim().length > 0) ||
    (modo === "repo" && repoUrl.trim().length > 0) ||
    (modo === "paste" && conteudo.trim().length > 0);

  return (
    <Modal opened={opened} onClose={fechar} title={t("Nova skill")} centered size="lg">
      <Stack gap="md">
        <SegmentedControl
          fullWidth
          value={modo}
          onChange={(valor) => {
            setModo(valor as ModoCriacao);
            setErro(null);
          }}
          data={[
            { label: t("Criar nova"), value: "new" },
            { label: t("Importar repositório"), value: "repo" },
            { label: t("Colar ou importar .md"), value: "paste" },
          ]}
        />

        {erro && (
          <Alert color="red" variant="light" withCloseButton onClose={() => setErro(null)}>
            {erro}
          </Alert>
        )}

        {modo === "new" && (
          <Stack gap={6}>
            <TextInput
              label={t("Nome da skill")}
              placeholder="minha-skill"
              value={nome}
              onChange={(event) => setNome(event.currentTarget.value)}
              onKeyDown={(event) => {
                if (event.key === "Enter" && podeEnviar) void confirmar();
              }}
              data-autofocus
            />
            <Text size="xs" c="dimmed">
              {t("Cria um rascunho de SKILL.md e abre direto no editor.")}
            </Text>
          </Stack>
        )}

        {modo === "repo" && (
          <Stack gap={6}>
            <TextInput
              label={t("Repositório GitHub")}
              placeholder="https://github.com/owner/repo"
              value={repoUrl}
              onChange={(event) => setRepoUrl(event.currentTarget.value)}
              onKeyDown={(event) => {
                if (event.key === "Enter" && podeEnviar) void confirmar();
              }}
              data-autofocus
            />
            <Text size="xs" c="dimmed">
              {t("Importa as skills encontradas no repositório informado.")}
            </Text>
          </Stack>
        )}

        {modo === "paste" && (
          <Stack gap="xs">
            <Group justify="space-between" align="center">
              <Text size="sm" fw={500}>{t("Conteúdo do SKILL.md")}</Text>
              <Button
                size="compact-xs"
                variant="default"
                leftSection={<IconFileImport size={14} />}
                onClick={() => document.getElementById("nova-skill-file-input")?.click()}
                disabled={busy}
              >
                {t("From file")}
              </Button>
              <input
                id="nova-skill-file-input"
                type="file"
                accept=".md,text/markdown"
                hidden
                onChange={(event) => void selecionarArquivo(event)}
              />
            </Group>
            <Textarea
              placeholder={t("---\nname: minha-skill\ndescription: ...\n---\n\n# Instruções")}
              minRows={8}
              maxRows={14}
              autosize
              value={conteudo}
              onChange={(event) => setConteudo(event.currentTarget.value)}
              styles={{
                input: {
                  fontFamily: "var(--agork-terminal-font)",
                  fontSize: 13,
                  lineHeight: 1.55,
                },
              }}
              data-autofocus
            />
          </Stack>
        )}

        <Divider />

        <Group justify="flex-end">
          <Button variant="default" onClick={fechar} disabled={busy}>
            {t("Cancelar")}
          </Button>
          <Button onClick={() => void confirmar()} loading={busy} disabled={!podeEnviar}>
            {modo === "new" ? t("Criar") : t("Importar")}
          </Button>
        </Group>
      </Stack>
    </Modal>
  );
}
