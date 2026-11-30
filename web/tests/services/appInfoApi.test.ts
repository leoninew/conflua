import type { AxiosAdapter, InternalAxiosRequestConfig } from "axios";
import { afterEach, describe, expect, it, vi } from "vitest";

import { HTTP_TIMEOUT_MS, apiClient } from "@/services/api";
import {
  DEFAULT_SESSION_NAME_MAX_LENGTH,
  fetchAppInfo,
  normalizeSessionNameMaxLength,
} from "@/services/appInfoApi";

describe("application information", () => {
  const originalAdapter = apiClient.defaults.adapter;

  afterEach(() => {
    apiClient.defaults.adapter = originalAdapter;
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
