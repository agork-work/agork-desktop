import { useState } from "react";
import { Alert, Anchor, Avatar, Button, FileButton, Group, Modal, Select, Stack, Stepper, Text, TextInput } from "@mantine/core";
import { IconRobot } from "@tabler/icons-react";
import type { RtkStatus } from "../api/agents";
import type { Profile } from "../api/types";
import type { AppPreferences, AppTheme } from "./SettingsModal";
import { THEME_OPTIONS } from "./SettingsModal";
import { useT, useTextoDoErro } from "./i18n";

interface Props {
  opened: boolean;
  rtkStatus: RtkStatus | null;
  onCheckRtk: () => Promise<RtkStatus>;
  preferences: AppPreferences;
  onPreferencesChange: (preferences: AppPreferences) => void;
  onComplete: (profile: Profile) => Promise<void>;
}

export function InitialSetupWizard({ opened, rtkStatus, onCheckRtk, preferences, onPreferencesChange, onComplete }: Props) {
  const t = useT();
  const textoDoErro = useTextoDoErro();
  const [step, setStep] = useState(0);
  const [profileName, setProfileName] = useState("");
  const [avatar, setAvatar] = useState("");
  const [checkingRtk, setCheckingRtk] = useState(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const checkRtk = async () => {
    setCheckingRtk(true);
    setError(null);
    try {
      await onCheckRtk();
    } catch (cause) {
      setError(textoDoErro(cause));
    } finally {
      setCheckingRtk(false);
    }
  };

  const complete = async () => {
    const name = profileName.trim();
    if (!name) {
      setError(t("Enter your name to finish setup."));
      return;
    }
    setSaving(true);
    setError(null);
    try {
      await onComplete({ name, avatar });
    } catch (cause) {
      setError(textoDoErro(cause));
    } finally {
      setSaving(false);
    }
  };

  return (
    <Modal
      opened={opened}
      onClose={() => {}}
      title={t("Welcome to Agork")}
      centered
      size="lg"
      closeOnEscape={false}
      closeOnClickOutside={false}
      withCloseButton={false}
    >
      <Stack>
        <Text size="sm" c="dimmed">{t("Let's set up a few things before you get started.")}</Text>
        <Stepper active={step} allowNextStepsSelect={false} size="sm">
          <Stepper.Step label={t("RTK")} description={t("Optional command helper")}>
            <Stack mt="md">
              {rtkStatus === null ? (
                <Alert title={t("Checking RTK")}>{t("Checking whether RTK is installed…")}</Alert>
              ) : rtkStatus.installed ? (
                <Alert color="green" title={t("RTK is ready")}>
                  {rtkStatus.version ? `${rtkStatus.version}. ` : ""}{t("RTK is installed and can reduce command output sent to your agents.")}
                </Alert>
              ) : (
                <Alert color="blue" title={t("Use RTK with Agork")}>
                  <Stack gap="xs">
                    <Text size="sm">{t("RTK filters and compresses command output before agents read it, reducing noise and context use. You can install it now or continue without it.")}</Text>
                    <Anchor href="https://github.com/rtk-ai/rtk" target="_blank" rel="noreferrer" size="sm">
                      {t("RTK installation instructions")}
                    </Anchor>
                  </Stack>
                </Alert>
              )}
              {error && <Alert color="red" variant="light">{error}</Alert>}
              <Group justify="space-between">
                <Button variant="default" onClick={() => void checkRtk()} loading={checkingRtk}>
                  {t("Check again")}
                </Button>
                <Button onClick={() => { setError(null); setStep(1); }} disabled={rtkStatus === null || checkingRtk}>
                  {t(rtkStatus?.installed ? "Continue" : "Continue without RTK")}
                </Button>
              </Group>
            </Stack>
          </Stepper.Step>
          <Stepper.Step label={t("Theme")} description={t("Choose your appearance")}>
            <Stack mt="md">
              <Text size="sm" c="dimmed">{t("Choose a theme. You can change it later in Settings.")}</Text>
              <Select
                label={t("Color theme")}
                value={preferences.theme}
                onChange={(value) => value && onPreferencesChange({ ...preferences, theme: value as AppTheme })}
                data={THEME_OPTIONS.map((option) => ({ ...option, label: t(option.label) }))}
                allowDeselect={false}
              />
            </Stack>
          </Stepper.Step>
          <Stepper.Step label={t("Profile")} description={t("Name and avatar")}>
            <Stack mt="md">
              <Group align="center" wrap="nowrap">
                <Avatar size={64} radius="xl" color="blue" src={avatar.startsWith("data:image/") ? avatar : undefined}>
                  {profileName.trim().slice(0, 1).toUpperCase() || <IconRobot size={24} />}
                </Avatar>
                <Stack gap="xs" flex={1}>
                  <TextInput label={t("Name")} value={profileName} onChange={(event) => setProfileName(event.currentTarget.value)} autoFocus />
                  <FileButton
                    accept="image/png,image/jpeg,image/webp,image/gif"
                    onChange={(file) => {
                      if (!file) return;
                      if (!["image/png", "image/jpeg", "image/webp", "image/gif"].includes(file.type)) {
                        setError(t("Choose a PNG, JPEG, WebP, or GIF image for the avatar."));
                        return;
                      }
                      if (file.size > 2 * 1024 * 1024) {
                        setError(t("Avatar images must be 2 MB or smaller."));
                        return;
                      }
                      const reader = new FileReader();
                      reader.onload = () => {
                        if (typeof reader.result === "string") {
                          setAvatar(reader.result);
                          setError(null);
                        } else setError(t("Could not read the avatar image."));
                      };
                      reader.onerror = () => setError(t("Could not read the avatar image."));
                      reader.readAsDataURL(file);
                    }}
                  >
                    {(props) => <Button {...props} variant="light">{t("Choose avatar (optional)")}</Button>}
                  </FileButton>
                </Stack>
              </Group>
              {error && <Alert color="red" variant="light">{error}</Alert>}
            </Stack>
          </Stepper.Step>
        </Stepper>
        {step > 0 && (
          <Group justify="space-between">
            <Button variant="default" onClick={() => { setError(null); setStep((current) => current - 1); }}>{t("Back")}</Button>
            {step === 1 ? (
              <Button onClick={() => { setError(null); setStep(2); }}>{t("Continue")}</Button>
            ) : (
              <Button onClick={() => void complete()} loading={saving}>{t("Finish setup")}</Button>
            )}
          </Group>
        )}
      </Stack>
    </Modal>
  );
}
