import type { AxiosAdapter, InternalAxiosRequestConfig } from "axios";
import { afterEach, describe, expect, it, vi } from "vitest";

import { HTTP_TIMEOUT_MS, apiClient } from "@/services/api";
import {
  DEFAULT_SESSION_NAME_MAX_LENGTH,
  fetchAppInfo,
  normalizeSessionNameMaxLength,
  resetAppInfoCacheForTest,
} from "@/services/appInfoApi";
import { resetRemoteContextForTest, selectDesktopPeer } from "@/services/remoteContext";
import { desktopPeer } from "../fixtures/desktopPeer";

describe("application information", () => {
  const originalAdapter = apiClient.defaults.adapter;

  afterEach(() => {
    apiClient.defaults.adapter = originalAdapter;
    resetAppInfoCacheForTest();
    resetRemoteContextForTest();
  });

  it("requests the backend version and session name limit with a bounded timeout", async () => {
    const adapter = vi.fn(async (config: InternalAxiosRequestConfig) => ({
      config,
      data: { version: "1.2.3", sessionNameMaxLength: 80 },
      headers: { "content-type": "application/json" },
      status: 200,
      statusText: "OK",
    }));
    apiClient.defaults.adapter = adapter as AxiosAdapter;
    await expect(fetchAppInfo()).resolves.toEqual({
      version: "1.2.3",
      sessionNameMaxLength: 80,
    });
    expect(adapter).toHaveBeenCalledWith(
      expect.objectContaining({ method: "get", url: "/api/app", timeout: HTTP_TIMEOUT_MS.fast }),
    );
  });

  it("caches per target scope, supports force refresh, and retries after failures", async () => {
    let calls = 0;
    const adapter = vi.fn(async (config: InternalAxiosRequestConfig) => {
      calls += 1;
      if (calls === 1) {
        throw new Error("temporary network failure");
      }
      return {
        config,
        data: { version: `1.0.${calls}`, sessionNameMaxLength: 40 + calls },
        headers: { "content-type": "application/json" },
        status: 200,
        statusText: "OK",
      };
    });
    apiClient.defaults.adapter = adapter as AxiosAdapter;

    // Failed request is not cached
    await expect(fetchAppInfo()).rejects.toThrow("Network request failed.");

    // Subsequent calls for the same local scope reuse the cached result
    const first = await fetchAppInfo();
    expect(first).toEqual({ version: "1.0.2", sessionNameMaxLength: 42 });
    await expect(fetchAppInfo()).resolves.toEqual(first);
    await expect(fetchAppInfo({ local: true })).resolves.toEqual(first);
    expect(adapter).toHaveBeenCalledTimes(2);

    // Switching to a desktop peer uses a separate cache entry
    selectDesktopPeer(desktopPeer({ targetId: "peer-1" }));
    const peerInfo = await fetchAppInfo();
    expect(peerInfo).toEqual({ version: "1.0.3", sessionNameMaxLength: 43 });
    expect(adapter).toHaveBeenCalledTimes(3);

    // Local option still returns local cached value
    await expect(fetchAppInfo({ local: true })).resolves.toEqual(first);
    expect(adapter).toHaveBeenCalledTimes(3);

    // force bypasses cache
    const refreshed = await fetchAppInfo({ local: true, force: true });
    expect(refreshed).toEqual({ version: "1.0.4", sessionNameMaxLength: 44 });
    expect(adapter).toHaveBeenCalledTimes(4);
  });

  it("normalizes sessionNameMaxLength with a fallback default of 40", () => {
    expect(DEFAULT_SESSION_NAME_MAX_LENGTH).toBe(40);
    expect(normalizeSessionNameMaxLength(45)).toBe(45);
    expect(normalizeSessionNameMaxLength(500)).toBe(500);
    expect(normalizeSessionNameMaxLength(undefined)).toBe(40);
    expect(normalizeSessionNameMaxLength(null)).toBe(40);
    expect(normalizeSessionNameMaxLength(0)).toBe(40);
    expect(normalizeSessionNameMaxLength(-5)).toBe(40);
    expect(normalizeSessionNameMaxLength(501)).toBe(40);
    expect(normalizeSessionNameMaxLength(12.5)).toBe(40);
    expect(normalizeSessionNameMaxLength("40")).toBe(40);
  });
});
