import { useEffect, useMemo, useState } from "react";
import { Alert, Badge, Box, Button, Card, Center, Group, Loader, ScrollArea, SegmentedControl, SimpleGrid, Stack, Text } from "@mantine/core";
import { IconRefresh } from "@tabler/icons-react";
import { listarSkillsPadrao, sincronizarSkillsPadrao, type DefaultSkill } from "../api/defaultSkills";
import { useT, useTextoDoErro } from "./i18n";

const categorias = ["all", "management", "maintenance", "operation"] as const;

/** Página principal dos Módulos: skills padrão do repositório `agork-work/skills`. */
export function DefaultSkillsPanel() {
  const t = useT();
  const textoDoErro = useTextoDoErro();
  const [skills, setSkills] = useState<DefaultSkill[]>([]);
  const [loading, setLoading] = useState(true);
  const [updating, setUpdating] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [category, setCategory] = useState<(typeof categorias)[number]>("all");

  useEffect(() => {
    void listarSkillsPadrao().then(setSkills).catch(() => setSkills([])).finally(() => setLoading(false));
  }, []);

  const update = async () => {
    setUpdating(true);
    setError(null);
    try {
      setSkills(await sincronizarSkillsPadrao(true));
      window.dispatchEvent(new Event("agork:skills-updated"));
    } catch (failure) {
      setError(textoDoErro(failure));
    } finally {
      setUpdating(false);
    }
  };

  const visible = useMemo(() => skills.filter((s) => category === "all" || s.category === category), [skills, category]);

  return (
    <Box style={{ flex: 1, minHeight: 0, display: "flex", flexDirection: "column" }}>
      <Group px="lg" py="sm" justify="space-between" wrap="wrap" style={{ flexShrink: 0 }}>
        <SegmentedControl
          size="xs"
          value={category}
          onChange={(value) => setCategory(value as (typeof categorias)[number])}
          data={categorias.map((value) => ({ value, label: value === "all" ? t("All") : t(`category.${value}`) }))}
        />
        <Button size="xs" variant="light" leftSection={<IconRefresh size={14} />} loading={updating} onClick={() => void update()}>
          {t("Check for updates")}
        </Button>
      </Group>
      {error && <Alert color="red" variant="light" mx="lg" mb="sm">{error}</Alert>}
      <ScrollArea style={{ flex: 1 }} px="lg" pb="lg">
        {loading ? (
          <Center py="xl"><Loader size="sm" /></Center>
        ) : visible.length === 0 ? (
          <Text size="sm" c="dimmed" ta="center" py="xl">{t("No default skills installed yet. Check for updates to download them.")}</Text>
        ) : (
          <SimpleGrid cols={{ base: 1, md: 2, xl: 3 }} spacing="sm">
            {visible.map((skill) => (
              <Card key={skill.folder} withBorder radius="md" p="md">
                <Stack gap={6}>
                  <Group justify="space-between" wrap="nowrap">
                    <Text fw={600} size="sm">/{skill.name}</Text>
                    <Badge size="xs" variant="light">v{skill.version}</Badge>
                  </Group>
                  <Text size="xs" c="dimmed" lineClamp={4}>{skill.description}</Text>
                  <Group gap={6}>
                    <Badge size="xs" variant="outline">{t(`category.${skill.category}`)}</Badge>
                    <Badge size="xs" variant="outline" color="gray">{skill.agent === "any" ? t("Any agent") : skill.agent}</Badge>
                  </Group>
                </Stack>
              </Card>
            ))}
          </SimpleGrid>
        )}
      </ScrollArea>
    </Box>
  );
}
