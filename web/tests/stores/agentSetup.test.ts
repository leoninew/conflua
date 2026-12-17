import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  cancelAgentInstall,
  fetchAgentInstallStatus,
  fetchAgentSetup,
  fetchAgentsSetup,
  openAgentLoginTerminal,
  startAgentInstall,
} from "@/services/agentSetupApi";
import type * as agentSetupApi from "@/services/agentSetupApi";
import type { AgentInstallJob, AgentSetupItem } from "@/services/agentSetupApi";
import { ApiClientError } from "@/services/api";
import { resetRemoteContextForTest } from "@/services/remoteContext";
import { AGENT_INSTALL_POLL_INTERVAL_MS, useAgentSetupStore } from "@/stores/agentSetup";
import { useRuntimeModelsStore } from "@/stores/runtimeModels";

vi.mock("@/services/agentSetupApi", async (importOriginal) => ({
  ...(await importOriginal<typeof agentSetupApi>()),
  fetchAgentsSetup: vi.fn(),
  fetchAgentSetup: vi.fn(),
  startAgentInstall: vi.fn(),
  fetchAgentInstallStatus: vi.fn(),
  cancelAgentInstall: vi.fn(),
  openAgentLoginTerminal: vi.fn(),
}));

function makeItem(
  runtime: AgentSetupItem["runtime"],
  overrides: Partial<AgentSetupItem> = {},
): AgentSetupItem {
  return {
    runtime,
    status: "missing",
    configuredPath: runtime === "antigravity" ? "agy" : runtime,
    resolvedPath: null,
    detectedDefaultPath: null,
    version: null,
    httpsProxy: null,
    prerequisites: [],
    guide: {
      docsUrl: `https://example.com/${runtime}`,
      recommended: {
        id: "native",
        shell: "powershell",
        command: `irm https://example.com/${runtime}/install.ps1 | iex`,
        sourceDomain: "example.com",
        targetDir: "%USERPROFILE%\\.local\\bin",
        requiresNode: false,
      },
      alternatives: [],
      loginCommand: `${runtime} login`,
      verifyCommand: `${runtime} --version`,
    },
    installJob: null,
    ...overrides,
  };
}

function makeJob(overrides: Partial<AgentInstallJob> = {}): AgentInstallJob {
  return {
    jobId: "job_1",
    runtime: "codex",
    status: "running",
    usingProxy: false,
    startedAt: "2026-12-17T01:00:00Z",
    finishedAt: null,
    exitCode: null,
    errorCode: null,
    errorMessage: null,
    logCursor: 1,
    logs: ["line 1"],
    logsTruncated: false,
    pluginSyncTriggered: false,
    ...overrides,
  };
}

