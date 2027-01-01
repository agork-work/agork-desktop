import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  Alert,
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
  const [ready, setReady] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const queue = useRef<Promise<void>>(Promise.resolve());
  const revision = useRef(0);

  useEffect(() => {
    let cancelled = false;
    void invoke<ProfileConfig[] | null>("get_work_profiles")
      .then(async (saved) => {
        if (saved === null) {
          await invoke("save_work_profiles", { profiles: loadProfiles(), onlyIfAbsent: true });
          saved = await invoke<ProfileConfig[] | null>("get_work_profiles");
        }
        if (!cancelled && saved) {
          setProfiles(saved);
          setReady(true);
        }
      })
      .catch((failure) => { if (!cancelled) setError(String(failure)); });
    return () => { cancelled = true; };
  }, []);

  const persist = (next: ProfileConfig[]) => {
    const current = ++revision.current;
    setSaving(true);
    setError(null);
    queue.current = queue.current
      .catch(() => {})
      .then(() => invoke<void>("save_work_profiles", { profiles: next }))
      .then(() => {
        saveProfiles(next);
        if (current === revision.current) setSaving(false);
      })
      .catch((failure) => {
        if (current === revision.current) {
          setSaving(false);
          setError(String(failure));
        }
      });
  };

  const updateProfile = (
    id: ProjectFocus,
    field: "skills" | "plugins" | "connectors",
    values: string[],
  ) => {
    const next = profiles.map((p) => (p.id === id ? { ...p, [field]: values } : p));
    setProfiles(next);
    persist(next);
  };

  const resetDefaults = () => {
    setProfiles(DEFAULT_PROFILES);
    persist(DEFAULT_PROFILES);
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
          disabled={!ready}
        >
          Restaurar padrões
        </Button>
      </Group>
      {error && (
        <Alert color="red">
          <Stack gap="xs">
            <Text size="sm">{error}</Text>
            {ready && <Button size="xs" onClick={() => persist(profiles)}>Tentar salvar novamente</Button>}
          </Stack>
        </Alert>
      )}
      {saving && <Text size="xs" c="dimmed">Salvando perfis…</Text>}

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
                disabled={!ready}
                size="xs"
                label="Skills"
                placeholder="Adicionar skill e pressionar Enter"
                data={availableSkills}
                value={profile.skills}
                onChange={(values) => updateProfile(profile.id, "skills", values)}
              />

              <TagsInput
                disabled={!ready}
                size="xs"
                label="Plugins"
                placeholder="Adicionar plugin e pressionar Enter"
                value={profile.plugins}
                onChange={(values) => updateProfile(profile.id, "plugins", values)}
              />

              <TagsInput
                disabled={!ready}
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
