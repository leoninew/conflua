import { describe, expect, it } from "vitest";
import {
  buildSettingsDeviceGroups,
  resolveEndpointShareUrl,
  type SettingsDeviceEndpoint,
} from "@/domains/settings/settingsDeviceGroups";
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
  it("preserves local self row and flattens multi-channel devices into adjacent cards with LAN first", () => {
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
    expect(groups).toHaveLength(4);
    expect(groups[0]).toMatchObject({ kind: "local", id: "__local__" });
    expect(groups[1]).toMatchObject({
      kind: "single",
      id: "peer-1",
      label: "Office Box",
      endpointCount: 1,
      endpoint: {
        id: "peer-1",
        icon: "network",
        mode: "lan",
        address: "10.126.126.4:9082",
      },
    });
    expect(groups[2]).toMatchObject({
      kind: "single",
      id: "peer-2-lan",
      label: "dev-workstation",
      endpointCount: 2,
      endpoint: {
        id: "peer-2-lan",
        icon: "network",
        mode: "lan",
        address: "10.126.126.2:9082",
      },
    });
    expect(groups[3]).toMatchObject({
      kind: "single",
      id: "peer-2-gate",
      label: "dev-workstation",
      endpointCount: 2,
      endpoint: {
        id: "peer-2-gate",
        icon: "globe",
        mode: "gate",
        address: "conflua.preflite.cn",
      },
    });
  });

  it("never merges devices missing serverDeviceId", () => {
    const a = makeDeviceRow({ id: "a", label: "A", serverDeviceId: undefined });
    const b = makeDeviceRow({ id: "b", label: "B", serverDeviceId: "  " });
    const groups = buildSettingsDeviceGroups([a, b]);
    expect(groups.map((g) => [g.kind, g.id])).toEqual([
      ["single", "a"],
      ["single", "b"],
    ]);
  });
});

describe("resolveEndpointShareUrl", () => {
  function makeEndpoint(
    mode: "lan" | "gate",
    deviceOverrides: Partial<UnifiedDeviceRow> = {},
  ): SettingsDeviceEndpoint {
    const device = makeDeviceRow({
      channels: [
        {
          id: "ch-1",
          mode,
          origin:
            mode === "lan"
              ? "http://10.126.126.2:9082/?token=secret#frag"
              : "https://conflua.preflite.cn/?token=secret",
          title: "",
          active: false,
          authorized: true,
        },
      ],
      ...deviceOverrides,
    });
    return {
      id: device.id,
      device,
      icon: mode === "lan" ? "network" : "globe",
      mode,
      address: mode === "lan" ? "10.126.126.2:9082" : "conflua.preflite.cn",
    };
  }

  it("returns normalized LAN origin without query or trailing slash", () => {
    expect(resolveEndpointShareUrl(makeEndpoint("lan"))).toBe("http://10.126.126.2:9082");
  });

  it("returns canonical gateway pairing URL when serverDeviceId is present", () => {
    expect(resolveEndpointShareUrl(makeEndpoint("gate", { serverDeviceId: "dev box/01" }))).toBe(
      "https://conflua.preflite.cn/remote/pair?device=dev%20box%2F01",
    );
  });

  it("returns null for gateway endpoints missing serverDeviceId", () => {
    expect(resolveEndpointShareUrl(makeEndpoint("gate", { serverDeviceId: undefined }))).toBeNull();
    expect(resolveEndpointShareUrl(makeEndpoint("gate", { serverDeviceId: "   " }))).toBeNull();
  });

  it("returns null for revoked endpoints and unsafe origins", () => {
    expect(resolveEndpointShareUrl(makeEndpoint("lan", { statusBadge: "revoked" }))).toBeNull();
    expect(resolveEndpointShareUrl(makeEndpoint("gate", { statusBadge: "revoked" }))).toBeNull();
    expect(
      resolveEndpointShareUrl(
        makeEndpoint("lan", {
          channels: [
            {
              id: "ch-ftp",
              mode: "lan",
              origin: "ftp://10.126.126.2:21",
              title: "",
              active: false,
              authorized: true,
            },
          ],
        }),
      ),
    ).toBeNull();
    expect(
      resolveEndpointShareUrl(
        makeEndpoint("lan", {
          channels: [
            {
              id: "ch-cred",
              mode: "lan",
              origin: "http://user:pass@10.126.126.2:9082",
              title: "",
              active: false,
              authorized: true,
            },
          ],
        }),
      ),
    ).toBeNull();
  });
});
