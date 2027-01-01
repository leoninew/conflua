import axios from "axios";
import type { AxiosAdapter, AxiosResponse, InternalAxiosRequestConfig } from "axios";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import errorsFixture from "../../../crates/conflua-protocol/fixtures/v1/errors.json";
import pairingFixture from "../../../crates/conflua-protocol/fixtures/v1/pairing.json";
import { createAppI18n } from "@/i18n";
import { ApiClientError, apiClient, describeApiError } from "@/services/api";
import {
  CLIENT_DEVICE_LABEL_STORAGE_KEY,
  attemptSilentDeviceAuth,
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
import { DEVICE_HEADER, enableLanMode, resetRemoteContextForTest } from "@/services/remoteContext";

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

      await expect(checkGateAccess(sample.serverDeviceId)).resolves.toEqual(sample);
      const config = adapterMock.mock.calls[0][0] as InternalAxiosRequestConfig;
      expect(config.url).toBe("/gate/access");
      expect(config.method).toBe("get");
      expect(axios.AxiosHeaders.from(config.headers).get(DEVICE_HEADER)).toBe(
        sample.serverDeviceId,
      );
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
    expect(axios.AxiosHeaders.from(postConfig.headers).get(DEVICE_HEADER)).toBe("pc-home-01");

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
    expect(axios.AxiosHeaders.from(claimConfig.headers).get(DEVICE_HEADER)).toBe("pc-home-01");
  });

  it("probes /gate/access and distinguishes Gate responses from SPA HTML fallback", async () => {
    adapterMock.mockResolvedValueOnce(mockResponse(pairingFixture.accessResponses[1]));
    await expect(probeGateAccess("pc-home-01")).resolves.toEqual({
      available: true,
      access: pairingFixture.accessResponses[1],
    });

    const gateError = errorsFixture.errors.find((item) => item.code === "invalid_device_routing")!;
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
      expect(probeError.error?.code).toBe("invalid_device_routing");
    }

    adapterMock.mockResolvedValueOnce(
      mockResponse("<!doctype html><html></html>", 200, { "content-type": "text/html" }),
    );
    await expect(probeGateAccess()).resolves.toEqual({ available: false });
  });

  it("creates, polls and claims a LAN request on the same host without Gate headers", async () => {
    const serverDeviceId = "pc-home-01";
    const access = { mode: "lan", serverDeviceId, state: "unpaired" };
    adapterMock
      .mockResolvedValueOnce(mockResponse(access))
      .mockResolvedValueOnce(mockResponse(pairingFixture.createPairingResponse))
      .mockResolvedValueOnce(mockResponse(pairingFixture.pairingStatusSamples[1]))
      .mockResolvedValueOnce(mockResponse(pairingFixture.claimPairingResponse));
    expect(await checkLanAccess()).toEqual(access);
    enableLanMode(serverDeviceId);
    const ticket = await createPairing(serverDeviceId, { deviceLabel: "Phone" });
    expect(ticket.confirmCode).toMatch(/^\d{6}$/);
    await fetchPairingStatus(serverDeviceId, ticket.requestId);
    await claimPairing(serverDeviceId, ticket.requestId);
    const path = `/lan/pairing/${ticket.requestId}`;
    expect(
      adapterMock.mock.calls.map(([config]) => [
        config.method,
        config.url,
        config.headers.has(DEVICE_HEADER),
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

  it("attaches Android V6 device identity proof to createPairing and keeps H5 payload unchanged", async () => {
    const signDevicePairingProof = vi.fn(
      (targetServerDeviceId: string, accessMode: string, issuedAt: string) =>
        JSON.stringify({
          deviceId: "and-9f8e7d6c5b4a3210",
          keyAlgorithm: "ecdsa-p256",
          publicKey: "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEpub",
          issuedAt,
          signature: `sig:${targetServerDeviceId}:${accessMode}`,
        }),
    );
    vi.stubGlobal("window", {
      __confluaAndroidShell: {
        getShellInfo: () =>
          JSON.stringify({
            apiVersion: 6,
            platform: "android",
            deviceLabel: "Pixel 9",
            devices: [],
          }),
        getDeviceIdentity: () =>
          JSON.stringify({
            deviceId: "and-9f8e7d6c5b4a3210",
            keyAlgorithm: "ecdsa-p256",
            publicKey: "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEpub",
          }),
        signDevicePairingProof,
      },
    });
    adapterMock.mockResolvedValueOnce(mockResponse(pairingFixture.createPairingResponse));

    await createPairing("pc-home-01", { deviceLabel: "Pixel 9" });
    const postConfig = adapterMock.mock.calls[0][0] as InternalAxiosRequestConfig;
    const sentBody =
      typeof postConfig.data === "string"
        ? (JSON.parse(postConfig.data) as Record<string, unknown>)
        : (postConfig.data as Record<string, unknown>);
    expect(sentBody).toEqual({
      deviceLabel: "Pixel 9",
      clientDeviceId: "and-9f8e7d6c5b4a3210",
      clientKeyAlgorithm: "ecdsa-p256",
      clientPublicKey: "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEpub",
      clientProof: "sig:pc-home-01:gate",
      clientProofIssuedAt: expect.stringMatching(/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}Z$/),
    });
    expect(signDevicePairingProof).toHaveBeenCalledWith(
      "pc-home-01",
      "gate",
      sentBody.clientProofIssuedAt,
    );

    // Pure H5 (no Android bridge) keeps original body unchanged
    vi.unstubAllGlobals();
    adapterMock.mockResolvedValueOnce(mockResponse(pairingFixture.createPairingResponse));
    await createPairing("pc-home-01", { deviceLabel: "Chrome Browser" });
    const h5Config = adapterMock.mock.calls[1][0] as InternalAxiosRequestConfig;
    const h5Body =
      typeof h5Config.data === "string"
        ? (JSON.parse(h5Config.data) as Record<string, unknown>)
        : (h5Config.data as Record<string, unknown>);
    expect(h5Body).toEqual({ deviceLabel: "Chrome Browser" });
  });

  it("performs silent device auth on Android V6 in Gate and LAN modes and returns false on errors", async () => {
    // Pure H5 skips network calls completely
    await expect(attemptSilentDeviceAuth("pc-home-01")).resolves.toBe(false);
    expect(adapterMock).not.toHaveBeenCalled();

    const signDeviceAuthChallenge = vi.fn(
      (challengeId: string, nonce: string, targetServerDeviceId: string, accessMode: string) =>
        JSON.stringify({
          deviceId: "and-9f8e7d6c5b4a3210",
          signature: `auth:${challengeId}:${nonce}:${targetServerDeviceId}:${accessMode}`,
        }),
    );
    vi.stubGlobal("window", {
      __confluaAndroidShell: {
        getShellInfo: () =>
          JSON.stringify({
            apiVersion: 6,
            platform: "android",
            devices: [],
          }),
        getDeviceIdentity: () =>
          JSON.stringify({
            deviceId: "and-9f8e7d6c5b4a3210",
            keyAlgorithm: "ecdsa-p256",
            publicKey: "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEpub",
          }),
        signDeviceAuthChallenge,
      },
    });

    // 1) Gate mode success
    adapterMock
      .mockResolvedValueOnce(
        mockResponse({
          challengeId: "chl_gate_1",
          nonce: "nonce_gate_1",
          serverDeviceId: "pc-home-01",
          expiresAt: "2026-12-12T11:45:30Z",
        }),
      )
      .mockResolvedValueOnce(
        mockResponse({
          status: "authorized",
          serverDeviceId: "pc-home-01",
          grantId: "grant-gate-1",
        }),
      );
    await expect(attemptSilentDeviceAuth("pc-home-01")).resolves.toBe(true);
    expect(adapterMock.mock.calls[0][0].url).toBe("/gate/auth/challenge");
    expect(axios.AxiosHeaders.from(adapterMock.mock.calls[0][0].headers).get(DEVICE_HEADER)).toBe(
      "pc-home-01",
    );
    expect(adapterMock.mock.calls[1][0].url).toBe("/gate/auth/exchange");
    expect(signDeviceAuthChallenge).toHaveBeenCalledWith(
      "chl_gate_1",
      "nonce_gate_1",
      "pc-home-01",
      "gate",
    );

    // 2) LAN mode success
    adapterMock.mockReset();
    enableLanMode("pc-home-01");
    adapterMock
      .mockResolvedValueOnce(
        mockResponse({
          challengeId: "chl_lan_1",
          nonce: "nonce_lan_1",
          serverDeviceId: "pc-home-01",
          expiresAt: "2026-12-12T11:45:30Z",
        }),
      )
      .mockResolvedValueOnce(
        mockResponse({
          status: "authorized",
          serverDeviceId: "pc-home-01",
          grantId: "grant-lan-1",
        }),
      );
    await expect(attemptSilentDeviceAuth("pc-home-01")).resolves.toBe(true);
    expect(adapterMock.mock.calls[0][0].url).toBe("/lan/auth/challenge");
    expect(axios.AxiosHeaders.from(adapterMock.mock.calls[0][0].headers).has(DEVICE_HEADER)).toBe(
      false,
    );
    expect(adapterMock.mock.calls[1][0].url).toBe("/lan/auth/exchange");

    // 3) Graceful fallback to false on 401/404/405/410 and network errors
    resetRemoteContextForTest();
    for (const status of [401, 404, 405, 410]) {
      const resp = mockResponse(
        { code: "device_not_trusted", error: "Not trusted", requestId: `req-${status}` },
        status,
      );
      adapterMock.mockRejectedValueOnce(
        new axios.AxiosError("Err", undefined, resp.config, undefined, resp),
      );
      await expect(attemptSilentDeviceAuth("pc-home-01")).resolves.toBe(false);
    }
    adapterMock.mockRejectedValueOnce(new axios.AxiosError("Network Error"));
    await expect(attemptSilentDeviceAuth("pc-home-01")).resolves.toBe(false);
  });
});
