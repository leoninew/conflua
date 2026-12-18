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
      lanItems: [],
      gate: {
        status: "disabled",
        liveState: "offline",
        url: null,
        error: null,
        unavailableReason: "disabled",
      },
      gateItems: [],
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
    expect(resolved.lanItems).toEqual([
      {
        host: "192.168.1.20",
        label: "WLAN",
        url: "http://192.168.1.20:9082",
        liveState: "online",
        status: "listening",
        error: null,
      },
    ]);
    expect(resolved.gate).toEqual({
      status: "connected",
      liveState: "online",
      url: "https://conflua.preflite.cn/remote/pair?device=work-pc",
      error: null,
      unavailableReason: null,
    });
    expect(resolved.gateItems).toEqual([
      {
        id: "https://conflua.preflite.cn",
        label: "",
        url: "https://conflua.preflite.cn/remote/pair?device=work-pc",
        liveState: "online",
        status: "connected",
        error: null,
      },
    ]);
  });

  it("builds multi-adapter lanItems with per-adapter liveState and excludes disabled or empty adapters", () => {
    const resolved = resolveLocalConnectionAddresses(
      makeSnapshot({
        lan: {
          enabled: true,
          status: "listening",
          lastError: null,
          selectedHost: "192.168.1.20",
          enabledInterfaces: ["192.168.1.20", "10.0.0.5", "172.16.0.9"],
          addresses: [
            {
              host: "192.168.1.20",
              label: "WLAN",
              url: "http://192.168.1.20:9082/",
              preferred: true,
              enabled: true,
              listening: true,
              isVirtual: false,
              error: null,
            },
            {
              host: "10.0.0.5",
              label: "Ethernet",
              url: "http://10.0.0.5:9082",
              preferred: false,
              enabled: true,
              listening: false,
              isVirtual: false,
              error: "Bind failed",
            },
            {
              host: "172.16.0.9",
              label: "USB LAN",
              url: "http://172.16.0.9:9082",
              preferred: false,
              enabled: true,
              listening: false,
              isVirtual: false,
              error: null,
            },
            {
              host: "",
              label: "Offline NIC",
              url: "",
              preferred: false,
              enabled: true,
              listening: false,
              isVirtual: false,
              error: null,
            },
            {
              host: "192.168.56.1",
              label: "VirtualBox",
              url: "http://192.168.56.1:9082",
              preferred: false,
              enabled: false,
              listening: false,
              isVirtual: true,
              error: null,
            },
          ],
          pairingUrl: "http://192.168.1.20:9082",
        },
      }),
    );

    expect(resolved.lanItems).toEqual([
      {
        host: "192.168.1.20",
        label: "WLAN",
        url: "http://192.168.1.20:9082",
        liveState: "online",
        status: "listening",
        error: null,
      },
      {
        host: "10.0.0.5",
        label: "Ethernet",
        url: "http://10.0.0.5:9082",
        liveState: "error",
        status: "error",
        error: "Bind failed",
      },
      {
        host: "172.16.0.9",
        label: "USB LAN",
        url: "http://172.16.0.9:9082",
        liveState: "offline",
        status: "disabled",
        error: null,
      },
    ]);

    const allDisabled = resolveLocalConnectionAddresses(
      makeSnapshot({
        lan: {
          enabled: true,
          status: "disabled",
          lastError: null,
          selectedHost: null,
          enabledInterfaces: [],
          addresses: [
            {
              host: "192.168.1.20",
              label: "WLAN",
              url: "http://192.168.1.20:9082",
              preferred: true,
              enabled: false,
              listening: false,
              isVirtual: false,
              error: null,
            },
          ],
          pairingUrl: null,
        },
      }),
    );
    expect(allDisabled.lanItems).toEqual([]);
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
    expect(unconfiguredWithError.gateItems).toEqual([]);
  });

  it("builds multi-gateway gateItems with per-gateway status, fallback URLs, and excludes disabled entries", () => {
    const resolved = resolveLocalConnectionAddresses(
      makeSnapshot({
        gateways: [
          {
            id: "gw-1",
            label: "Default Gate",
            url: "https://conflua.preflite.cn",
            enabled: true,
            connectionStatus: "connected",
            lastError: null,
            connectedAt: "2026-12-18T12:00:00Z",
            pairingUrl: "https://conflua.preflite.cn/remote/pair?device=work-pc",
          },
          {
            id: "gw-2",
            label: "Corp Gate",
            url: "https://gate.corp.example/",
            enabled: true,
            connectionStatus: "connecting",
            lastError: null,
            connectedAt: null,
            pairingUrl: null,
          },
          {
            id: "gw-3",
            label: "Lab Gate",
            url: "https://gate.lab.example",
            enabled: true,
            connectionStatus: "auth_error",
            lastError: "Invalid device secret",
            connectedAt: null,
            pairingUrl: "https://gate.lab.example/remote/pair?device=work-pc",
          },
          {
            id: "gw-4",
            label: "Backup Gate",
            url: "https://gate.backup.example",
            enabled: false,
            connectionStatus: "disabled",
            lastError: null,
            connectedAt: null,
            pairingUrl: null,
          },
        ],
      }),
    );

    expect(resolved.gateItems).toEqual([
      {
        id: "gw-1",
        label: "Default Gate",
        url: "https://conflua.preflite.cn/remote/pair?device=work-pc",
        liveState: "online",
        status: "connected",
        error: null,
      },
      {
        id: "gw-2",
        label: "Corp Gate",
        url: "https://gate.corp.example/remote/pair?device=work-pc",
        liveState: "connecting",
        status: "connecting",
        error: null,
      },
      {
        id: "gw-3",
        label: "Lab Gate",
        url: "https://gate.lab.example/remote/pair?device=work-pc",
        liveState: "error",
        status: "auth_error",
        error: "Invalid device secret",
      },
    ]);

    const allDisabled = resolveLocalConnectionAddresses(
      makeSnapshot({
        config: {
          enabled: false,
          gateUrl: "",
          serverDeviceId: "work-pc",
          pairingUrl: null,
        },
        gateways: [
          {
            id: "gw-1",
            label: "Default Gate",
            url: "https://conflua.preflite.cn",
            enabled: false,
            connectionStatus: "disabled",
            lastError: null,
            pairingUrl: null,
          },
        ],
        connectionStatus: "disabled",
      }),
    );
    expect(allDisabled.gateItems).toEqual([]);
  });
});
