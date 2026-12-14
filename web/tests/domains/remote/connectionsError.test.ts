import axios from "axios";
import type { AxiosAdapter, AxiosResponse, InternalAxiosRequestConfig } from "axios";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  buildUnreachableToastMessage,
  describePeerSwitchError,
  formatConnectionErrorBannerText,
  probeGateConnectionRetry,
  resolveFailedGateDeviceLabel,
  resolveSupportedConnectionErrorCode,
} from "@/domains/remote/connectionsError";
import { createAppI18n } from "@/i18n";
import { ApiClientError, apiClient } from "@/services/api";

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

describe("connectionsError", () => {
  beforeEach(() => {
    adapterMock.mockReset();
    originalAdapter = apiClient.defaults.adapter;
    apiClient.defaults.adapter = adapterMock as AxiosAdapter;
  });

  afterEach(() => {
    apiClient.defaults.adapter = originalAdapter;
  });

  it("recognizes supported error codes and formats device-aware messages", () => {
    const zh = createAppI18n("zh-CN");
    const t = (key: string, params?: Record<string, string | number>) =>
      zh.global.t(key, params ?? {});

    for (const code of [
      "invalid_device_routing",
      "device_offline",
      "device_not_found",
      "upstream_timeout",
      "network_error",
    ]) {
      expect(resolveSupportedConnectionErrorCode(code, undefined)).toBe(code);
    }
    expect(resolveSupportedConnectionErrorCode("unknown_code", undefined)).toBeUndefined();
    expect(resolveSupportedConnectionErrorCode(undefined, "upstream_timeout")).toBe(
      "upstream_timeout",
    );

    const label = resolveFailedGateDeviceLabel("pc-home-01", [
      { serverDeviceId: "pc-home-01", label: "Studio Mac", lastUsedAt: "2026-12-11T00:00:00Z" },
    ]);
    expect(label).toBe("Studio Mac");

    expect(formatConnectionErrorBannerText(t, "device_offline", label)).toBe(
      "目标设备 Studio Mac 不可达，请检查网络或地址，",
    );
    expect(formatConnectionErrorBannerText(t, "device_not_found", label)).toBe(
      "目标设备 Studio Mac 不可达，请检查网络或地址，",
    );
    expect(formatConnectionErrorBannerText(t, "upstream_timeout", label)).toBe(
      "目标设备 Studio Mac 不可达，请检查网络或地址，",
    );
    expect(formatConnectionErrorBannerText(t, "network_error", label)).toBe(
      "目标设备 Studio Mac 不可达，请检查网络或地址，",
    );
    expect(
      formatConnectionErrorBannerText(t, "device_offline", "https://conflua.preflite.cn"),
    ).toBe("目标设备不可达，请检查网络或地址，");
    expect(formatConnectionErrorBannerText(t, "invalid_device_routing", label)).toBe(
      zh.global.t("errors.invalid_device_routing"),
    );
    expect(buildUnreachableToastMessage(label)).toEqual({
      key: "remote.unreachableToast",
      params: { device: "Studio Mac" },
    });
    expect(buildUnreachableToastMessage("https://conflua.preflite.cn")).toEqual({
      key: "remote.unreachableToastGeneric",
    });
  });

  it("probes Gate connection retry outcomes cleanly", async () => {
    adapterMock.mockResolvedValueOnce(
      mockResponse({ state: "authorized", serverDeviceId: "pc-home-01" }),
    );
    await expect(probeGateConnectionRetry("pc-home-01")).resolves.toEqual({
      outcome: "authorized",
    });

    adapterMock.mockResolvedValueOnce(
      mockResponse({ state: "offline", serverDeviceId: "pc-home-01" }),
    );
    await expect(probeGateConnectionRetry("pc-home-01")).resolves.toEqual({
      outcome: "failed",
      errorCode: "device_offline",
    });

    const notFoundResp = mockResponse(
      { code: "device_not_found", error: "Missing", requestId: "req-404" },
      404,
    );
    adapterMock.mockRejectedValueOnce(
      new axios.AxiosError("Not Found", undefined, notFoundResp.config, undefined, notFoundResp),
    );
    await expect(probeGateConnectionRetry("pc-home-01")).resolves.toEqual({
      outcome: "failed",
      errorCode: "device_not_found",
    });

    adapterMock.mockRejectedValueOnce(new axios.AxiosError("Network Error", "ERR_NETWORK"));
    await expect(probeGateConnectionRetry("pc-home-01")).resolves.toEqual({
      outcome: "failed",
      errorCode: "network_error",
    });
  });

  it("preserves peer_device_changed guidance while falling back to unreachable messages", () => {
    expect(
      describePeerSwitchError(
        new ApiClientError("Device changed", "http_error", {
          code: "peer_device_changed",
          status: 409,
          requestId: "req-409",
        }),
        "Studio Mac",
      ),
    ).toEqual({
      key: "errors.peer_device_changed",
      requestId: "req-409",
    });

    expect(
      describePeerSwitchError(
        new ApiClientError("Peer offline", "http_error", {
          code: "peer_offline",
          status: 503,
        }),
        "Studio Mac",
      ),
    ).toEqual({
      key: "remote.unreachableToast",
      params: { device: "Studio Mac" },
    });

    expect(describePeerSwitchError(new Error("boom"), "https://192.168.1.10")).toEqual({
      key: "remote.unreachableToastGeneric",
    });
  });
});
