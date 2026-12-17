import type { AxiosAdapter, InternalAxiosRequestConfig } from "axios";
import { afterEach, describe, expect, it, vi } from "vitest";

import { createAppI18n } from "@/i18n";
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
  AgentSetupItem,
  AgentsSetupResponse,
} from "@/services/agentSetupApi";
import { HTTP_TIMEOUT_MS, apiClient, describeApiError } from "@/services/api";
import { resetRemoteContextForTest, selectDesktopPeer } from "@/services/remoteContext";
import { desktopPeer } from "../fixtures/desktopPeer";

function makeItem(
  runtime: AgentSetupItem["runtime"],
  overrides: Partial<AgentSetupItem> = {},
): AgentSetupItem {
  return {
    runtime,
    status: "installed",
    configuredPath: runtime === "antigravity" ? "agy" : runtime,
    resolvedPath: `C:\\Users\\demo\\.local\\bin\\${runtime}.exe`,
    detectedDefaultPath: null,
    version: "1.0.0",
    httpsProxy: null,
    prerequisites: [],
    guide: {
      docsUrl: `https://example.com/${runtime}`,
      recommended: {
        id: "native",
        shell: "powershell",
        command: `irm https://example.com/${runtime}/install.ps1 | iex`,
        sourceDomain: "example.com",
        targetDir: `%USERPROFILE%\\.local\\bin`,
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
    jobId: "job_01",
    runtime: "codex",
    status: "running",
    usingProxy: true,
    startedAt: "2026-12-17T01:00:00Z",
    finishedAt: null,
    exitCode: null,
    errorCode: null,
    errorMessage: null,
    logCursor: 2,
    logs: ["Downloading...", "Extracting..."],
    logsTruncated: false,
    pluginSyncTriggered: false,
    ...overrides,
  };
}

describe("agentSetupApi", () => {
  const originalAdapter = apiClient.defaults.adapter;

  afterEach(() => {
    apiClient.defaults.adapter = originalAdapter;
    resetRemoteContextForTest();
  });

  it("calls locked agent setup endpoints with exact methods, params, payloads and timeouts", async () => {
    const codex = makeItem("codex");
    const setupAll: AgentsSetupResponse = {
      platform: "windows",
      canInstall: true,
      canOpenLoginTerminal: true,
      agents: {
        codex,
        antigravity: makeItem("antigravity"),
        grok: makeItem("grok"),
        claude: makeItem("claude"),
      },
    };
    const job = makeJob();

    const adapter = vi.fn(async (config: InternalAxiosRequestConfig) => {
      if (config.url === "/api/preferences/agents/setup") {
        return {
          config,
          data: setupAll,
          headers: { "content-type": "application/json" },
          status: 200,
          statusText: "OK",
        };
      }
      if (config.url === "/api/preferences/agents/codex/setup") {
        return {
          config,
          data: {
            platform: "windows",
            canInstall: true,
            canOpenLoginTerminal: true,
            agent: codex,
          },
          headers: { "content-type": "application/json" },
          status: 200,
          statusText: "OK",
        };
      }
      if (config.url === "/api/preferences/agents/codex/install" && config.method === "post") {
        return {
          config,
          data: { job },
          headers: { "content-type": "application/json" },
          status: 202,
          statusText: "Accepted",
        };
      }
      if (config.url === "/api/preferences/agents/codex/install" && config.method === "get") {
        return {
          config,
          data: { job, agent: null },
          headers: { "content-type": "application/json" },
          status: 200,
          statusText: "OK",
        };
      }
      if (config.url === "/api/preferences/agents/codex/install/cancel") {
        return {
          config,
          data: { job: { ...job, status: "cancelled", errorCode: "install_cancelled" } },
          headers: { "content-type": "application/json" },
          status: 200,
          statusText: "OK",
        };
      }
      return {
        config,
        data: { launched: true, command: "codex login" },
        headers: { "content-type": "application/json" },
        status: 200,
        statusText: "OK",
      };
    });
    apiClient.defaults.adapter = adapter as AxiosAdapter;

    await expect(fetchAgentsSetup({ refresh: true })).resolves.toEqual(setupAll);
    expect(adapter).toHaveBeenLastCalledWith(
      expect.objectContaining({
        method: "get",
        url: "/api/preferences/agents/setup",
        params: { refresh: true },
        timeout: HTTP_TIMEOUT_MS.runtime,
      }),
    );

    await expect(fetchAgentSetup("codex", { refresh: false })).resolves.toEqual({
      platform: "windows",
      canInstall: true,
      canOpenLoginTerminal: true,
      agent: codex,
    });
    expect(adapter).toHaveBeenLastCalledWith(
      expect.objectContaining({
        method: "get",
        url: "/api/preferences/agents/codex/setup",
        params: { refresh: false },
        timeout: HTTP_TIMEOUT_MS.fast,
      }),
    );

    await expect(startAgentInstall("codex")).resolves.toEqual({ job });
    expect(adapter).toHaveBeenLastCalledWith(
      expect.objectContaining({
        method: "post",
        url: "/api/preferences/agents/codex/install",
        data: JSON.stringify({ confirmed: true }),
      }),
    );

    await expect(fetchAgentInstallStatus("codex", { after: 15 })).resolves.toEqual({
      job,
      agent: null,
    });
    expect(adapter).toHaveBeenLastCalledWith(
      expect.objectContaining({
        method: "get",
        url: "/api/preferences/agents/codex/install",
        params: { after: 15 },
      }),
    );

    await expect(cancelAgentInstall("codex")).resolves.toEqual({
      job: { ...job, status: "cancelled", errorCode: "install_cancelled" },
    });
    expect(adapter).toHaveBeenLastCalledWith(
      expect.objectContaining({
        method: "post",
        url: "/api/preferences/agents/codex/install/cancel",
      }),
    );

    await expect(openAgentLoginTerminal("codex")).resolves.toEqual({
      launched: true,
      command: "codex login",
    });
    expect(adapter).toHaveBeenLastCalledWith(
      expect.objectContaining({
        method: "post",
        url: "/api/preferences/agents/codex/login-terminal",
      }),
    );
  });

  it("bypasses active desktop peer proxy when local is true", async () => {
    const adapter = vi.fn(async (config: InternalAxiosRequestConfig) => ({
      config,
      data: {
        platform: "windows",
        canInstall: true,
        canOpenLoginTerminal: true,
        agent: makeItem("claude"),
        agents: {
          codex: makeItem("codex"),
          antigravity: makeItem("antigravity"),
          grok: makeItem("grok"),
          claude: makeItem("claude"),
        },
        job: makeJob({ runtime: "claude" }),
        launched: true,
        command: "claude",
      },
      headers: { "content-type": "application/json" },
      status: 200,
      statusText: "OK",
    }));
    apiClient.defaults.adapter = adapter as AxiosAdapter;
    selectDesktopPeer(desktopPeer({ targetId: "peer-9", status: "authorized" }));

    await fetchAgentSetup("claude");
    expect(adapter).toHaveBeenLastCalledWith(
      expect.objectContaining({
        url: "/local/remote-proxy/peer-9/api/preferences/agents/claude/setup",
      }),
    );

    await fetchAgentsSetup({ local: true });
    expect(adapter).toHaveBeenLastCalledWith(
      expect.objectContaining({ url: "/api/preferences/agents/setup" }),
    );

    await fetchAgentSetup("claude", { local: true });
    expect(adapter).toHaveBeenLastCalledWith(
      expect.objectContaining({ url: "/api/preferences/agents/claude/setup" }),
    );

    await startAgentInstall("claude", { local: true });
    expect(adapter).toHaveBeenLastCalledWith(
      expect.objectContaining({ url: "/api/preferences/agents/claude/install" }),
    );

    await fetchAgentInstallStatus("claude", { after: 3, local: true });
    expect(adapter).toHaveBeenLastCalledWith(
      expect.objectContaining({ url: "/api/preferences/agents/claude/install" }),
    );

    await cancelAgentInstall("claude", { local: true });
    expect(adapter).toHaveBeenLastCalledWith(
      expect.objectContaining({ url: "/api/preferences/agents/claude/install/cancel" }),
    );

    await openAgentLoginTerminal("claude", { local: true });
    expect(adapter).toHaveBeenLastCalledWith(
      expect.objectContaining({ url: "/api/preferences/agents/claude/login-terminal" }),
    );
  });

  it("maps agent setup HTTP error codes to localized zh-CN and en messages", async () => {
    const cases = [
      { status: 403, code: "local_only_operation" },
      { status: 409, code: "agent_install_in_progress" },
      { status: 404, code: "agent_install_not_found" },
      { status: 503, code: "installer_unavailable" },
      { status: 409, code: "agent_not_installed" },
      { status: 503, code: "login_terminal_unavailable" },
      { status: 409, code: "install_cancelled" },
    ] as const;

    const zh = createAppI18n("zh-CN");
    const en = createAppI18n("en");

    for (const item of cases) {
      apiClient.defaults.adapter = (async (config: InternalAxiosRequestConfig) =>
        Promise.reject({
          isAxiosError: true,
          config,
          response: {
            status: item.status,
            headers: { "content-type": "application/json", "X-Request-Id": "req-setup" },
            data: { code: item.code, error: "backend error", requestId: "req-setup" },
          },
        })) as AxiosAdapter;

      let caught: unknown;
      try {
        await startAgentInstall("codex", { local: true });
      } catch (err) {
        caught = err;
      }

      const descriptor = describeApiError(caught, "settings.agentSetup.installStartFailed");
      expect(descriptor).toEqual({ key: `errors.${item.code}`, requestId: "req-setup" });
      expect(zh.global.t(descriptor.key)).not.toBe(descriptor.key);
      expect(en.global.t(descriptor.key)).not.toBe(descriptor.key);
    }
  });
});
