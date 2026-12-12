import axios from "axios";
import type { AxiosAdapter, InternalAxiosRequestConfig } from "axios";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { createAppI18n } from "@/i18n";
import { ApiClientError, apiClient, describeApiError } from "@/services/api";
import { fetchDirectories } from "@/services/filesystemApi";
import type { DirectoryListing } from "@/services/filesystemApi";
import { resetRemoteContextForTest, selectDesktopPeer } from "@/services/remoteContext";
import { desktopPeer } from "../fixtures/desktopPeer";

function listingFixture(overrides: Partial<DirectoryListing> = {}): DirectoryListing {
  return {
    currentPath: "D:/SourceCodes/mywork",
    rawCurrentPath: "D:\\SourceCodes\\mywork",
    parentPath: "D:/SourceCodes",
    homePath: "C:/Users/leon",
    roots: [
      { name: "C:", path: "C:/" },
      { name: "D:", path: "D:/" },
    ],
    entries: [
      {
        name: "conflua",
        path: "D:/SourceCodes/mywork/conflua",
        hidden: false,
      },
    ],
    truncated: false,
    fallbackFrom: null,
    ...overrides,
  };
}

describe("filesystemApi", () => {
  const originalAdapter = apiClient.defaults.adapter;

  beforeEach(() => {
    resetRemoteContextForTest();
  });

  afterEach(() => {
    apiClient.defaults.adapter = originalAdapter;
    resetRemoteContextForTest();
  });

  function respond(
    data: unknown,
    status = 200,
    headers: Record<string, string> = { "content-type": "application/json" },
  ) {
    const transport = vi.fn(async (config: InternalAxiosRequestConfig) => ({
      config,
      data,
      status,
      statusText: "",
      headers,
    }));
    apiClient.defaults.adapter = transport as AxiosAdapter;
    return transport;
  }

  it("queries /api/filesystem/directories with optional snake_case params and returns validated listing", async () => {
    const fixture = listingFixture();
    const transport = respond(fixture);

    await expect(fetchDirectories()).resolves.toEqual(fixture);
    expect(apiClient.getUri(transport.mock.calls[0][0])).toBe("/api/filesystem/directories");

    const controller = new AbortController();
    await expect(
      fetchDirectories({
        path: "  D:/SourceCodes/mywork  ",
        includeHidden: true,
        limit: 150,
        signal: controller.signal,
      }),
    ).resolves.toEqual(fixture);
    const secondConfig = transport.mock.calls[1][0];
    const url = new URL(apiClient.getUri(secondConfig), "https://example.test");
    expect(url.pathname).toBe("/api/filesystem/directories");
    expect(Object.fromEntries(url.searchParams)).toEqual({
      path: "D:/SourceCodes/mywork",
      include_hidden: "true",
      limit: "150",
    });
    expect(secondConfig.signal).toBe(controller.signal);

    await fetchDirectories({ path: "   " });
    expect(apiClient.getUri(transport.mock.calls[2][0])).toBe("/api/filesystem/directories");
  });

  it("routes through the active desktop peer proxy automatically", async () => {
    const peer = desktopPeer({ targetId: "peer-win-1" });
    selectDesktopPeer(peer);
    const fixture = listingFixture();
    const transport = respond(fixture);

    await expect(fetchDirectories({ path: "D:/SourceCodes" })).resolves.toEqual(fixture);
    expect(transport.mock.calls[0][0].url).toBe(
      "/local/remote-proxy/peer-win-1/api/filesystem/directories",
    );
  });

  it.each([
    null,
    [],
    {},
    { ...listingFixture(), currentPath: "" },
    { ...listingFixture(), rawCurrentPath: "" },
    { ...listingFixture(), parentPath: "" },
    { ...listingFixture(), homePath: "   " },
    { ...listingFixture(), roots: [{ name: "C:", path: "" }] },
    { ...listingFixture(), entries: [{ name: "a", path: "D:/a", hidden: "no" }] },
    { ...listingFixture(), truncated: "false" },
    { ...listingFixture(), fallbackFrom: 123 },
  ])("rejects malformed contract payload %#", async (payload) => {
    respond(payload, 200, {
      "content-type": "application/json",
      "x-request-id": "req_bad_dir",
    });

    await expect(fetchDirectories()).rejects.toMatchObject({
      name: "ApiClientError",
      kind: "contract_mismatch",
      requestId: "req_bad_dir",
      status: 200,
    });
  });

  it.each([
    ["directory_permission_denied", 403, "没有权限", "Permission denied"],
    ["directory_path_unsupported", 422, "不支持浏览", "cannot be browsed"],
    ["directory_unreadable", 422, "无法读取该目录", "Could not read this directory"],
  ] as const)("propagates and localizes %s error", async (code, status, zh, en) => {
    const transport = vi.fn(async (config: InternalAxiosRequestConfig) => {
      throw new axios.AxiosError("Request failed", undefined, config, undefined, {
        config,
        data: { code, error: "backend detail", requestId: `req_${code}` },
        status,
        statusText: "",
        headers: { "content-type": "application/json" },
      });
    });
    apiClient.defaults.adapter = transport as AxiosAdapter;

    let caught: unknown;
    try {
      await fetchDirectories({ path: "//server/share" });
    } catch (error) {
      caught = error;
    }

    expect(caught).toBeInstanceOf(ApiClientError);
    const descriptor = describeApiError(caught, "directoryPicker.loadFailed");
    expect(descriptor).toEqual({ key: `errors.${code}`, requestId: `req_${code}` });
    expect(createAppI18n("zh-CN").global.t(descriptor.key)).toContain(zh);
    expect(createAppI18n("en").global.t(descriptor.key)).toContain(en);
  });
});
