import { useState } from "react";
import {
  Badge,
  Box,
  Button,
  Group,
  Paper,
  Stack,
  TagsInput,
  Text,
} from "@mantine/core";
import { IconRefresh, IconUserCog } from "@tabler/icons-react";
import {
  DEFAULT_PROFILES,
  loadProfiles,
  saveProfiles,
  type ProfileConfig,
  type ProjectFocus,
} from "./project-settings-store";

interface Props {
  availableSkills?: string[];
}

export function ProfilesSettings({ availableSkills = [] }: Props) {
  const [profiles, setProfiles] = useState<ProfileConfig[]>(() => loadProfiles());

  const updateProfile = (
    id: ProjectFocus,
    field: "skills" | "plugins" | "connectors",
    values: string[],
  ) => {
    setProfiles((prev) => {
      const next = prev.map((p) => (p.id === id ? { ...p, [field]: values } : p));
      saveProfiles(next);
      return next;
    });
  };

  const resetDefaults = () => {
    setProfiles(DEFAULT_PROFILES);
    saveProfiles(DEFAULT_PROFILES);
  };

  return (
    <Stack gap="lg" className="settings-section">
      <Group justify="space-between" align="center" wrap="wrap" gap="sm">
        <Box>
          <Text size="sm" fw={600}>
            Profiles ({profiles.length})
          </Text>
          <Text size="xs" c="dimmed">
            Defina o conjunto padrão de skills, plugins e connectors para cada foco de projeto (General, DevOps e Developer).
          </Text>
        </Box>
        <Button
          size="xs"
          variant="default"
          leftSection={<IconRefresh size={14} />}
          onClick={resetDefaults}
        >
          Restaurar padrões
        </Button>
      </Group>

      <Stack gap="md">
        {profiles.map((profile) => (
          <Paper key={profile.id} p="md" radius="md" withBorder>
            <Stack gap="sm">
              <Group justify="space-between" align="center">
                <Group gap="xs">
                  <IconUserCog size={16} />
                  <Text size="sm" fw={650}>
                    {profile.label}
                  </Text>
                  <Badge size="xs" variant="light" color="blue">
                    {profile.id}
                  </Badge>
                </Group>
                <Text size="xs" c="dimmed">
                  {profile.skills.length} skills · {profile.plugins.length} plugins · {profile.connectors.length} connectors
                </Text>
              </Group>

              <Text size="xs" c="dimmed">
                {profile.description}
              </Text>

              <TagsInput
                size="xs"
                label="Skills"
                placeholder="Adicionar skill e pressionar Enter"
                data={availableSkills}
                value={profile.skills}
                onChange={(values) => updateProfile(profile.id, "skills", values)}
              />

              <TagsInput
                size="xs"
                label="Plugins"
                placeholder="Adicionar plugin e pressionar Enter"
                value={profile.plugins}
                onChange={(values) => updateProfile(profile.id, "plugins", values)}
              />

              <TagsInput
                size="xs"
                label="Connectors (MCPs / Integrações)"
                placeholder="Adicionar connector e pressionar Enter"
                value={profile.connectors}
                onChange={(values) => updateProfile(profile.id, "connectors", values)}
              />
            </Stack>
          </Paper>
        ))}
      </Stack>
    </Stack>
  );
}
