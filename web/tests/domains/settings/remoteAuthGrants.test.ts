import { describe, expect, it } from "vitest";

import { aggregateDeviceGrants, resolveGrantDeviceIcon } from "@/domains/settings/remoteAuthGrants";
import type { DeviceGrantItem } from "@/services/remoteAccessBridge";

function makeGrant(overrides: Partial<DeviceGrantItem> = {}): DeviceGrantItem {
  return {
    accessMode: "gate",
    grantId: "grant-1",
    serverDeviceId: "pc-home-01",
    deviceLabel: "Pixel 9",
    fingerprint: "abcdef0123456789",
    clientDeviceId: null,
    createdAt: "2026-12-12T10:00:00Z",
    firstUsedAt: null,
    lastSeenAt: null,
    revokedAt: null,
    status: "active",
    ...overrides,
  };
}

describe("aggregateDeviceGrants", () => {
  it("aggregates active grants sharing a non-empty clientDeviceId across LAN and Gate", () => {
    const grants: DeviceGrantItem[] = [
      makeGrant({
        grantId: "grant-gate",
        accessMode: "gate",
        deviceLabel: "Pixel 9",
        clientDeviceId: "and-9f8e7d6c5b4a3210",
        createdAt: "2026-12-12T11:00:00Z",
        firstUsedAt: "2026-12-12T11:01:00Z",
        lastSeenAt: "2026-12-12T12:30:00Z",
      }),
      makeGrant({
        grantId: "grant-lan",
        accessMode: "lan",
        deviceLabel: "Pixel 9 Studio",
        clientDeviceId: "and-9f8e7d6c5b4a3210",
        createdAt: "2026-12-12T09:00:00Z",
        firstUsedAt: "2026-12-12T09:05:00Z",
        lastSeenAt: "2026-12-12T10:00:00Z",
      }),
    ];

    expect(aggregateDeviceGrants(grants)).toEqual([
      {
        key: "device:and-9f8e7d6c5b4a3210:active",
        clientDeviceId: "and-9f8e7d6c5b4a3210",
        revokeGrantId: "grant-gate",
        grantIds: ["grant-gate", "grant-lan"],
        accessModes: ["lan", "gate"],
        deviceLabel: "Pixel 9",
        fingerprint: "abcdef0123456789",
        createdAt: "2026-12-12T09:00:00Z",
        lastSeenAt: "2026-12-12T12:30:00Z",
        status: "active",
      },
    ]);
  });

  it("uses latest label and firstUsedAt fallback when lastSeenAt is null", () => {
    const grants: DeviceGrantItem[] = [
      makeGrant({
        grantId: "grant-lan",
        accessMode: "lan",
        deviceLabel: "Old Phone",
        clientDeviceId: "and-device-1",
        createdAt: "2026-12-12T08:00:00Z",
        firstUsedAt: "2026-12-12T08:05:00Z",
        lastSeenAt: null,
      }),
      makeGrant({
        grantId: "grant-gate",
        accessMode: "gate",
        deviceLabel: "Renamed Phone",
        clientDeviceId: "and-device-1",
        createdAt: "2026-12-12T09:00:00Z",
        firstUsedAt: "2026-12-12T09:10:00Z",
        lastSeenAt: null,
      }),
    ];

    const [device] = aggregateDeviceGrants(grants);
    expect(device.deviceLabel).toBe("Renamed Phone");
    expect(device.createdAt).toBe("2026-12-12T08:00:00Z");
    expect(device.lastSeenAt).toBe("2026-12-12T09:10:00Z");
  });

  it("keeps legacy/browser grants without clientDeviceId as separate rows", () => {
    const grants: DeviceGrantItem[] = [
      makeGrant({
        grantId: "browser-gate",
        accessMode: "gate",
        deviceLabel: "Chrome Browser",
        fingerprint: "same-fp",
        clientDeviceId: null,
      }),
      makeGrant({
        grantId: "browser-lan",
        accessMode: "lan",
        deviceLabel: "Chrome Browser",
        fingerprint: "same-fp",
        clientDeviceId: null,
      }),
    ];

    const result = aggregateDeviceGrants(grants);
    expect(result).toHaveLength(2);
    expect(result.map((item) => [item.key, item.accessModes, item.clientDeviceId])).toEqual([
      ["browser-gate", ["gate"], null],
      ["browser-lan", ["lan"], null],
    ]);
  });

  it("keeps active and revoked grants separate for the same clientDeviceId", () => {
    const grants: DeviceGrantItem[] = [
      makeGrant({
        grantId: "old-revoked",
        accessMode: "lan",
        clientDeviceId: "and-repaired",
        status: "revoked",
        revokedAt: "2026-12-12T07:00:00Z",
      }),
      makeGrant({
        grantId: "new-active-lan",
        accessMode: "lan",
        clientDeviceId: "and-repaired",
        status: "active",
      }),
      makeGrant({
        grantId: "new-active-gate",
        accessMode: "gate",
        clientDeviceId: "and-repaired",
        status: "active",
      }),
    ];

    const result = aggregateDeviceGrants(grants);
    expect(result).toHaveLength(2);
    expect(result[0]).toMatchObject({
      key: "device:and-repaired:revoked",
      status: "revoked",
      accessModes: ["lan"],
    });
    expect(result[1]).toMatchObject({
      key: "device:and-repaired:active",
      status: "active",
      accessModes: ["lan", "gate"],
      revokeGrantId: "new-active-lan",
    });
  });

  it("maps device labels to smartphone, desktop monitor, or fallback cloud icon", () => {
    expect(resolveGrantDeviceIcon("Conflua Android from V2507A")).toBe("smartphone");
    expect(resolveGrantDeviceIcon("My iPhone 16")).toBe("smartphone");
    expect(resolveGrantDeviceIcon("Conflua Desktop from dev-workstation")).toBe("monitor");
    expect(resolveGrantDeviceIcon("Chrome Browser")).toBe("monitor-cloud");
  });
});
