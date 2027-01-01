import { invoke } from "@tauri-apps/api/core";

export interface CloudAccountStatus {
  connected: boolean;
  serverUrl: string;
  accountEmail?: string | null;
  deviceId?: string | null;
}

export interface CloudDeviceCodeStart {
  deviceCode: string;
  userCode: string;
  verificationUri: string;
  expiresIn: number;
  interval: number;
}

export interface CloudSkillsSyncReport {
  updated: string[];
  backedUpConflicts: string[];
}

export interface GatewayProviderConfig {
  providerId: string;
  baseUrl: string;
  supportsStreaming: boolean;
  supportsTools: boolean;
}

export const cloudStatus = () => invoke<CloudAccountStatus>("cloud_status");
export const cloudStartLogin = (serverUrl: string) =>
  invoke<CloudDeviceCodeStart>("cloud_start_login", { serverUrl });
export const cloudPollLogin = (deviceCode: string) =>
  invoke<CloudAccountStatus>("cloud_poll_login", { deviceCode });
export const cloudDisconnect = () => invoke<CloudAccountStatus>("cloud_disconnect");
export const cloudSyncSkills = () => invoke<CloudSkillsSyncReport>("cloud_sync_skills");
export const cloudGatewayProvider = () =>
  invoke<GatewayProviderConfig | null>("cloud_gateway_provider");
