import { describe, expect, it } from "vitest";
import { buildSettingsDeviceGroups } from "@/domains/settings/settingsDeviceGroups";
import type { UnifiedDeviceRow } from "@/domains/settings/unifiedDeviceTypes";

function makeDeviceRow(overrides: Partial<UnifiedDeviceRow>): UnifiedDeviceRow {
  return {
    id: "row-1",
    label: "Workstation",
    icon: "monitor-cloud",
    isLocalSelf: false,
    channels: [
      {
        id: "row-1",
        mode: "lan",
        origin: "http://10.126.126.2:9082",
        title: "http://10.126.126.2:9082",
        active: false,
        authorized: true,
      },
    ],
    address: "http://10.126.126.2:9082",
    isCurrent: false,
    canSwitch: true,
    canRefresh: true,
    canRename: true,
    canRemove: true,
    removeDisabled: false,
    statusBadge: "authorized",
    liveStatus: "online",
    source: "local-peer",
    serverDeviceId: "workstation-1",
    ...overrides,
  };
}

describe("buildSettingsDeviceGroups", () => {
  it("preserves local self row, keeps single-channel devices standalone, and groups multi-channel devices with LAN first", () => {
    const localSelf = makeDeviceRow({
      id: "__local__",
      label: "DESKTOP-LOCAL",
      icon: "monitor",
      isLocalSelf: true,
      channels: [],
      address: "本机",
      source: "local-self",
      serverDeviceId: undefined,
    });
    const singleLan = makeDeviceRow({
      id: "peer-1",
      label: "Office Box",
      serverDeviceId: "office-box",
      channels: [
        {
          id: "peer-1",
          mode: "lan",
          origin: "http://10.126.126.4:9082",
          title: "http://10.126.126.4:9082",
          active: false,
          authorized: true,
        },
      ],
      address: "http://10.126.126.4:9082",
    });
    const multiGate = makeDeviceRow({
      id: "peer-2-gate",
      label: "dev-workstation",
      serverDeviceId: "dev-workstation-vnf5pz8c",
      channels: [
        {
          id: "peer-2-gate",
          mode: "gate",
          origin: "https://conflua.preflite.cn",
          title: "https://conflua.preflite.cn · dev-workstation-vnf5pz8c",
          active: false,
          authorized: true,
        },
      ],
      address: "https://conflua.preflite.cn · dev-workstation-vnf5pz8c",
    });
    const multiLan = makeDeviceRow({
      id: "peer-2-lan",
      label: "dev-workstation",
      serverDeviceId: "dev-workstation-vnf5pz8c",
      channels: [
        {
          id: "peer-2-lan",
          mode: "lan",
          origin: "http://10.126.126.2:9082",
          title: "http://10.126.126.2:9082",
          active: true,
          authorized: true,
        },
      ],
      address: "http://10.126.126.2:9082",
      isCurrent: true,
    });

    const groups = buildSettingsDeviceGroups([localSelf, singleLan, multiGate, multiLan]);
    expect(groups).toHaveLength(3);
    expect(groups[0]).toMatchObject({ kind: "local", id: "__local__" });
    expect(groups[1]).toMatchObject({
      kind: "single",
      id: "device:office-box",
      label: "Office Box",
      endpoint: {
        id: "peer-1",
        icon: "network",
        mode: "lan",
        address: "10.126.126.4:9082",
      },
    });
    expect(groups[2]).toMatchObject({
      kind: "multi",
      id: "device:dev-workstation-vnf5pz8c",
      label: "dev-workstation",
    });
    if (groups[2].kind === "multi") {
      expect(groups[2].endpoints.map((ep) => [ep.id, ep.icon, ep.address])).toEqual([
        ["peer-2-lan", "network", "10.126.126.2:9082"],
        ["peer-2-gate", "globe", "conflua.preflite.cn"],
      ]);
    }
  });

  it("never merges devices missing serverDeviceId", () => {
    const a = makeDeviceRow({ id: "a", label: "A", serverDeviceId: undefined });
    const b = makeDeviceRow({ id: "b", label: "B", serverDeviceId: "  " });
    const groups = buildSettingsDeviceGroups([a, b]);
    expect(groups.map((g) => [g.kind, g.id])).toEqual([
      ["single", "row:a"],
      ["single", "row:b"],
    ]);
  });
});
