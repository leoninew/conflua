import axios from "axios";
import type { AxiosAdapter, AxiosResponse, InternalAxiosRequestConfig } from "axios";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { createAppI18n } from "@/i18n";
import { ApiClientError, HTTP_TIMEOUT_MS, apiClient, describeApiError } from "@/services/api";
import {
  DEVICE_HEADER,
  activePeer,
  enableLanMode,
  enableRemoteMode,
  markAuthorized,
  onRemoteRevoked,
  resetRemoteContextForTest,
  selectDesktopPeer,
  useRemoteContext,
} from "@/services/remoteContext";
import { fetchRoomsForGateDevice, fetchSessionModels } from "@/services/roomApi";
import { desktopPeer } from "../fixtures/desktopPeer";

const adapterMock = vi.fn();
let originalAdapter: typeof apiClient.defaults.adapter;

function mockResponse<T>(
  data: T,
  status = 200,
  headers: Record<string, string> = { "content-type": "application/json" },
): AxiosResponse<T> {
  return {
    config: {} as InternalAxiosRequestConfig,
    data,
    headers,
    status,
    statusText: "",
  };
}

describe("apiClient", () => {
  it("discards a successful response after leaving and returning to the same host", async () => {
    const peer = desktopPeer();
    selectDesktopPeer(peer);
    adapterMock.mockImplementation(async (config: InternalAxiosRequestConfig) => ({
      ...mockResponse({ rooms: [] }),
      config,
    }));
    const previous = apiClient.get("/api/room");
    selectDesktopPeer(undefined);
    selectDesktopPeer(peer);
    await expect(previous).rejects.toMatchObject({ kind: "canceled" });
    await expect(apiClient.get("/api/room")).resolves.toHaveProperty("data.rooms");
  });
  it.each(["http_error", "network_error"])(
    "cancels a stale business %s and preserves current and management errors",
    async (kind) => {
      selectDesktopPeer(desktopPeer());
      adapterMock.mockImplementation(async (config: InternalAxiosRequestConfig) => {
        if (kind === "http_error") {
          const response = mockResponse(
            { code: "internal_error", error: "Server error", requestId: "req-peer" },
            500,
          );
          throw new axios.AxiosError("Server error", undefined, config, undefined, response);
        }
        throw new axios.AxiosError("Network error", axios.AxiosError.ERR_NETWORK, config);
      });
      const previous = apiClient.get("/api/room");
      const management = apiClient.get("/local/remote-peers");
      selectDesktopPeer(undefined);
      await Promise.all([
        expect(previous).rejects.toMatchObject({
          kind: "canceled",
          message: "Workspace changed during request.",
        }),
        expect(management).rejects.toMatchObject({ kind }),
        expect(apiClient.get("/api/room")).rejects.toMatchObject({ kind }),
      ]);
    },
  );
  it.each(["grant_revoked", "grant_missing"])(
    "scopes a proxied 401 %s to its issuing session",
    async (code) => {
      const peer = desktopPeer();
      selectDesktopPeer(peer);
      const revoked = vi.fn();
      onRemoteRevoked(revoked);
      adapterMock.mockImplementation(async (config: InternalAxiosRequestConfig) => {
        const response = mockResponse({ code, error: "Unauthorized", requestId: "req-peer" }, 401);
        throw new axios.AxiosError("Unauthorized", undefined, config, undefined, response);
      });
      await expect(apiClient.get("/local/remote-peers")).rejects.toMatchObject({ code });
      const stale = apiClient.get("/api/room");
      selectDesktopPeer(undefined);
      selectDesktopPeer(peer);
      await expect(stale).rejects.toMatchObject({ code });
      expect(revoked).not.toHaveBeenCalled();
      await expect(
        apiClient.get("/api/room?size=1", { headers: { [DEVICE_HEADER]: "old" } }),
      ).rejects.toMatchObject({ code });
      const config = adapterMock.mock.lastCall![0];
      expect(config.url).toBe("/local/remote-proxy/peer%20%2F2/api/room?size=1");
      expect(config.headers.has(DEVICE_HEADER)).toBe(false);
      expect(revoked).toHaveBeenCalledOnce();
      expect(activePeer.value?.status).toBe(code === "grant_missing" ? "unpaired" : "revoked");
    },
  );
  it("maps known codes and hides untrusted unknown messages", () => {
    expect(
      describeApiError(
        new ApiClientError("private", "http_error", {
          code: "room_not_found",
          requestId: "req1",
          status: 404,
        }),
        "errors.roomLoad",
      ),
    ).toEqual({ key: "errors.room_not_found", requestId: "req1" });
    expect(
      describeApiError(
        new ApiClientError("private", "http_error", {
          code: "unexpected",
          requestId: "req2",
          status: 400,
        }),
        "errors.roomLoad",
      ),
    ).toEqual({ key: "errors.roomLoad", requestId: "req2" });
    expect(
      describeApiError(
        new ApiClientError("private", "http_error", {
          code: "session_close_rejected",
          requestId: "req3",
          status: 409,
        }),
        "errors.sessionCloseFailed",
      ),
    ).toEqual({ key: "errors.session_close_rejected", requestId: "req3" });
    expect(
      describeApiError(
        new ApiClientError("private", "http_error", {
          code: "codex_daemon_unavailable",
          requestId: "req4",
          status: 409,
        }),
        "errors.sessionCloseFailed",
      ),
    ).toEqual({ key: "errors.codex_daemon_unavailable", requestId: "req4" });
  });
  it.each([
    ["invalid_peer_origin", "私网", "HTTPS origin"],
    ["invalid_peer_instance", "4 至 32 位", "4–32 characters"],
    ["invalid_peer_label", "非空", "non-empty device name"],
    ["peer_not_found", "重新添加", "add it again"],
    ["peer_offline", "网络连接", "network connection"],
    ["peer_device_changed", "用新地址重新添加", "different device ID"],
    ["peer_request_rejected", "拒绝了请求", "rejected the request"],
    ["invalid_peer_response", "服务器地址和版本", "server address and version"],
    ["peer_credentials_changed", "设备授权发生了变化", "device authorization changed"],
    ["peer_proxy_closing", "代理正在关闭", "proxy for remote devices is shutting down"],
  ])("localizes %s with a device-specific message", (code, zh, en) => {
    const descriptor = describeApiError(
      new ApiClientError("private", "http_error", { code, requestId: "req-peer" }),
      "peers.failed",
    );
    expect(descriptor).toEqual({ key: `errors.${code}`, requestId: "req-peer" });
    expect(createAppI18n("zh-CN").global.t(descriptor.key)).toContain(zh);
    expect(createAppI18n("en").global.t(descriptor.key)).toContain(en);
  });
  beforeEach(() => {
    resetRemoteContextForTest();
    adapterMock.mockReset();
    originalAdapter = apiClient.defaults.adapter;
    apiClient.defaults.adapter = adapterMock as AxiosAdapter;
  });

  afterEach(() => {
    apiClient.defaults.adapter = originalAdapter;
    resetRemoteContextForTest();
  });

  it.each([
    ["codex", "check_codex_cli", "Codex CLI", "Codex CLI"],
    ["antigravity", "check_antigravity_cli", "Antigravity CLI", "Antigravity CLI"],
    ["grok", "check_grok_cli", "Grok Build CLI", "Grok Build CLI"],
    ["grok", "check_grok_login", "登录", "sign-in"],
    ["grok", "private detail", "刷新", "Refresh"],
    ["claude", "check_claude_cli", "Claude Code CLI", "Claude Code CLI"],
    ["claude", "check_claude_login", "登录", "sign-in"],
    ["claude", "private detail", "刷新", "Refresh"],
  ] as const)(
    "localizes %s model recovery %s for room and agent settings",
    async (runtime, recovery, zh, en) => {
      const response = mockResponse(
        {
          code: "session_model_unavailable",
          error: "private response",
          requestId: "req_models",
          recovery,
        },
        503,
      );
      adapterMock.mockRejectedValue(
        new axios.AxiosError("Unavailable", undefined, response.config, undefined, response),
      );
      for (const [all, fallback] of [
        [false, "errors.session_model_unavailable"],
        [true, "settings.agentModelsLoadFailed"],
      ] as const) {
        const descriptor = await fetchSessionModels(new AbortController().signal, runtime, {
          all,
        }).then(
          () => {
            throw new Error("Expected model query to fail");
          },
          (caught: unknown) => describeApiError(caught, fallback),
        );
        expect(descriptor.requestId).toBe("req_models");
        const zhMessage = createAppI18n("zh-CN").global.t(descriptor.key);
        const enMessage = createAppI18n("en").global.t(descriptor.key);
        expect(zhMessage).toContain(zh);
        expect(enMessage).toContain(en);
        if (recovery.endsWith("_cli")) {
          expect(zhMessage).toContain("PATH");
          expect(enMessage).toContain("PATH");
        }
      }
    },
  );

  it("returns Axios-parsed JSON response data with the fast default timeout", async () => {
    expect(HTTP_TIMEOUT_MS).toEqual({
      fast: 15_000,
      runtime: 60_000,
      batchRuntime: 120_000,
    });
    expect(apiClient.defaults.timeout).toBe(HTTP_TIMEOUT_MS.fast);
    adapterMock.mockResolvedValue(mockResponse([{ id: "room-1", name: "Room" }]));

    await expect(apiClient.get<{ id: string; name: string }[]>("/api/room")).resolves.toMatchObject(
      {
        data: [{ id: "room-1", name: "Room" }],
      },
    );

    expect(adapterMock).toHaveBeenCalledWith(
      expect.objectContaining({ url: "/api/room", timeout: HTTP_TIMEOUT_MS.fast }),
    );
  });

  it("rejects malformed JSON success responses with their request context", async () => {
    adapterMock.mockResolvedValue(
      mockResponse('[{"id":', 200, {
        "content-type": "application/json",
        "X-Request-Id": "req_parse",
      }),
    );

    await expect(apiClient.get("/api/room")).rejects.toMatchObject({
      kind: "contract_mismatch",
      requestId: "req_parse",
      status: 200,
    });
  });

  it("accepts a no-content response without a JSON content type", async () => {
    adapterMock.mockResolvedValue(mockResponse("", 204, {}));

    await expect(apiClient.delete("/api/resource")).resolves.toMatchObject({ status: 204 });
  });

  it("normalizes structured application errors in the response interceptor", async () => {
    const response = mockResponse(
      {
        code: "validation_error",
        error: "Validation error",
        requestId: "req_blank",
      },
      422,
      {
        "content-type": "application/json",
        "X-Request-Id": "req_blank",
      },
    );
    adapterMock.mockRejectedValue(
      new axios.AxiosError(
        "Request failed",
        axios.AxiosError.ERR_BAD_REQUEST,
        response.config,
        undefined,
        response,
      ),
    );

    await expect(
      apiClient.post("/api/room", { name: "", workspacePath: "D:/project" }),
    ).rejects.toMatchObject({
      code: "validation_error",
      kind: "http_error",
      requestId: "req_blank",
      status: 422,
    } satisfies Partial<ApiClientError>);
  });

  it("normalizes network failures in the response interceptor", async () => {
    adapterMock.mockRejectedValue(
      new axios.AxiosError("Network unavailable", axios.AxiosError.ERR_NETWORK),
    );

    await expect(apiClient.get("/api/room")).rejects.toMatchObject({
      kind: "network_error",
      message: "Network request failed.",
    } satisfies Partial<ApiClientError>);
  });

  it.each([axios.AxiosError.ECONNABORTED, axios.AxiosError.ETIMEDOUT])(
    "distinguishes timeout %s from network failures without retrying",
    async (code) => {
      adapterMock.mockRejectedValue(new axios.AxiosError("internal transport detail", code));

      await expect(apiClient.get("/api/room")).rejects.toMatchObject({
        kind: "timeout",
        message: "Request timed out.",
      } satisfies Partial<ApiClientError>);
      expect(adapterMock).toHaveBeenCalledTimes(1);
    },
  );

  it("distinguishes cancellation from network failures", async () => {
    adapterMock.mockRejectedValue(new axios.CanceledError("internal cancellation detail"));

    await expect(apiClient.get("/api/room")).rejects.toMatchObject({
      kind: "canceled",
      message: "Request canceled.",
    } satisfies Partial<ApiClientError>);
  });

  it.each([
    [401, "unauthorized", undefined],
    [503, "service_unavailable", "30"],
  ] as const)(
    "keeps status %s and retry metadata for caller policy",
    async (status, code, retryAfter) => {
      const response = mockResponse(
        { code, error: "Request unavailable", requestId: "req_policy" },
        status,
        {
          "content-type": "application/json",
          "X-Request-Id": "req_policy",
          ...(retryAfter ? { "Retry-After": retryAfter } : {}),
        },
      );
      adapterMock.mockRejectedValue(
        new axios.AxiosError("Request failed", undefined, response.config, undefined, response),
      );

      await expect(apiClient.get("/api/room")).rejects.toMatchObject({
        kind: "http_error",
        code,
        requestId: "req_policy",
        retryAfter,
        status,
      } satisfies Partial<ApiClientError>);
      expect(adapterMock).toHaveBeenCalledTimes(1);
    },
  );

  it.each([
    ["text/plain", { code: "internal_error", error: "private diagnostic", requestId: "req_body" }],
    ["text/html", "<h1>private diagnostic</h1>"],
    ["application/json", { detail: "private diagnostic" }],
    ["application/json", { code: "internal_error", error: "private diagnostic", requestId: 12 }],
  ])("rejects invalid error contract with content type %s", async (contentType, data) => {
    const response = mockResponse(data, 502, {
      "content-type": contentType as string,
      "X-Request-Id": "req_gateway",
    });
    adapterMock.mockRejectedValue(
      new axios.AxiosError("private diagnostic", undefined, response.config, undefined, response),
    );

    await expect(apiClient.get("/api/room")).rejects.toMatchObject({
      kind: "contract_mismatch",
      message: "Unexpected API error response.",
      requestId: "req_gateway",
      status: 502,
    } satisfies Partial<ApiClientError>);
  });

  it("preserves errors already normalized by the API boundary", async () => {
    const error = new ApiClientError("Request unavailable", "http_error", { status: 503 });
    adapterMock.mockRejectedValue(error);

    await expect(apiClient.get("/api/room")).rejects.toBe(error);
  });

  it.each([
    [true, true],
    ["true", undefined],
  ] as const)(
    "decodes resume evidence from the API (unarchived=%j)",
    async (unarchived, expected) => {
      const details = {
        code: "session_resume_unknown",
        requestId: "req_resume",
        sessionId: "session-1",
        phase: "thread_resume",
        outcome: "unknown",
        recovery: "refresh_session",
      };
      const response = mockResponse({ ...details, error: "private", unarchived }, 503);
      adapterMock.mockRejectedValue(
        new axios.AxiosError("Unavailable", undefined, response.config, undefined, response),
      );
      await expect(apiClient.post("/api/resume")).rejects.toMatchObject({
        ...details,
        unarchived: expected,
      });
    },
  );

  it("rejects non-contract responses without exposing their body", async () => {
    adapterMock.mockResolvedValue(
      mockResponse("<h1>Bad Gateway</h1>", 200, { "content-type": "text/html" }),
    );

    await expect(apiClient.get("/api/room")).rejects.toMatchObject({
      kind: "contract_mismatch",
      message: "Unexpected API success response.",
      status: 200,
    } satisfies Partial<ApiClientError>);
  });

  it("parses channel_archive_partial payloads with channel snapshot and close failures", async () => {
    const channel = {
      id: "channel-api",
      roomId: "room-1",
      name: "Finished API",
      description: "",
      workingPath: "D:/project",
      isDefault: false,
      status: "archived",
      workspaceKind: "existing",
      createdAt: null,
    };
    const sessionCloseFailures = [
      {
        sessionId: "sess-1",
        code: "session_close_unknown",
        status: "unknown",
        bindings: [],
      },
    ];
    const response = mockResponse(
      {
        code: "channel_archive_partial",
        error: "Channel archived, session closure unconfirmed.",
        requestId: "req_archive_partial",
        outcome: "partial",
        channelId: "channel-api",
        channel,
        sessionCloseFailures,
      },
      503,
      {
        "content-type": "application/json",
        "X-Request-Id": "req_archive_partial",
      },
    );
    adapterMock.mockRejectedValue(
      new axios.AxiosError("Unavailable", undefined, response.config, undefined, response),
    );

    await expect(apiClient.post("/api/channel/channel-api/archive", {})).rejects.toMatchObject({
      code: "channel_archive_partial",
      outcome: "partial",
      status: 503,
      channelArchivePartial: {
        channelId: "channel-api",
        channel,
        sessionCloseFailures,
      },
    });
    expect(
      describeApiError(
        new ApiClientError("private", "http_error", {
          code: "channel_archive_partial",
          requestId: "req_archive_partial",
          status: 503,
        }),
        "errors.channelArchive",
      ),
    ).toEqual({ key: "errors.channel_archive_partial", requestId: "req_archive_partial" });
  });

  it("parses channel_delete_partial payloads with channelId and close failures", async () => {
    const sessionCloseFailures = [
      {
        sessionId: "sess-ch-1",
        code: "session_close_rejected",
        status: "rejected",
        bindings: [],
      },
    ];
    const response = mockResponse(
      {
        code: "channel_delete_partial",
        error: "Channel deleted, some sessions failed to close.",
        requestId: "req_channel_delete_partial",
        outcome: "partial",
        channelId: "channel-api",
        sessionCloseFailures,
      },
      409,
      {
        "content-type": "application/json",
        "X-Request-Id": "req_channel_delete_partial",
      },
    );
    adapterMock.mockRejectedValue(
      new axios.AxiosError("Conflict", undefined, response.config, undefined, response),
    );

    await expect(
      apiClient.delete("/api/channel/channel-api", { params: { close_session: true } }),
    ).rejects.toMatchObject({
      code: "channel_delete_partial",
      outcome: "partial",
      status: 409,
      channelDeletionPartial: {
        channelId: "channel-api",
        sessionCloseFailures,
      },
    });
    expect(
      describeApiError(
        new ApiClientError("private", "http_error", {
          code: "channel_delete_partial",
          requestId: "req_channel_delete_partial",
          status: 409,
        }),
        "errors.remove",
      ),
    ).toEqual({ key: "errors.channel_delete_partial", requestId: "req_channel_delete_partial" });
  });

  it("parses channel_delete_partial with empty sessionCloseFailures when worktreeCleanupFailure is present", async () => {
    const worktreeCleanupFailure = {
      stage: "worktree" as const,
      code: "worktree_remove_failed",
      message: "directory locked",
      path: "D:/project-ai-mcp",
      branch: "conflua/ai-mcp",
    };
    const response = mockResponse(
      {
        code: "channel_delete_partial",
        error: "Channel deleted, worktree cleanup failed.",
        requestId: "req_wt_partial",
        outcome: "partial",
        channelId: "channel-wt",
        sessionCloseFailures: [],
        worktreeCleanupFailure,
      },
      409,
      {
        "content-type": "application/json",
        "X-Request-Id": "req_wt_partial",
      },
    );
    adapterMock.mockRejectedValueOnce(
      new axios.AxiosError("Conflict", undefined, response.config, undefined, response),
    );

    await expect(
      apiClient.delete("/api/channel/channel-wt", { params: { remove_worktree: true } }),
    ).rejects.toMatchObject({
      code: "channel_delete_partial",
      outcome: "partial",
      status: 409,
      channelDeletionPartial: {
        channelId: "channel-wt",
        sessionCloseFailures: [],
        worktreeCleanupFailure,
      },
    });

    const emptyPartial = mockResponse(
      {
        code: "channel_delete_partial",
        error: "Invalid empty partial.",
        requestId: "req_wt_empty",
        outcome: "partial",
        channelId: "channel-wt",
        sessionCloseFailures: [],
      },
      409,
    );
    adapterMock.mockRejectedValueOnce(
      new axios.AxiosError("Conflict", undefined, emptyPartial.config, undefined, emptyPartial),
    );

    await expect(apiClient.delete("/api/channel/channel-wt")).rejects.toMatchObject({
      code: "channel_delete_partial",
      channelDeletionPartial: undefined,
    });
  });

  it.each([
    ["worktree_base_branch_requires_worktree", "基准分支", "Base branch"],
    ["worktree_base_branch_invalid", "命名规范", "Invalid Git base branch"],
    ["worktree_base_branch_not_found", "未找到", "not found"],
    ["channel_not_worktree", "worktree", "worktree"],
    ["worktree_dirty", "未提交", "uncommitted"],
    ["worktree_branch_switched", "不一致", "different branch"],
    ["worktree_branch_in_use", "占用", "another worktree"],
    ["worktree_branch_unmerged", "未合并", "unmerged"],
    ["worktree_remove_requires_close_session", "关闭", "closed"],
    ["worktree_cleanup_skipped_session_open", "跳过", "skipped"],
    ["worktree_remove_failed", "移除", "remove"],
    ["worktree_branch_delete_failed", "分支", "branch"],
  ])("localizes worktree error code %s in zh-CN and en", (code, zh, en) => {
    const descriptor = describeApiError(
      new ApiClientError("private", "http_error", { code, requestId: "req-wt" }),
      "errors.remove",
    );
    expect(descriptor).toEqual({ key: `errors.${code}`, requestId: "req-wt" });
    expect(createAppI18n("zh-CN").global.t(descriptor.key)).toContain(zh);
    expect(createAppI18n("en").global.t(descriptor.key)).toContain(en);
  });

  it("parses room_delete_partial payloads with roomId and close failures", async () => {
    const sessionCloseFailures = [
      {
        sessionId: "sess-room-1",
        code: "session_close_rejected",
        status: "rejected",
        bindings: [],
      },
    ];
    const response = mockResponse(
      {
        code: "room_delete_partial",
        error: "Room deleted, some sessions failed to close.",
        requestId: "req_room_delete_partial",
        outcome: "partial",
        roomId: "room-1",
        sessionCloseFailures,
      },
      409,
      {
        "content-type": "application/json",
        "X-Request-Id": "req_room_delete_partial",
      },
    );
    adapterMock.mockRejectedValue(
      new axios.AxiosError("Conflict", undefined, response.config, undefined, response),
    );

    await expect(
      apiClient.delete("/api/room/room-1", { params: { close_session: true } }),
    ).rejects.toMatchObject({
      code: "room_delete_partial",
      outcome: "partial",
      status: 409,
      roomDeletionPartial: {
        roomId: "room-1",
        sessionCloseFailures,
      },
    });
    expect(
      describeApiError(
        new ApiClientError("private", "http_error", {
          code: "room_delete_partial",
          requestId: "req_room_delete_partial",
          status: 409,
        }),
        "errors.remove",
      ),
    ).toEqual({ key: "errors.room_delete_partial", requestId: "req_room_delete_partial" });
  });

  it.each(["lan", "gate"])(
    "sets routing headers for %s and notifies on business API 401 only",
    async (mode) => {
      adapterMock.mockResolvedValueOnce(mockResponse([{ id: "room-local" }]));
      await apiClient.get("/api/room");
      const localConfig = adapterMock.mock.calls[0][0] as InternalAxiosRequestConfig;
      expect(axios.AxiosHeaders.from(localConfig.headers).has(DEVICE_HEADER)).toBe(false);

      if (mode === "lan") {
        enableLanMode("pc-home-01");
      } else {
        enableRemoteMode("pc-home-01");
      }
      adapterMock.mockResolvedValueOnce(mockResponse([{ id: "room-remote" }]));
      await apiClient.get("/api/room");
      const remoteConfig = adapterMock.mock.calls[1][0] as InternalAxiosRequestConfig;
      expect(remoteConfig.url).toBe("/api/room");
      expect(axios.AxiosHeaders.from(remoteConfig.headers).get(DEVICE_HEADER)).toBe(
        mode === "gate" ? "pc-home-01" : undefined,
      );

      const revoked: string[] = [];
      const unsubscribe = onRemoteRevoked((code) => revoked.push(code));

      const offlineResponse = mockResponse(
        { code: "device_offline", error: "Offline", requestId: "req_off" },
        503,
      );
      offlineResponse.config = { url: "/api/room" } as InternalAxiosRequestConfig;
      adapterMock.mockRejectedValueOnce(
        new axios.AxiosError(
          "Offline",
          undefined,
          offlineResponse.config,
          undefined,
          offlineResponse,
        ),
      );
      await expect(apiClient.get("/api/room")).rejects.toMatchObject({ code: "device_offline" });
      expect(revoked).toEqual([]);

      for (const code of ["grant_revoked", "grant_missing"] as const) {
        const revokedResponse = mockResponse(
          { code, error: "Revoked", requestId: `req_${code}` },
          401,
        );
        adapterMock.mockImplementationOnce(async (config: InternalAxiosRequestConfig) => {
          revokedResponse.config = config;
          throw new axios.AxiosError("Unauthorized", undefined, config, undefined, revokedResponse);
        });
        await expect(apiClient.get("/api/room")).rejects.toMatchObject({ code, status: 401 });
      }
      expect(revoked).toEqual(["grant_revoked", "grant_missing"]);

      // /gate/* control endpoints do not trigger global workbench revocation loops
      const gateResponse = mockResponse(
        { code: "grant_revoked", error: "Revoked", requestId: "req_gate" },
        401,
      );
      adapterMock.mockImplementationOnce(async (config: InternalAxiosRequestConfig) => {
        gateResponse.config = config;
        throw new axios.AxiosError("Unauthorized", undefined, config, undefined, gateResponse);
      });
      await expect(apiClient.get(`/${mode}/access`)).rejects.toMatchObject({
        code: "grant_revoked",
      });
      expect(revoked).toEqual(["grant_revoked", "grant_missing"]);

      unsubscribe();
    },
  );

  it("does not revoke LAN access on a 401 from an API request issued before detection", async () => {
    const revoked = vi.fn();
    const unsubscribe = onRemoteRevoked(revoked);
    adapterMock.mockImplementationOnce(async (config: InternalAxiosRequestConfig) => {
      enableLanMode("pc-home-01");
      const response = mockResponse(
        { code: "grant_missing", error: "Unauthorized", requestId: "req_app" },
        401,
      );
      response.config = config;
      throw new axios.AxiosError("Unauthorized", undefined, config, undefined, response);
    });
    try {
      await expect(apiClient.get("/api/app")).rejects.toMatchObject({ code: "grant_missing" });
      expect(revoked).not.toHaveBeenCalled();
    } finally {
      unsubscribe();
    }
  });

  it.each(["grant_revoked", "grant_missing"] as const)(
    "sends explicit X-Conflua-Device on fetchRoomsForGateDevice and never revokes the active device on 401 %s",
    async (code) => {
      enableRemoteMode("pc-active-01");
      markAuthorized("pc-active-01", "Active PC");
      const remote = useRemoteContext();
      const revoked = vi.fn();
      const unsubscribe = onRemoteRevoked(revoked);

      adapterMock.mockImplementationOnce(async (config: InternalAxiosRequestConfig) => {
        const response = mockResponse(
          { code, error: "Unauthorized for sibling device", requestId: `req_sibling_${code}` },
          401,
        );
        response.config = config;
        throw new axios.AxiosError("Unauthorized", undefined, config, undefined, response);
      });

      try {
        await expect(fetchRoomsForGateDevice("pc-sibling-02")).rejects.toMatchObject({
          kind: "http_error",
          status: 401,
          code,
        });
        const sentConfig = adapterMock.mock.calls[0][0] as InternalAxiosRequestConfig;
        expect(sentConfig.url).toBe("/api/room");
        expect(axios.AxiosHeaders.from(sentConfig.headers).get(DEVICE_HEADER)).toBe(
          "pc-sibling-02",
        );
        expect(revoked).not.toHaveBeenCalled();
        expect(remote.serverDeviceId.value).toBe("pc-active-01");
        expect(remote.authState.value).toBe("authorized");
      } finally {
        unsubscribe();
      }
    },
  );

  it("parses git error details (gitStderr and conflictedFiles) on structured 4xx responses", async () => {
    adapterMock.mockImplementationOnce(async (config: InternalAxiosRequestConfig) => {
      const response = mockResponse(
        {
          code: "workspace_git_conflict",
          error: "Merge conflict",
          details: {
            gitStderr: "CONFLICT (content): Merge conflict in src/app.ts\n",
            conflictedFiles: ["src/app.ts", 42, "README.md"],
          },
          requestId: "req_git_conflict",
        },
        409,
      );
      response.config = config;
      throw new axios.AxiosError("Conflict", undefined, config, undefined, response);
    });

    await expect(apiClient.post("/api/room/r1/workspace/git/pull", {})).rejects.toMatchObject({
      kind: "http_error",
      status: 409,
      code: "workspace_git_conflict",
      requestId: "req_git_conflict",
      gitStderr: "CONFLICT (content): Merge conflict in src/app.ts\n",
      conflictedFiles: ["src/app.ts", "README.md"],
    });

    adapterMock.mockImplementationOnce(async (config: InternalAxiosRequestConfig) => {
      const response = mockResponse(
        {
          code: "workspace_git_command_failed",
          error: "Git failed",
          details: {
            gitStderr: "   ",
            conflictedFiles: "invalid",
          },
          requestId: "req_git_blank",
        },
        422,
      );
      response.config = config;
      throw new axios.AxiosError("Failed", undefined, config, undefined, response);
    });

    let caught: unknown;
    try {
      await apiClient.post("/api/room/r1/workspace/git/fetch", {});
    } catch (error) {
      caught = error;
    }
    expect(caught).toBeInstanceOf(ApiClientError);
    expect((caught as ApiClientError).gitStderr).toBeUndefined();
    expect((caught as ApiClientError).conflictedFiles).toBeUndefined();
  });
});
