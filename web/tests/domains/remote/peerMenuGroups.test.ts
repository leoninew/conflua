import { describe, expect, it } from "vitest";
import {
  buildPeerMenuGroups,
  countHiddenOfflinePeerDevices,
  formatCompactPeerAddress,
  peerModeIcon,
} from "@/domains/remote/peerMenuGroups";
import { desktopPeer } from "../../fixtures/desktopPeer";

describe("peerMenuGroups", () => {
  it("maps local, lan, and gate modes to distinct icons", () => {
    expect(peerModeIcon()).toBe("monitor");
    expect(peerModeIcon(null)).toBe("monitor");
    expect(peerModeIcon("lan")).toBe("network");
    expect(peerModeIcon("gate")).toBe("globe");
  });

  it("formats compact endpoint addresses without protocol or trailing slash", () => {
    expect(formatCompactPeerAddress("http://10.126.126.2:9082/")).toBe("10.126.126.2:9082");
    expect(formatCompactPeerAddress("https://conflua.preflite.cn/remote?device=abc")).toBe(
      "conflua.preflite.cn/remote",
    );
  });

  it("groups endpoints by serverDeviceId, orders LAN before Gate, and tracks active & status", () => {
    const singleLan = desktopPeer({
      targetId: "peer-lan-only",
      label: "Office Box",
      mode: "lan",
      baseUrl: "http://10.126.126.4:9082",
      serverDeviceId: "office-box-1",
    });
    const multiGate = desktopPeer({
      targetId: "peer-multi-gate",
      label: "Workstation",
      mode: "gate",
      baseUrl: "https://conflua.preflite.cn",
      serverDeviceId: "workstation-1",
      status: "unpaired",
    });
    const multiLan = desktopPeer({
      targetId: "peer-multi-lan",
      label: "Workstation",
      mode: "lan",
      baseUrl: "http://10.126.126.2:9082",
      serverDeviceId: "workstation-1",
    });

    const groups = buildPeerMenuGroups([singleLan, multiGate, multiLan], "peer-multi-gate", {
      "peer-lan-only": "online",
      "peer-multi-lan": "online",
      "peer-multi-gate": "checking",
    });

    expect(groups).toHaveLength(2);
    expect(groups[0]).toMatchObject({
      id: "device:office-box-1",
      label: "Office Box",
      hasActiveEndpoint: false,
    });
    expect(groups[0].endpoints).toHaveLength(1);
    expect(groups[0].endpoints[0]).toMatchObject({
      id: "peer-lan-only",
      icon: "network",
      address: "10.126.126.4:9082",
      isActive: false,
      liveStatus: "online",
      statusBadge: undefined,
    });

    expect(groups[1]).toMatchObject({
      id: "device:workstation-1",
      label: "Workstation",
      hasActiveEndpoint: true,
    });
    expect(groups[1].endpoints.map((ep) => ep.id)).toEqual(["peer-multi-lan", "peer-multi-gate"]);
    expect(groups[1].endpoints[0]).toMatchObject({
      icon: "network",
      address: "10.126.126.2:9082",
      isActive: false,
      liveStatus: "online",
      statusBadge: undefined,
    });
    expect(groups[1].endpoints[1]).toMatchObject({
      icon: "globe",
      address: "conflua.preflite.cn",
      isActive: true,
      liveStatus: "checking",
      statusBadge: "unpaired",
    });
  });

  it("hides offline non-active endpoints and omits device groups whose endpoints are all offline", () => {
    const onlineGate = desktopPeer({
      targetId: "peer-online-gate",
      label: "Workstation",
      mode: "gate",
      baseUrl: "https://conflua.preflite.cn",
      serverDeviceId: "workstation-1",
    });
    const offlineLan = desktopPeer({
      targetId: "peer-offline-lan",
      label: "Workstation",
      mode: "lan",
      baseUrl: "http://10.126.126.2:9082",
      serverDeviceId: "workstation-1",
    });
    const offlineOnly = desktopPeer({
      targetId: "peer-offline-only",
      label: "Sleeping Laptop",
      mode: "gate",
      baseUrl: "https://sleep.preflite.cn",
      serverDeviceId: "sleeping-laptop",
    });
    const activeOffline = desktopPeer({
      targetId: "peer-active-offline",
      label: "Current Host",
      mode: "gate",
      baseUrl: "https://current.preflite.cn",
      serverDeviceId: "current-host",
    });

    const groups = buildPeerMenuGroups(
      [offlineOnly, onlineGate, offlineLan, activeOffline],
      "peer-active-offline",
      {
        "peer-offline-only": "offline",
        "peer-online-gate": "online",
        "peer-offline-lan": "offline",
        "peer-active-offline": "offline",
      },
    );

    expect(groups.map((group) => group.id)).toEqual([
      "device:workstation-1",
      "device:current-host",
    ]);
    expect(groups[0].endpoints.map((ep) => ep.id)).toEqual(["peer-online-gate"]);
    expect(groups[1]).toMatchObject({
      id: "device:current-host",
      hasActiveEndpoint: true,
    });
    expect(groups[1].endpoints[0]).toMatchObject({
      id: "peer-active-offline",
      isActive: true,
      liveStatus: "offline",
    });
  });

  it("excludes revoked endpoints and omits device groups whose endpoints are all revoked", () => {
    const activeLan = desktopPeer({
      targetId: "peer-active-lan",
      label: "Workstation",
      mode: "lan",
      baseUrl: "http://10.126.126.2:9082",
      serverDeviceId: "workstation-1",
      status: "authorized",
    });
    const unpairedGate = desktopPeer({
      targetId: "peer-unpaired-gate",
      label: "Workstation",
      mode: "gate",
      baseUrl: "https://conflua.preflite.cn",
      serverDeviceId: "workstation-1",
      status: "unpaired",
    });
    const revokedLan = desktopPeer({
      targetId: "peer-revoked-lan",
      label: "Workstation",
      mode: "lan",
      baseUrl: "http://10.126.126.3:9082",
      serverDeviceId: "workstation-1",
      status: "revoked",
    });
    const revokedOnlyDeviceA = desktopPeer({
      targetId: "peer-revoked-only-1",
      label: "Old Laptop",
      mode: "lan",
      baseUrl: "http://10.126.126.9:9082",
      serverDeviceId: "old-laptop",
      status: "revoked",
    });
    const revokedOnlyDeviceB = desktopPeer({
      targetId: "peer-revoked-only-2",
      label: "Old Laptop",
      mode: "gate",
      baseUrl: "https://gate.example.com",
      serverDeviceId: "old-laptop",
      status: "revoked",
    });

    const groups = buildPeerMenuGroups(
      [revokedOnlyDeviceA, activeLan, revokedLan, unpairedGate, revokedOnlyDeviceB],
      undefined,
      {},
    );

    expect(groups).toHaveLength(1);
    expect(groups[0].id).toBe("device:workstation-1");
    expect(groups[0].endpoints.map((ep) => ep.id)).toEqual([
      "peer-active-lan",
      "peer-unpaired-gate",
    ]);
  });

  it("keeps targets without serverDeviceId as separate groups", () => {
    const a = desktopPeer({
      targetId: "t-1",
      label: "Host A",
      mode: "lan",
      baseUrl: "http://192.168.1.10:9082",
      serverDeviceId: "",
    });
    const b = desktopPeer({
      targetId: "t-2",
      label: "Host B",
      mode: "lan",
      baseUrl: "http://192.168.1.11:9082",
      serverDeviceId: "   ",
    });

    const groups = buildPeerMenuGroups([a, b], undefined, {});
    expect(groups.map((g) => g.id)).toEqual(["target:t-1", "target:t-2"]);
  });

  it("counts distinct non-revoked offline devices excluding active, online, checking, and revoked entries", () => {
    const dualLan = desktopPeer({
      targetId: "dual-lan",
      label: "Dual PC",
      mode: "lan",
      serverDeviceId: "dev-dual",
    });
    const dualGate = desktopPeer({
      targetId: "dual-gate",
      label: "Dual PC",
      mode: "gate",
      serverDeviceId: "dev-dual",
    });
    const offlineSingle = desktopPeer({
      targetId: "sleep-gate",
      label: "Sleep Box",
      mode: "gate",
      serverDeviceId: "dev-sleep",
    });
    const revokedOffline = desktopPeer({
      targetId: "revoked-gate",
      label: "Old PC",
      mode: "gate",
      serverDeviceId: "dev-revoked",
      status: "revoked",
    });

    // Both endpoints of dev-dual offline + dev-sleep offline => 2 hidden offline devices (revoked ignored).
    expect(
      countHiddenOfflinePeerDevices([dualLan, dualGate, offlineSingle, revokedOffline], undefined, {
        "dual-lan": "offline",
        "dual-gate": "offline",
        "sleep-gate": "offline",
        "revoked-gate": "offline",
      }),
    ).toBe(2);

    // If one endpoint of dev-dual is online (or active), only dev-sleep counts as hidden.
    expect(
      countHiddenOfflinePeerDevices([dualLan, dualGate, offlineSingle], undefined, {
        "dual-lan": "offline",
        "dual-gate": "online",
        "sleep-gate": "offline",
      }),
    ).toBe(1);
    expect(
      countHiddenOfflinePeerDevices([dualLan, dualGate, offlineSingle], "dual-lan", {
        "dual-lan": "offline",
        "dual-gate": "offline",
        "sleep-gate": "offline",
      }),
    ).toBe(1);
  });
});
