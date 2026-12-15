import { describe, expect, it } from "vitest";

import {
  resolveLocalConnectionAddresses,
  type LocalConnectionAddressSnapshot,
} from "@/domains/remote/localConnectionAddresses";

function makeSnapshot(
  overrides: Partial<LocalConnectionAddressSnapshot> = {},
): LocalConnectionAddressSnapshot {
  return {
    lan: {
      enabled: true,
      status: "listening",
      lastError: null,
      selectedHost: "192.168.1.20",
      addresses: [
        { host: "192.168.1.20", label: "WLAN" },
        { host: "10.0.0.5", label: "Ethernet" },
      ],
      pairingUrl: "http://192.168.1.20:9082/",
    },
    config: {
      enabled: true,
      gateUrl: "https://conflua.preflite.cn",
      serverDeviceId: "work-pc",
      pairingUrl: "https://conflua.preflite.cn/remote/pair?device=work-pc",
    },
    connectionStatus: "connected",
    lastError: null,
    ...overrides,
  };
}

describe("resolveLocalConnectionAddresses", () => {
  it("returns offline disabled LAN and GATE views when snapshot is missing", () => {
    expect(resolveLocalConnectionAddresses(null)).toEqual({
      lan: {
        status: "disabled",
        liveState: "offline",
        url: null,
        error: null,
        unavailableReason: "disabled",
      },
      gate: {
        status: "disabled",
        liveState: "offline",
        url: null,
        error: null,
        unavailableReason: "disabled",
      },
    });
  });

  it("maps active LAN listening and GATE connected states to online with trimmed URLs", () => {
    const resolved = resolveLocalConnectionAddresses(makeSnapshot());

    expect(resolved.lan).toEqual({
      status: "listening",
      liveState: "online",
      url: "http://192.168.1.20:9082",
      error: null,
      unavailableReason: null,
    });
    expect(resolved.gate).toEqual({
      status: "connected",
      liveState: "online",
      url: "https://conflua.preflite.cn/remote/pair?device=work-pc",
      error: null,
      unavailableReason: null,
    });
  });

  it("classifies LAN disabled, no_adapter, error, and not_listening states", () => {
    const disabled = resolveLocalConnectionAddresses(
      makeSnapshot({
        lan: {
          enabled: false,
          status: "disabled",
          lastError: null,
          selectedHost: null,
          addresses: [{ host: "192.168.1.20", label: "WLAN" }],
          pairingUrl: null,
        },
      }),
    );
    expect(disabled.lan).toMatchObject({
      status: "disabled",
      liveState: "offline",
      url: null,
      unavailableReason: "disabled",
    });

    const noAdapter = resolveLocalConnectionAddresses(
      makeSnapshot({
        lan: {
          enabled: true,
          status: "listening",
          lastError: null,
          selectedHost: null,
          addresses: [],
          pairingUrl: null,
        },
      }),
    );
    expect(noAdapter.lan).toMatchObject({
      status: "listening",
      liveState: "offline",
      url: null,
      unavailableReason: "no_adapter",
    });

    const errored = resolveLocalConnectionAddresses(
      makeSnapshot({
        lan: {
          enabled: true,
          status: "error",
          lastError: "Port 9082 is already in use",
          selectedHost: "192.168.1.20",
          addresses: [{ host: "192.168.1.20", label: "WLAN" }],
          pairingUrl: null,
        },
      }),
    );
    expect(errored.lan).toMatchObject({
      status: "error",
      liveState: "error",
      url: null,
      error: "Port 9082 is already in use",
      unavailableReason: "error",
    });

    const notListening = resolveLocalConnectionAddresses(
      makeSnapshot({
        lan: {
          enabled: true,
          status: "disabled",
          lastError: null,
          selectedHost: "192.168.1.20",
          addresses: [{ host: "192.168.1.20", label: "WLAN" }],
          pairingUrl: null,
        },
      }),
    );
    expect(notListening.lan).toMatchObject({
      status: "disabled",
      liveState: "offline",
      url: null,
      unavailableReason: "not_listening",
    });
  });

  it("maps connecting GATE state and builds fallback pairing URL when direct pairingUrl is absent", () => {
    const resolved = resolveLocalConnectionAddresses(
      makeSnapshot({
        config: {
          enabled: true,
          gateUrl: "https://gate.example.com:8443/",
          serverDeviceId: "lab device",
          pairingUrl: null,
        },
        connectionStatus: "connecting",
        lastError: null,
      }),
    );

    expect(resolved.gate).toEqual({
      status: "connecting",
      liveState: "connecting",
      url: "https://gate.example.com:8443/remote/pair?device=lab%20device",
      error: null,
      unavailableReason: null,
    });
  });

  it("classifies GATE disabled, disconnected, auth_error, and unconfigured error states", () => {
    const disabled = resolveLocalConnectionAddresses(
      makeSnapshot({
        config: {
          enabled: false,
          gateUrl: "https://conflua.preflite.cn",
          serverDeviceId: "work-pc",
          pairingUrl: "https://conflua.preflite.cn/remote/pair?device=work-pc",
        },
        connectionStatus: "disabled",
        lastError: null,
      }),
    );
    expect(disabled.gate).toEqual({
      status: "disabled",
      liveState: "offline",
      url: null,
      error: null,
      unavailableReason: "disabled",
    });

    const disconnected = resolveLocalConnectionAddresses(
      makeSnapshot({
        connectionStatus: "disconnected",
        lastError: null,
      }),
    );
    expect(disconnected.gate).toMatchObject({
      status: "disconnected",
      liveState: "offline",
      url: "https://conflua.preflite.cn/remote/pair?device=work-pc",
      unavailableReason: null,
    });

    const authError = resolveLocalConnectionAddresses(
      makeSnapshot({
        connectionStatus: "auth_error",
        lastError: "Invalid secret",
      }),
    );
    expect(authError.gate).toMatchObject({
      status: "auth_error",
      liveState: "error",
      error: "Invalid secret",
    });

    const unconfiguredWithError = resolveLocalConnectionAddresses(
      makeSnapshot({
        config: {
          enabled: true,
          gateUrl: "",
          serverDeviceId: "",
          pairingUrl: null,
        },
        connectionStatus: "error",
        lastError: "Tunnel handshake failed",
      }),
    );
    expect(unconfiguredWithError.gate).toEqual({
      status: "error",
      liveState: "error",
      url: null,
      error: "Tunnel handshake failed",
      unavailableReason: "unconfigured",
    });
  });
});
