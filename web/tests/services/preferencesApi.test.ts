import type { AxiosAdapter, InternalAxiosRequestConfig } from "axios";
import { afterEach, describe, expect, it, vi } from "vitest";

import { HTTP_TIMEOUT_MS, apiClient } from "@/services/api";
import { applyCodexProxy, fetchPreferences, updatePreferences } from "@/services/preferencesApi";

describe("preferences API", () => {
  const originalAdapter = apiClient.defaults.adapter;

  afterEach(() => {
    apiClient.defaults.adapter = originalAdapter;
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
});
