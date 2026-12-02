import axios from "axios";
import type { AxiosAdapter, AxiosResponse, InternalAxiosRequestConfig } from "axios";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { createAppI18n } from "@/i18n";
import { ApiClientError, HTTP_TIMEOUT_MS, apiClient, describeApiError } from "@/services/api";
import { fetchSessionModels } from "@/services/roomApi";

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
  beforeEach(() => {
    adapterMock.mockReset();
    originalAdapter = apiClient.defaults.adapter;
    apiClient.defaults.adapter = adapterMock as AxiosAdapter;
  });

  afterEach(() => {
    apiClient.defaults.adapter = originalAdapter;
  });

  it.each([
    ["grok", "check_grok_cli", "执行权限", "execute permissions"],
    ["grok", "check_grok_login", "登录", "sign-in"],
    ["grok", "private detail", "刷新", "Refresh"],
    ["claude", "check_claude_cli", "执行权限", "execute permissions"],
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
        expect(createAppI18n("zh-CN").global.t(descriptor.key)).toContain(zh);
        expect(createAppI18n("en").global.t(descriptor.key)).toContain(en);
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
});
