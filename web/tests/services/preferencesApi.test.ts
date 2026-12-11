import type { AxiosAdapter, InternalAxiosRequestConfig } from "axios";
import { afterEach, describe, expect, it, vi } from "vitest";

import { HTTP_TIMEOUT_MS, apiClient } from "@/services/api";
import { applyCodexProxy, fetchPreferences, updatePreferences } from "@/services/preferencesApi";
import { resetRemoteContextForTest, selectDesktopPeer } from "@/services/remoteContext";
import { desktopPeer } from "../fixtures/desktopPeer";

describe("preferences API", () => {
  const originalAdapter = apiClient.defaults.adapter;

  afterEach(() => {
    apiClient.defaults.adapter = originalAdapter;
    resetRemoteContextForTest();
  });

  it("uses fast default timeout for preferences read/write and runtime timeout for proxy apply", async () => {
    const preferences = {
      language: "system" as const,
      resolvedLanguage: "en" as const,
      theme: "system" as const,
    };
    const adapter = vi.fn(async (config: InternalAxiosRequestConfig) => ({
      config,
      data: config.url === "/api/preferences/codex-proxy/apply" ? "" : preferences,
      headers:
        config.url === "/api/preferences/codex-proxy/apply"
          ? {}
          : { "content-type": "application/json" },
      status: config.url === "/api/preferences/codex-proxy/apply" ? 204 : 200,
      statusText: "OK",
    }));
    apiClient.defaults.adapter = adapter as AxiosAdapter;

    await expect(fetchPreferences()).resolves.toEqual(preferences);
    expect(adapter).toHaveBeenLastCalledWith(
      expect.objectContaining({
        method: "get",
        url: "/api/preferences",
        timeout: HTTP_TIMEOUT_MS.fast,
      }),
    );

    await expect(updatePreferences({ theme: "dark" })).resolves.toEqual(preferences);
    expect(adapter).toHaveBeenLastCalledWith(
      expect.objectContaining({
        method: "patch",
        url: "/api/preferences",
        timeout: HTTP_TIMEOUT_MS.fast,
      }),
    );

    await expect(applyCodexProxy()).resolves.toBeUndefined();
    expect(adapter).toHaveBeenLastCalledWith(
      expect.objectContaining({
        method: "post",
        url: "/api/preferences/codex-proxy/apply",
        data: JSON.stringify({ confirmed: true }),
        timeout: HTTP_TIMEOUT_MS.runtime,
      }),
    );
  });

  it("bypasses the active desktop peer proxy when local is requested", async () => {
    const preferences = {
      language: "zh-CN" as const,
      resolvedLanguage: "zh-CN" as const,
      theme: "dark" as const,
    };
    const adapter = vi.fn(async (config: InternalAxiosRequestConfig) => ({
      config,
      data: config.url?.endsWith("/apply") ? "" : preferences,
      headers: config.url?.endsWith("/apply") ? {} : { "content-type": "application/json" },
      status: config.url?.endsWith("/apply") ? 204 : 200,
      statusText: "OK",
    }));
    apiClient.defaults.adapter = adapter as AxiosAdapter;
    selectDesktopPeer(desktopPeer({ targetId: "peer-1", status: "authorized" }));

    await fetchPreferences();
    expect(adapter).toHaveBeenLastCalledWith(
      expect.objectContaining({ url: "/local/remote-proxy/peer-1/api/preferences" }),
    );

    await fetchPreferences({ local: true });
    expect(adapter).toHaveBeenLastCalledWith(expect.objectContaining({ url: "/api/preferences" }));

    await updatePreferences({ theme: "dark" }, { local: true });
    expect(adapter).toHaveBeenLastCalledWith(expect.objectContaining({ url: "/api/preferences" }));

    await applyCodexProxy({ local: true });
    expect(adapter).toHaveBeenLastCalledWith(
      expect.objectContaining({ url: "/api/preferences/codex-proxy/apply" }),
    );
  });
});
