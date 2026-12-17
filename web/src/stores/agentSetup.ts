import { defineStore } from "pinia";
import { ref } from "vue";

import type { MessageDescriptor } from "@/i18n";
import {
  cancelAgentInstall,
  fetchAgentInstallStatus,
  fetchAgentSetup,
  fetchAgentsSetup,
  openAgentLoginTerminal,
  startAgentInstall,
} from "@/services/agentSetupApi";
import type {
  AgentInstallJob,
  AgentLoginTerminalResponse,
  AgentSetupItem,
  AgentSetupPlatform,
  AgentSetupRequestOptions,
  AgentsSetupResponse,
} from "@/services/agentSetupApi";
import { ApiClientError, describeApiError } from "@/services/api";
import type { AgentRuntime } from "@/services/roomApi";
import { AGENT_RUNTIMES } from "@/services/runtimeRegistry";
import { useRuntimeModelsStore } from "@/stores/runtimeModels";

export const AGENT_INSTALL_POLL_INTERVAL_MS = 600;
const MAX_RETAINED_LOG_LINES = 800;
const MAX_CONSECUTIVE_POLL_ERRORS = 3;

export function isValidAgentProxy(value: string): boolean {
  if (!value) {
    return true;
  }
  if (value.length > 500 || !/^https?:\/\/[^\s@?#\\%/]+\/?$/i.test(value)) {
    return false;
  }
  try {
    const url = new URL(value);
    return Boolean(url.hostname) && url.port !== "0";
  } catch {
    return false;
  }
}

type InstallSucceededListener = (runtime: AgentRuntime) => void;

function createEmptyRevisionMap(): Record<AgentRuntime, number> {
  return {
    codex: 0,
    antigravity: 0,
    grok: 0,
    claude: 0,
  };
}

function trimRetainedLogs(lines: string[]): string[] {
  if (lines.length <= MAX_RETAINED_LOG_LINES) {
    return lines;
  }
  return lines.slice(-MAX_RETAINED_LOG_LINES);
}

function isTerminalPollError(caught: unknown): boolean {
  if (!(caught instanceof ApiClientError)) {
    return false;
  }
  if (caught.kind === "canceled") {
    return true;
  }
  return caught.status === 401 || caught.status === 403 || caught.status === 404;
}

export const useAgentSetupStore = defineStore("agentSetup", () => {
  const platform = ref<AgentSetupPlatform | null>(null);
  const canInstall = ref(false);
  const canOpenLoginTerminal = ref(false);
  const items = ref<Partial<Record<AgentRuntime, AgentSetupItem>>>({});
  const loadingAll = ref(false);
  const loadingByRuntime = ref<Partial<Record<AgentRuntime, boolean>>>({});
  const startingByRuntime = ref<Partial<Record<AgentRuntime, boolean>>>({});
  const cancellingByRuntime = ref<Partial<Record<AgentRuntime, boolean>>>({});
  const openingTerminalByRuntime = ref<Partial<Record<AgentRuntime, boolean>>>({});
  const errorByRuntime = ref<Partial<Record<AgentRuntime, MessageDescriptor | null>>>({});
  const logsByRuntime = ref<Partial<Record<AgentRuntime, string[]>>>({});
  const logCursorByRuntime = ref<Partial<Record<AgentRuntime, number>>>({});
  const activeJobIdByRuntime = ref<Partial<Record<AgentRuntime, string | null>>>({});
  const installCompletedRevision = ref<Record<AgentRuntime, number>>(createEmptyRevisionMap());

  const pollTimers = new Map<AgentRuntime, ReturnType<typeof setTimeout>>();
  const pollInFlight = new Set<AgentRuntime>();
  const pollOptionsByRuntime = new Map<AgentRuntime, AgentSetupRequestOptions>();
  const pollErrorCounts = new Map<AgentRuntime, number>();
  const succeededJobIds = new Map<AgentRuntime, string>();
  const succeededListeners = new Set<InstallSucceededListener>();
  let storeGeneration = 0;

  function notifyInstallSucceeded(
    runtime: AgentRuntime,
    jobId: string,
    options?: AgentSetupRequestOptions,
  ): void {
    if (succeededJobIds.get(runtime) === jobId) {
      return;
    }
    succeededJobIds.set(runtime, jobId);
    useRuntimeModelsStore().invalidate(runtime, options);
    installCompletedRevision.value = {
      ...installCompletedRevision.value,
      [runtime]: installCompletedRevision.value[runtime] + 1,
    };
    for (const listener of succeededListeners) {
      listener(runtime);
    }
  }

  function clearPollTimer(runtime: AgentRuntime): void {
    const timer = pollTimers.get(runtime);
    if (timer !== undefined) {
      clearTimeout(timer);
      pollTimers.delete(runtime);
    }
  }

  function stopPolling(runtime?: AgentRuntime): void {
    if (runtime) {
      clearPollTimer(runtime);
      pollErrorCounts.delete(runtime);
      return;
    }
    for (const key of pollTimers.keys()) {
      clearPollTimer(key);
    }
    pollErrorCounts.clear();
  }

  function mergeJobLogs(
    runtime: AgentRuntime,
    job: AgentInstallJob | null,
    mode: "replace" | "append",
  ): AgentInstallJob | null {
    if (!job) {
      activeJobIdByRuntime.value[runtime] = null;
      logsByRuntime.value[runtime] = [];
      logCursorByRuntime.value[runtime] = 0;
      return null;
    }

    const previousJobId = activeJobIdByRuntime.value[runtime];
    const previousLogs = logsByRuntime.value[runtime] ?? [];
    const previousCursor = logCursorByRuntime.value[runtime] ?? 0;

    let nextLogs: string[];
    let nextCursor = job.logCursor;

    if (previousJobId !== job.jobId) {
      activeJobIdByRuntime.value[runtime] = job.jobId;
      nextLogs = trimRetainedLogs([...job.logs]);
    } else if (mode === "append") {
      if (job.logCursor > previousCursor) {
        const delta = job.logCursor - previousCursor;
        const appended = job.logs.length > delta ? job.logs.slice(-delta) : job.logs;
        nextLogs = trimRetainedLogs([...previousLogs, ...appended]);
      } else {
        nextLogs = previousLogs;
        nextCursor = previousCursor;
      }
    } else if (job.logCursor > previousCursor || previousLogs.length === 0) {
      nextLogs = trimRetainedLogs([...job.logs]);
    } else {
      nextLogs = previousLogs;
      nextCursor = previousCursor;
    }

    logsByRuntime.value[runtime] = nextLogs;
    logCursorByRuntime.value[runtime] = nextCursor;

    return {
      ...job,
      logCursor: nextCursor,
      logs: nextLogs,
    };
  }

  function applyItem(
    item: AgentSetupItem,
    mode: "replace" | "append",
    options?: AgentSetupRequestOptions,
  ): AgentSetupItem {
    const mergedJob = mergeJobLogs(item.runtime, item.installJob, mode);
    const normalized: AgentSetupItem = {
      ...item,
      installJob: mergedJob,
    };
    items.value = {
      ...items.value,
      [item.runtime]: normalized,
    };
    if (mergedJob?.status === "running") {
      schedulePoll(item.runtime, options);
    } else {
      stopPolling(item.runtime);
    }
    return normalized;
  }

  function applyJobOnly(
    runtime: AgentRuntime,
    job: AgentInstallJob | null,
    mode: "replace" | "append",
  ): AgentInstallJob | null {
    const mergedJob = mergeJobLogs(runtime, job, mode);
    const existing = items.value[runtime];
    if (existing) {
      items.value = {
        ...items.value,
        [runtime]: {
          ...existing,
          installJob: mergedJob,
        },
      };
    }
    return mergedJob;
  }

  function schedulePoll(runtime: AgentRuntime, options?: AgentSetupRequestOptions): void {
    clearPollTimer(runtime);
    if (options) {
      pollOptionsByRuntime.set(runtime, { local: Boolean(options.local) });
    }
    const generation = storeGeneration;
    const timer = setTimeout(() => {
      pollTimers.delete(runtime);
      if (generation !== storeGeneration) {
        return;
      }
      void pollOnce(runtime);
    }, AGENT_INSTALL_POLL_INTERVAL_MS);
    pollTimers.set(runtime, timer);
  }

  async function pollOnce(runtime: AgentRuntime): Promise<void> {
    if (pollInFlight.has(runtime)) {
      return;
    }
    const generation = storeGeneration;
    const options = pollOptionsByRuntime.get(runtime);
    const after = logCursorByRuntime.value[runtime] ?? 0;
    pollInFlight.add(runtime);

    try {
      const response = await fetchAgentInstallStatus(runtime, {
        after,
        ...(options?.local ? { local: true } : {}),
      });
      if (generation !== storeGeneration) {
        return;
      }
      pollErrorCounts.delete(runtime);
      errorByRuntime.value[runtime] = null;

      const mergedJob = mergeJobLogs(runtime, response.job, "append");
      if (response.agent) {
        const nextItem: AgentSetupItem = {
          ...response.agent,
          installJob: mergedJob ?? response.agent.installJob,
        };
        items.value = {
          ...items.value,
          [runtime]: nextItem,
        };
      } else {
        const existing = items.value[runtime];
        if (existing) {
          items.value = {
            ...items.value,
            [runtime]: {
              ...existing,
              installJob: mergedJob,
            },
          };
        }
      }

      if (mergedJob?.status === "running") {
        schedulePoll(runtime, options);
        return;
      }

      stopPolling(runtime);
      if (mergedJob && !response.agent) {
        await refreshRuntime(runtime, {
          refresh: true,
          ...(options?.local ? { local: true } : {}),
        });
      }
      if (generation !== storeGeneration) {
        return;
      }
      if (mergedJob?.status === "succeeded") {
        notifyInstallSucceeded(runtime, mergedJob.jobId, options);
      }
    } catch (caught) {
      if (generation !== storeGeneration) {
        return;
      }
      if (isTerminalPollError(caught)) {
        stopPolling(runtime);
        if (!(caught instanceof ApiClientError && caught.kind === "canceled")) {
          errorByRuntime.value[runtime] = describeApiError(
            caught,
            "settings.agentSetup.statusLoadFailed",
          );
        }
        return;
      }
      const nextCount = (pollErrorCounts.get(runtime) ?? 0) + 1;
      pollErrorCounts.set(runtime, nextCount);
      if (nextCount >= MAX_CONSECUTIVE_POLL_ERRORS) {
        stopPolling(runtime);
        errorByRuntime.value[runtime] = describeApiError(
          caught,
          "settings.agentSetup.statusLoadFailed",
        );
      } else {
        schedulePoll(runtime, options);
      }
    } finally {
      pollInFlight.delete(runtime);
    }
  }

  async function loadAll(
    options?: AgentSetupRequestOptions & { refresh?: boolean },
  ): Promise<AgentsSetupResponse | null> {
    const generation = storeGeneration;
    loadingAll.value = true;
    try {
      const response = await fetchAgentsSetup(options);
      if (generation !== storeGeneration) {
        return null;
      }
      platform.value = response.platform;
      canInstall.value = response.canInstall;
      canOpenLoginTerminal.value = response.canOpenLoginTerminal;
      for (const { id } of AGENT_RUNTIMES) {
        const item = response.agents[id];
        if (item) {
          errorByRuntime.value[id] = null;
          applyItem(item, "replace", options);
        }
      }
      return response;
    } catch (caught) {
      if (generation === storeGeneration) {
        const descriptor = describeApiError(caught, "settings.agentSetup.statusLoadFailed");
        for (const { id } of AGENT_RUNTIMES) {
          errorByRuntime.value[id] = descriptor;
        }
      }
      return null;
    } finally {
      if (generation === storeGeneration) {
        loadingAll.value = false;
      }
    }
  }

  async function refreshRuntime(
    runtime: AgentRuntime,
    options?: AgentSetupRequestOptions & { refresh?: boolean },
  ): Promise<AgentSetupItem | null> {
    const generation = storeGeneration;
    loadingByRuntime.value[runtime] = true;
    errorByRuntime.value[runtime] = null;
    try {
      const response = await fetchAgentSetup(runtime, options);
      if (generation !== storeGeneration) {
        return null;
      }
      platform.value = response.platform;
      canInstall.value = response.canInstall;
      canOpenLoginTerminal.value = response.canOpenLoginTerminal;
      return applyItem(response.agent, "replace", options);
    } catch (caught) {
      if (generation === storeGeneration) {
        errorByRuntime.value[runtime] = describeApiError(
          caught,
          "settings.agentSetup.statusLoadFailed",
        );
      }
      return null;
    } finally {
      if (generation === storeGeneration) {
        loadingByRuntime.value[runtime] = false;
      }
    }
  }

  async function startInstall(
    runtime: AgentRuntime,
    options?: AgentSetupRequestOptions,
  ): Promise<AgentInstallJob | null> {
    if (startingByRuntime.value[runtime]) {
      return null;
    }
    const generation = storeGeneration;
    startingByRuntime.value[runtime] = true;
    errorByRuntime.value[runtime] = null;
    try {
      const response = await startAgentInstall(runtime, options);
      if (generation !== storeGeneration) {
        return null;
      }
      const mergedJob = applyJobOnly(runtime, response.job, "replace");
      if (mergedJob?.status === "running") {
        schedulePoll(runtime, options);
      } else if (mergedJob) {
        stopPolling(runtime);
        await refreshRuntime(runtime, {
          refresh: true,
          ...(options?.local ? { local: true } : {}),
        });
        if (generation === storeGeneration && mergedJob.status === "succeeded") {
          notifyInstallSucceeded(runtime, mergedJob.jobId, options);
        }
      }
      return mergedJob;
    } catch (caught) {
      if (
        generation === storeGeneration &&
        caught instanceof ApiClientError &&
        caught.code === "agent_install_in_progress"
      ) {
        pollOptionsByRuntime.set(runtime, { local: Boolean(options?.local) });
        void pollOnce(runtime);
      }
      throw caught;
    } finally {
      if (generation === storeGeneration) {
        startingByRuntime.value[runtime] = false;
      }
    }
  }

  async function cancelInstall(
    runtime: AgentRuntime,
    options?: AgentSetupRequestOptions,
  ): Promise<AgentInstallJob | null> {
    if (cancellingByRuntime.value[runtime]) {
      return null;
    }
    const generation = storeGeneration;
    cancellingByRuntime.value[runtime] = true;
    errorByRuntime.value[runtime] = null;
    try {
      const response = await cancelAgentInstall(runtime, options);
      if (generation !== storeGeneration) {
        return null;
      }
      const mergedJob = applyJobOnly(runtime, response.job, "replace");
      if (mergedJob?.status === "running") {
        schedulePoll(runtime, options);
      } else {
        stopPolling(runtime);
        await refreshRuntime(runtime, {
          refresh: true,
          ...(options?.local ? { local: true } : {}),
        });
      }
      return mergedJob;
    } finally {
      if (generation === storeGeneration) {
        cancellingByRuntime.value[runtime] = false;
      }
    }
  }

  async function openLoginTerminal(
    runtime: AgentRuntime,
    options?: AgentSetupRequestOptions,
  ): Promise<AgentLoginTerminalResponse> {
    const generation = storeGeneration;
    openingTerminalByRuntime.value[runtime] = true;
    try {
      return await openAgentLoginTerminal(runtime, options);
    } finally {
      if (generation === storeGeneration) {
        openingTerminalByRuntime.value[runtime] = false;
      }
    }
  }

  function getLogs(runtime: AgentRuntime): readonly string[] {
    return logsByRuntime.value[runtime] ?? [];
  }

  function onInstallSucceeded(listener: InstallSucceededListener): () => void {
    succeededListeners.add(listener);
    return () => {
      succeededListeners.delete(listener);
    };
  }

  function reset(): void {
    storeGeneration += 1;
    stopPolling();
    pollInFlight.clear();
    pollOptionsByRuntime.clear();
    succeededJobIds.clear();
    succeededListeners.clear();
    platform.value = null;
    canInstall.value = false;
    canOpenLoginTerminal.value = false;
    items.value = {};
    loadingAll.value = false;
    loadingByRuntime.value = {};
    startingByRuntime.value = {};
    cancellingByRuntime.value = {};
    openingTerminalByRuntime.value = {};
    errorByRuntime.value = {};
    logsByRuntime.value = {};
    logCursorByRuntime.value = {};
    activeJobIdByRuntime.value = {};
    installCompletedRevision.value = createEmptyRevisionMap();
  }

  return {
    platform,
    canInstall,
    canOpenLoginTerminal,
    items,
    loadingAll,
    loadingByRuntime,
    startingByRuntime,
    cancellingByRuntime,
    openingTerminalByRuntime,
    errorByRuntime,
    logsByRuntime,
    logCursorByRuntime,
    installCompletedRevision,
    loadAll,
    refreshRuntime,
    startInstall,
    cancelInstall,
    openLoginTerminal,
    getLogs,
    onInstallSucceeded,
    stopPolling,
    reset,
  };
});
