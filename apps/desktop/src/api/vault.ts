import { invoke } from "@tauri-apps/api/core";

export type VaultStatus = "uninitialized" | "locked" | "unlocked";
export type EnvironmentSafetyPolicy = "read-only" | "require-approval" | "allow-writes";
export type CloudProvider =
  | "aws"
  | "digitalocean"
  | "linode"
  | "cloudflare"
  | "gcp"
  | "azure"
  | "cloudamqp";
export type CloudAuthMode = "sso" | "credentials";

export interface CloudAccount {
  id: string;
  label: string;
  provider: CloudProvider;
  authMode: CloudAuthMode;
  isDefault: boolean;
  profile: string | null;
  accountId: string | null;
  region: string | null;
  cluster: string | null;
  kubeContext: string | null;
  ssoUrl: string | null;
  secretBindings: Record<string, string>;
}

export interface CloudAuthStatus {
  active: boolean;
  identity: string | null;
  detail: string | null;
  error: string | null;
}

export interface EnvironmentProfile {
  id: string;
  name: string;
  description: string;
  color: string;
  safetyPolicy: EnvironmentSafetyPolicy;
  cloudAccounts: CloudAccount[];
  awsProfile: string | null;
  awsRegion: string | null;
  eksCluster: string | null;
  digitaloceanContext: string | null;
  kubeContext: string | null;
  envVars: Record<string, string>;
  secretBindings: Record<string, string>;
  mcpServerIds: string[];
  verificationCommands: string[];
}

export interface AwsProfileInfo {
  name: string;
  region: string | null;
  ssoAccountId: string | null;
  ssoRoleName: string | null;
  ssoSession: string | null;
  isSso: boolean;
}

export interface AwsSsoStatus {
  profile: string;
  active: boolean;
  account: string | null;
  arn: string | null;
  error: string | null;
}

export interface ProjectEnvironments {
  activeId: string | null;
  environments: EnvironmentProfile[];
}

export const vaultStatus = (projectRoot?: string | null) => invoke<VaultStatus>("vault_status", { projectRoot: projectRoot ?? null });
export const vaultInit = (masterPassword: string, projectRoot?: string | null) =>
  invoke<VaultStatus>("vault_init", { masterPassword, projectRoot: projectRoot ?? null });
export const vaultUnlock = (masterPassword: string, projectRoot?: string | null) =>
  invoke<VaultStatus>("vault_unlock", { masterPassword, projectRoot: projectRoot ?? null });
export const vaultLock = (projectRoot?: string | null) => invoke<VaultStatus>("vault_lock", { projectRoot: projectRoot ?? null });
export const vaultListKeys = (projectRoot?: string | null) => invoke<string[]>("vault_list_keys", { projectRoot: projectRoot ?? null });
export const vaultSetSecret = (key: string, value: string, projectRoot?: string | null) =>
  invoke<string[]>("vault_set_secret", { key, value, projectRoot: projectRoot ?? null });
export const vaultDeleteSecret = (key: string, projectRoot?: string | null) =>
  invoke<string[]>("vault_delete_secret", { key, projectRoot: projectRoot ?? null });

export const getProjectEnvironments = (projectRoot?: string | null) =>
  invoke<ProjectEnvironments>("get_project_environments", {
    projectRoot: projectRoot ?? null,
  });

export const saveProjectEnvironments = (
  config: ProjectEnvironments,
  projectRoot?: string | null,
) =>
  invoke<ProjectEnvironments>("save_project_environments", {
    projectRoot: projectRoot ?? null,
    config,
  });

export const setActiveEnvironment = (
  activeId: string | null,
  projectRoot?: string | null,
) =>
  invoke<ProjectEnvironments>("set_active_environment", {
    projectRoot: projectRoot ?? null,
    activeId,
  });

export const awsListProfiles = () => invoke<AwsProfileInfo[]>("aws_list_profiles");
export const awsSsoStatus = (profile: string) =>
  invoke<AwsSsoStatus>("aws_sso_status", { profile });
export const awsSsoLogin = (profile: string) =>
  invoke<AwsSsoStatus>("aws_sso_login", { profile });
export interface EksDetectResult {
  detectedClusters: string[];
  configuredCluster: string | null;
  kubeContext: string | null;
  kubeconfigPath: string | null;
  message: string;
}

export const awsEksUpdateKubeconfig = (
  envId: string,
  profile: string,
  cluster: string,
  region?: string | null,
) =>
  invoke<string>("aws_eks_update_kubeconfig", {
    envId,
    profile,
    cluster,
    region: region ?? null,
  });
export const awsEksDetectAndConfigure = (
  envId: string,
  profile?: string | null,
  region?: string | null,
  cluster?: string | null,
) =>
  invoke<EksDetectResult>("aws_eks_detect_and_configure", {
    profile: profile ?? null,
    region: region ?? null,
    cluster: cluster ?? null,
    envId,
  });
export const doListContexts = () => invoke<string[]>("do_list_contexts");
export const kubeListContexts = () => invoke<string[]>("kube_list_contexts");
export const cloudSsoStatus = (account: CloudAccount) =>
  invoke<CloudAuthStatus>("cloud_sso_status", { account });
export const cloudSsoLogin = (account: CloudAccount) =>
  invoke<CloudAuthStatus>("cloud_sso_login", { account });
