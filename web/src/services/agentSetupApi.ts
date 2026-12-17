import { HTTP_TIMEOUT_MS, apiClient } from "@/services/api";
import type { AgentRuntime } from "@/services/roomApi";

export type AgentSetupPlatform = "windows" | "macos" | "linux";
export type AgentInstallStatus = "installed" | "missing" | "invalid_path";
export type AgentInstallJobStatus = "running" | "succeeded" | "failed" | "cancelled";

export type AgentSetupPrerequisite = {
  id: string;
  satisfied: boolean;
  required: boolean;
  docsUrl: string;
};

export type AgentSetupRecommendedCommand = {
  id: string;
  shell: string;
  command: string;
  sourceDomain: string;
  targetDir: string;
  requiresNode: boolean;
};

export type AgentSetupAlternativeCommand = {
  id: string;
  command: string;
  requiresNode: boolean;
};

export type AgentSetupGuide = {
  docsUrl: string;
  recommended: AgentSetupRecommendedCommand;
  alternatives: AgentSetupAlternativeCommand[];
  loginCommand: string;
  verifyCommand: string;
};

export type AgentInstallJob = {
  jobId: string;
  runtime: AgentRuntime;
  status: AgentInstallJobStatus;
  usingProxy: boolean;
  startedAt: string;
  finishedAt: string | null;
  exitCode: number | null;
  errorCode: string | null;
  errorMessage: string | null;
  logCursor: number;
  logs: string[];
  logsTruncated: boolean;
  pluginSyncTriggered: boolean;
};

export type AgentSetupItem = {
  runtime: AgentRuntime;
  status: AgentInstallStatus;
  configuredPath: string;
  resolvedPath: string | null;
  detectedDefaultPath: string | null;
  version: string | null;
  httpsProxy: string | null;
  prerequisites: AgentSetupPrerequisite[];
  guide: AgentSetupGuide;
  installJob: AgentInstallJob | null;
};

export type AgentsSetupResponse = {
  platform: AgentSetupPlatform;
  canInstall: boolean;
  canOpenLoginTerminal: boolean;
  agents: Record<AgentRuntime, AgentSetupItem>;
};

export type AgentSetupResponse = {
  platform: AgentSetupPlatform;
  canInstall: boolean;
  canOpenLoginTerminal: boolean;
  agent: AgentSetupItem;
};

export type AgentInstallJobResponse = {
  job: AgentInstallJob | null;
};

export type AgentInstallStatusResponse = {
  job: AgentInstallJob | null;
  agent: AgentSetupItem | null;
};

export type AgentLoginTerminalResponse = {
  launched: boolean;
  command: string;
};

export type AgentSetupRequestOptions = {
  local?: boolean;
};

function runtimePath(runtime: AgentRuntime): string {
  return `/api/preferences/agents/${encodeURIComponent(runtime)}`;
}

export async function fetchAgentsSetup(
  options?: AgentSetupRequestOptions & { refresh?: boolean },
): Promise<AgentsSetupResponse> {
  const { data } = await apiClient.get<AgentsSetupResponse>("/api/preferences/agents/setup", {
    timeout: HTTP_TIMEOUT_MS.runtime,
    ...(options?.refresh !== undefined ? { params: { refresh: options.refresh } } : {}),
    ...(options?.local ? { local: true } : {}),
  });
  return data;
}

export async function fetchAgentSetup(
  runtime: AgentRuntime,
  options?: AgentSetupRequestOptions & { refresh?: boolean },
): Promise<AgentSetupResponse> {
  const { data } = await apiClient.get<AgentSetupResponse>(`${runtimePath(runtime)}/setup`, {
    ...(options?.refresh !== undefined ? { params: { refresh: options.refresh } } : {}),
    ...(options?.local ? { local: true } : {}),
  });
  return data;
}

export async function startAgentInstall(
  runtime: AgentRuntime,
  options?: AgentSetupRequestOptions,
): Promise<AgentInstallJobResponse> {
  const { data } = await apiClient.post<AgentInstallJobResponse>(
    `${runtimePath(runtime)}/install`,
    { confirmed: true },
    options?.local ? { local: true } : undefined,
  );
  return data;
}

export async function fetchAgentInstallStatus(
  runtime: AgentRuntime,
  options?: AgentSetupRequestOptions & { after?: number },
): Promise<AgentInstallStatusResponse> {
  const { data } = await apiClient.get<AgentInstallStatusResponse>(
    `${runtimePath(runtime)}/install`,
    {
      ...(options?.after !== undefined ? { params: { after: options.after } } : {}),
      ...(options?.local ? { local: true } : {}),
    },
  );
  return data;
}

export async function cancelAgentInstall(
  runtime: AgentRuntime,
  options?: AgentSetupRequestOptions,
): Promise<AgentInstallJobResponse> {
  const { data } = await apiClient.post<AgentInstallJobResponse>(
    `${runtimePath(runtime)}/install/cancel`,
    undefined,
    options?.local ? { local: true } : undefined,
  );
  return data;
}

export async function openAgentLoginTerminal(
  runtime: AgentRuntime,
  options?: AgentSetupRequestOptions,
): Promise<AgentLoginTerminalResponse> {
  const { data } = await apiClient.post<AgentLoginTerminalResponse>(
    `${runtimePath(runtime)}/login-terminal`,
    undefined,
    options?.local ? { local: true } : undefined,
  );
  return data;
}