describe("useAgentSetupStore", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    resetRemoteContextForTest();
    setActivePinia(createPinia());
  });

  afterEach(() => {
    useAgentSetupStore().reset();
    resetRemoteContextForTest();
    vi.useRealTimers();
    vi.resetAllMocks();
  });

  it("starts install, polls incrementally with after cursor, appends logs, invalidates models, and notifies on success", async () => {
    const store = useAgentSetupStore();
    const runtimeModels = useRuntimeModelsStore();
    const invalidateSpy = vi.spyOn(runtimeModels, "invalidate");
    const onSucceeded = vi.fn();
    store.onInstallSucceeded(onSucceeded);

    vi.mocked(fetchAgentSetup).mockResolvedValueOnce({
      platform: "windows",
      canInstall: true,
      canOpenLoginTerminal: true,
      agent: makeItem("codex", { status: "missing" }),
    });
    await store.refreshRuntime("codex", { local: true });
    expect(store.platform).toBe("windows");
    expect(store.canInstall).toBe(true);
    expect(store.items.codex?.status).toBe("missing");

    vi.mocked(startAgentInstall).mockResolvedValueOnce({
      job: makeJob({ jobId: "job_42", logCursor: 1, logs: ["==> Downloading"] }),
    });
    vi.mocked(fetchAgentInstallStatus)
      .mockResolvedValueOnce({
        job: makeJob({
          jobId: "job_42",
          status: "running",
          logCursor: 3,
          logs: ["==> Extracting", "==> Installing"],
        }),
        agent: null,
      })
      .mockResolvedValueOnce({
        job: makeJob({
          jobId: "job_42",
          status: "succeeded",
          finishedAt: "2026-12-17T01:00:10Z",
          exitCode: 0,
          logCursor: 4,
          logs: ["==> Done"],
          pluginSyncTriggered: true,
        }),
        agent: makeItem("codex", {
          status: "installed",
          resolvedPath: "C:\\Users\\demo\\.codex\\bin\\codex.exe",
          version: "0.118.0",
        }),
      });

    await store.startInstall("codex", { local: true });
    expect(startAgentInstall).toHaveBeenCalledWith("codex", { local: true });
    expect(store.getLogs("codex")).toEqual(["==> Downloading"]);
    expect(store.items.codex?.installJob?.status).toBe("running");

    await vi.advanceTimersByTimeAsync(AGENT_INSTALL_POLL_INTERVAL_MS);
    expect(fetchAgentInstallStatus).toHaveBeenNthCalledWith(1, "codex", {
      after: 1,
      local: true,
    });
    expect(store.getLogs("codex")).toEqual(["==> Downloading", "==> Extracting", "==> Installing"]);

    await vi.advanceTimersByTimeAsync(AGENT_INSTALL_POLL_INTERVAL_MS);
    expect(fetchAgentInstallStatus).toHaveBeenNthCalledWith(2, "codex", {
      after: 3,
      local: true,
    });
    expect(store.getLogs("codex")).toEqual([
      "==> Downloading",
      "==> Extracting",
      "==> Installing",
      "==> Done",
    ]);
    expect(store.items.codex?.status).toBe("installed");
    expect(store.items.codex?.version).toBe("0.118.0");
    expect(store.items.codex?.installJob?.status).toBe("succeeded");
    expect(invalidateSpy).toHaveBeenCalledWith("codex", { local: true });
    expect(onSucceeded).toHaveBeenCalledTimes(1);
    expect(onSucceeded).toHaveBeenCalledWith("codex");

    // Polling must stop after terminal state
    await vi.advanceTimersByTimeAsync(AGENT_INSTALL_POLL_INTERVAL_MS * 3);
    expect(fetchAgentInstallStatus).toHaveBeenCalledTimes(2);
  });

  it("resumes polling automatically when loadAll finds a running job and supports cancellation", async () => {
    const store = useAgentSetupStore();
    const runningJob = makeJob({
      jobId: "job_running",
      runtime: "grok",
      logCursor: 2,
      logs: ["step 1", "step 2"],
    });
    vi.mocked(fetchAgentsSetup).mockResolvedValueOnce({
      platform: "macos",
      canInstall: true,
      canOpenLoginTerminal: true,
      agents: {
        codex: makeItem("codex", { status: "installed" }),
        antigravity: makeItem("antigravity", { status: "installed" }),
        grok: makeItem("grok", { status: "missing", installJob: runningJob }),
        claude: makeItem("claude", { status: "missing" }),
      },
    });
    vi.mocked(fetchAgentInstallStatus).mockResolvedValueOnce({
      job: { ...runningJob, logCursor: 3, logs: ["step 3"] },
      agent: null,
    });

    await store.loadAll({ local: true });
    expect(store.getLogs("grok")).toEqual(["step 1", "step 2"]);

    await vi.advanceTimersByTimeAsync(AGENT_INSTALL_POLL_INTERVAL_MS);
    expect(fetchAgentInstallStatus).toHaveBeenCalledWith("grok", { after: 2, local: true });
    expect(store.getLogs("grok")).toEqual(["step 1", "step 2", "step 3"]);

    vi.mocked(cancelAgentInstall).mockResolvedValueOnce({
      job: {
        ...runningJob,
        status: "cancelled",
        errorCode: "install_cancelled",
        logCursor: 3,
        logs: [],
      },
    });
    vi.mocked(fetchAgentSetup).mockResolvedValueOnce({
      platform: "macos",
      canInstall: true,
      canOpenLoginTerminal: true,
      agent: makeItem("grok", {
        status: "missing",
        installJob: {
          ...runningJob,
          status: "cancelled",
          errorCode: "install_cancelled",
          logCursor: 3,
          logs: ["step 1", "step 2", "step 3"],
        },
      }),
    });

    await store.cancelInstall("grok", { local: true });
    expect(cancelAgentInstall).toHaveBeenCalledWith("grok", { local: true });
    expect(store.items.grok?.installJob?.status).toBe("cancelled");

    await vi.advanceTimersByTimeAsync(AGENT_INSTALL_POLL_INTERVAL_MS * 3);
    expect(fetchAgentInstallStatus).toHaveBeenCalledTimes(1);
  });

  it("recovers running job state on 409 agent_install_in_progress and forwards openLoginTerminal", async () => {
    const store = useAgentSetupStore();
    vi.mocked(fetchAgentSetup).mockResolvedValueOnce({
      platform: "linux",
      canInstall: true,
      canOpenLoginTerminal: true,
      agent: makeItem("claude", { status: "installed" }),
    });
    await store.refreshRuntime("claude", { local: true });

    vi.mocked(startAgentInstall).mockRejectedValueOnce(
      new ApiClientError("already running", "http_error", {
        status: 409,
        code: "agent_install_in_progress",
      }),
    );
    vi.mocked(fetchAgentInstallStatus).mockResolvedValueOnce({
      job: makeJob({ jobId: "job_existing", runtime: "claude", logCursor: 1, logs: ["existing"] }),
      agent: null,
    });

    await expect(store.startInstall("claude", { local: true })).rejects.toThrow("already running");
    await Promise.resolve();
    expect(fetchAgentInstallStatus).toHaveBeenCalledWith("claude", { after: 0, local: true });
    expect(store.getLogs("claude")).toEqual(["existing"]);

    vi.mocked(openAgentLoginTerminal).mockResolvedValueOnce({
      launched: true,
      command: "claude",
    });
    await expect(store.openLoginTerminal("claude", { local: true })).resolves.toEqual({
      launched: true,
      command: "claude",
    });
    expect(openAgentLoginTerminal).toHaveBeenCalledWith("claude", { local: true });
  });
});
