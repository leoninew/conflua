import axios from "axios";
import type { AxiosAdapter, AxiosResponse, InternalAxiosRequestConfig } from "axios";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import errorsFixture from "../../../gate/protocol/v1/fixtures/errors.json";
import pairingFixture from "../../../gate/protocol/v1/fixtures/pairing.json";
import { createAppI18n } from "@/i18n";
import { ApiClientError, apiClient, describeApiError } from "@/services/api";
import {
  CLIENT_DEVICE_LABEL_STORAGE_KEY,
  checkGateAccess,
  checkLanAccess,
  claimPairing,
  createPairing,
  defaultDeviceLabel,
  fetchPairingStatus,
  getDefaultSystemDeviceLabel,
  hasClientDeviceLabelControlCharacters,
  probeGateAccess,
  readClientDeviceLabel,
  writeClientDeviceLabel,
} from "@/services/pairingApi";
import {
  enableLanMode,
  INSTANCE_HEADER,
  resetRemoteContextForTest,
} from "@/services/remoteContext";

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

describe("pairingApi", () => {
  beforeEach(() => {
    resetRemoteContextForTest();
    adapterMock.mockReset();
    originalAdapter = apiClient.defaults.adapter;
    apiClient.defaults.adapter = adapterMock as AxiosAdapter;
  });

  afterEach(() => {
    apiClient.defaults.adapter = originalAdapter;
    resetRemoteContextForTest();
    vi.unstubAllGlobals();
  });

  it("prefers the Android shell deviceLabel in defaultDeviceLabel when available", () => {
    vi.stubGlobal("window", {
      __confluaAndroidShell: {
        getShellInfo: () =>
          JSON.stringify({
            apiVersion: 2,
            platform: "android",
            appVersion: "1.0.0",
            deviceLabel: "Conflua Android (Pixel 9)",
            activeHost: null,
            hostCount: 1,
            canScanQr: false,
          }),
      },
    });
    expect(defaultDeviceLabel()).toBe("Conflua Android (Pixel 9)");
  });

  it("persists client device label, enforces 64-char limit, prioritizes custom label, and restores default when cleared", () => {
    const entries = new Map<string, string>();
    vi.stubGlobal("window", {
      localStorage: {
        getItem: (key: string) => entries.get(key) ?? null,
        setItem: (key: string, value: string) => {
          entries.set(key, value);
        },
        removeItem: (key: string) => {
          entries.delete(key);
        },
      },
      __confluaAndroidShell: {
        getShellInfo: () =>
          JSON.stringify({
            apiVersion: 3,
            platform: "android",
            appVersion: "1.5.0",
            deviceLabel: "Conflua Android (Pixel 9)",
          }),
      },
    });

    expect(getDefaultSystemDeviceLabel()).toBe("Conflua Android (Pixel 9)");
    expect(readClientDeviceLabel()).toBeNull();
    expect(defaultDeviceLabel()).toBe("Conflua Android (Pixel 9)");

    // Saving a custom device label trims whitespace and overrides system default
    expect(writeClientDeviceLabel("  My Pixel Phone  ")).toBe("My Pixel Phone");
    expect(entries.get(CLIENT_DEVICE_LABEL_STORAGE_KEY)).toBe("My Pixel Phone");
    expect(readClientDeviceLabel()).toBe("My Pixel Phone");
    expect(defaultDeviceLabel()).toBe("My Pixel Phone");

    // Limits stored label to 64 characters
    const longLabel = "A".repeat(80);
    expect(writeClientDeviceLabel(longLabel)).toHaveLength(64);
    expect(readClientDeviceLabel()).toHaveLength(64);

    // Detects control characters
    expect(hasClientDeviceLabelControlCharacters("Phone\nOne")).toBe(true);
    expect(hasClientDeviceLabelControlCharacters("Phone One")).toBe(false);

    // Clearing to blank removes the storage key and falls back to system default
    expect(writeClientDeviceLabel("   ")).toBeNull();
    expect(entries.has(CLIENT_DEVICE_LABEL_STORAGE_KEY)).toBe(false);
    expect(readClientDeviceLabel()).toBeNull();
    expect(defaultDeviceLabel()).toBe("Conflua Android (Pixel 9)");
  });

  it.each(pairingFixture.accessResponses)(
    "decodes GET /gate/access fixture response state=$state",
    async (sample) => {
      adapterMock.mockResolvedValueOnce(mockResponse(sample));

      await expect(checkGateAccess(sample.instanceId)).resolves.toEqual(sample);
      const config = adapterMock.mock.calls[0][0] as InternalAxiosRequestConfig;
      expect(config.url).toBe("/gate/access");
      expect(config.method).toBe("get");
      expect(axios.AxiosHeaders.from(config.headers).get(INSTANCE_HEADER)).toBe(sample.instanceId);
    },
  );

  it("creates, polls, and claims pairing matching frozen fixtures", async () => {
    adapterMock
      .mockResolvedValueOnce(mockResponse(pairingFixture.createPairingResponse))
      .mockResolvedValueOnce(mockResponse(pairingFixture.pairingStatusSamples[0]))
      .mockResolvedValueOnce(mockResponse(pairingFixture.pairingStatusSamples[1]))
      .mockResolvedValueOnce(mockResponse(pairingFixture.claimPairingResponse));

    const created = await createPairing("pc-home-01", pairingFixture.createPairingRequest);
    expect(created).toEqual(pairingFixture.createPairingResponse);
    const postConfig = adapterMock.mock.calls[0][0] as InternalAxiosRequestConfig;
    expect(postConfig.url).toBe("/gate/pairing");
    expect(postConfig.method).toBe("post");
    expect(axios.AxiosHeaders.from(postConfig.headers).get(INSTANCE_HEADER)).toBe("pc-home-01");

    for (const expectedStatus of [
      pairingFixture.pairingStatusSamples[0],
      pairingFixture.pairingStatusSamples[1],
    ]) {
      const polled = await fetchPairingStatus("pc-home-01", created.requestId);
      expect(polled).toEqual(expectedStatus);
    }

    const claimed = await claimPairing("pc-home-01", created.requestId);
    expect(claimed).toEqual(pairingFixture.claimPairingResponse);
    const claimConfig = adapterMock.mock.calls[3][0] as InternalAxiosRequestConfig;
    expect(claimConfig.url).toBe(`/gate/pairing/${created.requestId}/claim`);
    expect(claimConfig.method).toBe("post");
    expect(axios.AxiosHeaders.from(claimConfig.headers).get(INSTANCE_HEADER)).toBe("pc-home-01");
  });

  it("probes /gate/access and distinguishes Gate responses from SPA HTML fallback", async () => {
    adapterMock.mockResolvedValueOnce(mockResponse(pairingFixture.accessResponses[1]));
    await expect(probeGateAccess("pc-home-01")).resolves.toEqual({
      available: true,
      access: pairingFixture.accessResponses[1],
    });

    const gateError = errorsFixture.errors.find(
      (item) => item.code === "invalid_instance_routing",
    )!;
    const gateErrResponse = mockResponse(gateError.body, gateError.httpStatus, {
      "content-type": "application/json",
      "X-Request-Id": gateError.body.requestId,
    });
    adapterMock.mockRejectedValueOnce(
      new axios.AxiosError(
        "Bad Request",
        undefined,
        gateErrResponse.config,
        undefined,
        gateErrResponse,
      ),
    );
    const probeError = await probeGateAccess();
    expect(probeError.available).toBe(true);
    if (probeError.available) {
      expect(probeError.error?.code).toBe("invalid_instance_routing");
    }

    adapterMock.mockResolvedValueOnce(
      mockResponse("<!doctype html><html></html>", 200, { "content-type": "text/html" }),
    );
    await expect(probeGateAccess()).resolves.toEqual({ available: false });
  });

  it("creates, polls and claims a LAN request on the same host without Gate headers", async () => {
    const instanceId = "pc-home-01";
    const access = { mode: "lan", instanceId, state: "unpaired" };
    adapterMock
      .mockResolvedValueOnce(mockResponse(access))
      .mockResolvedValueOnce(mockResponse(pairingFixture.createPairingResponse))
      .mockResolvedValueOnce(mockResponse(pairingFixture.pairingStatusSamples[1]))
      .mockResolvedValueOnce(mockResponse(pairingFixture.claimPairingResponse));
    expect(await checkLanAccess()).toEqual(access);
    enableLanMode(instanceId);
    const ticket = await createPairing(instanceId, { deviceLabel: "Phone" });
    expect(ticket.confirmCode).toMatch(/^\d{6}$/);
    await fetchPairingStatus(instanceId, ticket.requestId);
    await claimPairing(instanceId, ticket.requestId);
    const path = `/lan/pairing/${ticket.requestId}`;
    expect(
      adapterMock.mock.calls.map(([config]) => [
        config.method,
        config.url,
        config.headers.has(INSTANCE_HEADER),
      ]),
    ).toEqual([
      ["get", "/lan/access", false],
      ["post", "/lan/pairing", false],
      ["get", path, false],
      ["post", `${path}/claim`, false],
    ]);
  });

  it("localizes every frozen Gate error code from errors.json", async () => {
    const zh = createAppI18n("zh-CN");
    const en = createAppI18n("en");

    for (const fixtureError of errorsFixture.errors) {
      const headers: Record<string, string> = {
        "content-type": "application/json",
        "X-Request-Id": fixtureError.body.requestId,
        ...(fixtureError.headers ?? {}),
      };
      const response = mockResponse(fixtureError.body, fixtureError.httpStatus, headers);
      adapterMock.mockRejectedValueOnce(
        new axios.AxiosError("Gate Error", undefined, response.config, undefined, response),
      );

      const caught = await checkGateAccess("pc-home-01").catch((error: unknown) => error);
      expect(caught).toBeInstanceOf(ApiClientError);
      const apiError = caught as ApiClientError;
      expect(apiError.code).toBe(fixtureError.code);
      expect(apiError.status).toBe(fixtureError.httpStatus);
      expect(apiError.requestId).toBe(fixtureError.body.requestId);
      if (fixtureError.code === "pairing_rate_limited") {
        expect(apiError.retryAfter).toBe("30");
      }

      const descriptor = describeApiError(apiError, "errors.save");
      expect(descriptor.key).toBe(`errors.${fixtureError.code}`);
      expect(zh.global.t(descriptor.key)).not.toBe(descriptor.key);
      expect(en.global.t(descriptor.key)).not.toBe(descriptor.key);
    }
  });

  it("hydrates and syncs client device label via Android clientPreferences across origins", () => {
    const entries = new Map<string, string>();
    const nativeState = {
      synced: true,
      theme: "light",
      language: "zh-CN",
      autoReadAloud: false,
      deviceLabel: "My Fold",
    };
    const syncClientPreferences = vi.fn(
      (
        theme: string,
        language: string,
        _locale: string,
        autoReadAloud: boolean,
        deviceLabel: string,
      ) => {
        nativeState.theme = theme;
        nativeState.language = language;
        nativeState.autoReadAloud = autoReadAloud;
        nativeState.deviceLabel = deviceLabel;
      },
    );
    vi.stubGlobal("window", {
      localStorage: {
        getItem: (key: string) => entries.get(key) ?? null,
        setItem: (key: string, value: string) => {
          entries.set(key, value);
        },
        removeItem: (key: string) => {
          entries.delete(key);
        },
      },
      __confluaAndroidShell: {
        getShellInfo: () =>
          JSON.stringify({
            platform: "android",
            clientPreferences: nativeState,
          }),
        syncClientPreferences,
      },
    });

    try {
      expect(readClientDeviceLabel()).toBe("My Fold");
      expect(entries.get(CLIENT_DEVICE_LABEL_STORAGE_KEY)).toBe("My Fold");
      expect(writeClientDeviceLabel("Updated Phone")).toBe("Updated Phone");
      expect(syncClientPreferences).toHaveBeenLastCalledWith(
        "light",
        "zh-CN",
        "zh-CN",
        false,
        "Updated Phone",
      );
    } finally {
      vi.unstubAllGlobals();
    }
  });
});
