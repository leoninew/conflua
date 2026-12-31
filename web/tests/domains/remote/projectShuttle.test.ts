import { describe, expect, it } from "vitest";

import {
  buildAndroidShuttleEntries,
  buildDesktopShuttleEntries,
  buildGateShuttleEntries,
  formatRepositoryShortName,
  hasCrossDeviceShuttleTargets,
  readGateProjectIndex,
  writeGateDeviceProjects,
} from "@/domains/remote/projectShuttle";
import { remoteCacheKey } from "@/services/cacheKeys";
import type { PeerProjectsIndex } from "@/services/remotePeersApi";
import type { Room } from "@/services/roomApi";
import { desktopPeer } from "../../fixtures/desktopPeer";

function memoryStorage(): Storage {
  const values = new Map<string, string>();
  return {
    get length() {
      return values.size;
    },
    key: (index) => [...values.keys()][index] ?? null,
    getItem: (key) => values.get(key) ?? null,
    setItem: (key, value) => void values.set(key, value),
    removeItem: (key) => void values.delete(key),
    clear: () => values.clear(),
  };
}

function makeRoom(overrides: Partial<Room>): Room {
  return {
    id: "room-1",
    name: "Conflua",
    workspacePath: "D:/work/conflua",
    rawWorkspacePath: "D:\\work\\conflua",
    description: "",
    repositoryKey: "github.com/preflite/conflua",
    ...overrides,
  };
}

describe("projectShuttle pure model", () => {
  it("formats repository short names by stripping the host segment", () => {
    expect(formatRepositoryShortName("github.com/preflite/conflua")).toBe("preflite/conflua");
    expect(formatRepositoryShortName("git.corp.local:2222/team/sub/repo")).toBe("team/sub/repo");
    expect(formatRepositoryShortName("standalone-repo")).toBe("standalone-repo");
    expect(formatRepositoryShortName("  ")).toBe("");
    expect(formatRepositoryShortName(null)).toBe("");
  });

  it("hides shuttle for single-device projects even with multiple local checkouts", () => {
    const index: PeerProjectsIndex = {
      localDevice: {
        serverDeviceId: "dev-local",
        label: "DESKTOP-HOME",
        rooms: [
          {
            id: "r-local-1",
            name: "Conflua Main",
            workspacePath: "D:/work/conflua",
            rawWorkspacePath: "D:\\work\\conflua",
            repositoryKey: "github.com/preflite/conflua",
          },
          {
            id: "r-local-2",
            name: "Conflua Review",
            workspacePath: "D:/work/conflua-review",
            rawWorkspacePath: "D:\\work\\conflua-review",
            repositoryKey: "github.com/preflite/conflua",
          },
        ],
      },
      peers: [
        {
          deviceKey: "device:dev-mac",
          serverDeviceId: "dev-mac",
          label: "MacBook Pro",
          liveStatus: "online",
          preferredTargetId: "peer-1",
          targetIds: ["peer-1"],
          rooms: [
            {
              id: "r-other",
              name: "Other Repo",
              workspacePath: "/Users/me/other",
              rawWorkspacePath: "/Users/me/other",
              repositoryKey: "github.com/preflite/other",
            },
          ],
          syncedAt: "2026-12-17T00:52:00Z",
        },
      ],
    };

    const entries = buildDesktopShuttleEntries({
      currentRepositoryKey: "github.com/preflite/conflua",
      currentRoomId: "r-local-1",
      activePeerTarget: undefined,
      index,
      targets: [],
      localFallbackLabel: "Local",
    });

    expect(entries).toHaveLength(1);
    expect(entries[0].rooms).toHaveLength(2);
    expect(hasCrossDeviceShuttleTargets(entries)).toBe(false);
  });

  it("aggregates desktop devices, deduplicates same serverDeviceId, and preserves multiple copies", () => {
    const lanPeer = desktopPeer({
      targetId: "peer-lan-1",
      mode: "lan",
      serverDeviceId: "dev-mac",
      label: "MacBook Pro",
    });
    const gatePeer = desktopPeer({
      targetId: "peer-gate-2",
      mode: "gate",
      serverDeviceId: "dev-linux",
      label: "Linux Server",
    });
    const index: PeerProjectsIndex = {
      localDevice: {
        serverDeviceId: "dev-local",
        label: "DESKTOP-HOME",
        rooms: [
          {
            id: "r-local-1",
            name: "Conflua",
            workspacePath: "D:/work/conflua",
            rawWorkspacePath: "D:\\work\\conflua",
            repositoryKey: "github.com/preflite/conflua",
          },
        ],
      },
      peers: [
        // Duplicate of local device should be ignored
        {
          deviceKey: "device:dev-local",
          serverDeviceId: "dev-local",
          label: "Self Loopback",
          liveStatus: "online",
          preferredTargetId: "peer-self",
          targetIds: ["peer-self"],
          rooms: [
            {
              id: "r-local-1",
              name: "Conflua",
              workspacePath: "D:/work/conflua",
              rawWorkspacePath: "D:\\work\\conflua",
              repositoryKey: "github.com/preflite/conflua",
            },
          ],
          syncedAt: "2026-12-17T00:52:00Z",
        },
        {
          deviceKey: "device:dev-linux",
          serverDeviceId: "dev-linux",
          label: "Linux Server",
          liveStatus: "offline",
          preferredTargetId: "peer-gate-2",
          targetIds: ["peer-gate-2"],
          rooms: [
            {
              id: "r-linux-1",
              name: "Conflua",
              workspacePath: "/srv/conflua",
              rawWorkspacePath: "/srv/conflua",
              repositoryKey: "github.com/preflite/conflua",
            },
          ],
          syncedAt: "2026-12-17T00:50:00Z",
        },
        {
          deviceKey: "device:dev-mac",
          serverDeviceId: "dev-mac",
          label: "MacBook Pro",
          liveStatus: "online",
          preferredTargetId: "peer-lan-1",
          targetIds: ["peer-lan-1"],
          rooms: [
            {
              id: "r-mac-1",
              name: "Conflua",
              workspacePath: "/Users/me/code/conflua",
              rawWorkspacePath: "/Users/me/code/conflua",
              repositoryKey: "github.com/preflite/conflua",
            },
            {
              id: "r-mac-2",
              name: "Conflua",
              workspacePath: "/Users/me/worktrees/conflua-pr",
              rawWorkspacePath: "/Users/me/worktrees/conflua-pr",
              repositoryKey: "github.com/preflite/conflua",
            },
          ],
          syncedAt: "2026-12-17T00:52:00Z",
        },
      ],
    };

    const entries = buildDesktopShuttleEntries({
      currentRepositoryKey: "github.com/preflite/conflua",
      currentRoomId: "r-mac-1",
      activePeerTarget: lanPeer,
      index,
      targets: [lanPeer, gatePeer],
      localFallbackLabel: "Local",
    });

    expect(hasCrossDeviceShuttleTargets(entries)).toBe(true);
    // Stable ordering: local pinned first, peers ordered by label regardless of active device or live status.
    expect(entries.map((entry) => entry.key)).toEqual([
      "local",
      "device:dev-linux",
      "device:dev-mac",
    ]);
    expect(entries[0]).toMatchObject({
      key: "local",
      isCurrentDevice: false,
      modeIcon: "monitor",
      liveStatus: "online",
    });
    expect(entries[1]).toMatchObject({
      key: "device:dev-linux",
      modeIcon: "globe",
      liveStatus: "offline",
    });
    expect(entries[2]).toMatchObject({
      key: "device:dev-mac",
      isCurrentDevice: true,
      modeIcon: "network",
      liveStatus: "online",
    });
    expect(entries[2].rooms).toMatchObject([
      { id: "r-mac-1", isCurrentRoom: true },
      { id: "r-mac-2", isCurrentRoom: false },
    ]);
    expect(entries[2].rooms[1].pathSummary).toContain("conflua-pr");

    // Switching active device back to local preserves the exact same device order.
    const entriesWhenLocal = buildDesktopShuttleEntries({
      currentRepositoryKey: "github.com/preflite/conflua",
      currentRoomId: "r-local-1",
      activePeerTarget: undefined,
      index,
      targets: [lanPeer, gatePeer],
      localFallbackLabel: "Local",
    });
    expect(entriesWhenLocal.map((entry) => entry.key)).toEqual([
      "local",
      "device:dev-linux",
      "device:dev-mac",
    ]);
  });

  it("builds Android shuttle entries using native index and shell endpoint metadata", () => {
    const entries = buildAndroidShuttleEntries({
      currentRepositoryKey: "github.com/preflite/conflua",
      currentRoomId: "r-1",
      index: {
        ok: true,
        devices: [
          {
            deviceId: "and-dev-1",
            serverDeviceId: "pc-home-01",
            label: "Home PC",
            isActive: true,
            projects: [
              {
                id: "r-1",
                name: "Conflua",
                workspacePath: "D:/work/conflua",
                repositoryKey: "github.com/preflite/conflua",
              },
            ],
          },
          {
            deviceId: "and-dev-2",
            serverDeviceId: "pc-work-02",
            label: "Office Mac",
            isActive: false,
            projects: [
              {
                id: "r-2",
                name: "Conflua",
                workspacePath: "/Users/me/conflua",
                repositoryKey: "github.com/preflite/conflua",
              },
            ],
          },
        ],
      },
      shellInfo: {
        apiVersion: 6,
        platform: "android",
        appVersion: "1.5.0",
        deviceLabel: "Pixel",
        activeDeviceId: "and-dev-1",
        activeEndpointId: "ep-1",
        deviceCount: 2,
        canScanQr: false,
        devices: [
          {
            id: "and-dev-1",
            serverDeviceId: "pc-home-01",
            label: "Home PC",
            labelCustomized: false,
            lastUsedAt: 1,
            endpoints: [
              {
                id: "ep-1",
                mode: "lan",
                origin: "http://192.168.1.2:9082",
                serverDeviceId: "pc-home-01",
                lastUsedAt: 1,
                authState: "authorized",
              },
            ],
          },
          {
            id: "and-dev-2",
            serverDeviceId: "pc-work-02",
            label: "Office Mac",
            labelCustomized: true,
            lastUsedAt: 1,
            endpoints: [
              {
                id: "ep-2",
                mode: "gate",
                origin: "https://gate.example.com",
                serverDeviceId: "pc-work-02",
                lastUsedAt: 1,
                authState: "revoked",
              },
            ],
          },
        ],
      },
    });

    expect(hasCrossDeviceShuttleTargets(entries)).toBe(true);
    expect(entries[0]).toMatchObject({
      key: "android:and-dev-1",
      isCurrentDevice: true,
      modeIcon: "network",
      liveStatus: "online",
    });
    expect(entries[1]).toMatchObject({
      key: "android:and-dev-2",
      isCurrentDevice: false,
      modeIcon: "globe",
      liveStatus: "unauthorized",
    });
  });

  it("persists Gate project index cache and aggregates matching sibling devices", () => {
    const storage = memoryStorage();
    writeGateDeviceProjects(storage, "pc-home-01", [
      makeRoom({ id: "r-home", repositoryKey: "github.com/preflite/conflua" }),
      makeRoom({ id: "r-no-repo", repositoryKey: null }),
    ]);
    const updated = writeGateDeviceProjects(storage, "pc-work-02", [
      makeRoom({
        id: "r-work",
        workspacePath: "/Users/me/conflua",
        rawWorkspacePath: "/Users/me/conflua",
        repositoryKey: "github.com/preflite/conflua",
      }),
    ]);

    expect(storage.getItem(remoteCacheKey("project-index"))).toBeTruthy();
    expect(readGateProjectIndex(storage)).toEqual(updated);
    expect(updated["pc-home-01"]).toHaveLength(1);

    const entries = buildGateShuttleEntries({
      currentRepositoryKey: "github.com/preflite/conflua",
      currentRoomId: "r-home",
      currentServerDeviceId: "pc-home-01",
      knownInstances: [
        { serverDeviceId: "pc-home-01", label: "Home PC", lastUsedAt: "2026-12-17T00:00:00Z" },
        { serverDeviceId: "pc-work-02", label: "Office Mac", lastUsedAt: "2026-12-17T00:00:00Z" },
      ],
      projectIndex: updated,
      liveStatuses: { "pc-work-02": "online" },
    });

    expect(hasCrossDeviceShuttleTargets(entries)).toBe(true);
    expect(entries.map((entry) => [entry.key, entry.label, entry.liveStatus])).toEqual([
      ["device:pc-home-01", "Home PC", "online"],
      ["device:pc-work-02", "Office Mac", "online"],
    ]);
  });

  it("aggregates desktop liveStatuses across all targetIds without masking online or unauthorized", () => {
    const dualLan = desktopPeer({
      targetId: "dual-lan",
      mode: "lan",
      serverDeviceId: "dev-dual",
      label: "Dual PC",
    });
    const dualGate = desktopPeer({
      targetId: "dual-gate",
      mode: "gate",
      serverDeviceId: "dev-dual",
      label: "Dual PC",
    });
    const index: PeerProjectsIndex = {
      localDevice: {
        serverDeviceId: "dev-local",
        label: "HOME-PC",
        rooms: [
          {
            id: "r-local",
            name: "Conflua",
            workspacePath: "D:/work/conflua",
            rawWorkspacePath: "D:/work/conflua",
            repositoryKey: "github.com/preflite/conflua",
          },
        ],
      },
      peers: [
        {
          deviceKey: "device:dev-dual",
          serverDeviceId: "dev-dual",
          label: "Dual PC",
          liveStatus: "online",
          preferredTargetId: "dual-lan",
          targetIds: ["dual-lan", "dual-gate"],
          rooms: [
            {
              id: "r-dual",
              name: "Conflua",
              workspacePath: "/work/conflua",
              rawWorkspacePath: "/work/conflua",
              repositoryKey: "github.com/preflite/conflua",
            },
          ],
          syncedAt: "2026-12-17T01:00:00Z",
        },
        {
          deviceKey: "device:dev-unauth",
          serverDeviceId: "dev-unauth",
          label: "Unauth PC",
          liveStatus: "unauthorized",
          preferredTargetId: "unauth-1",
          targetIds: ["unauth-1"],
          rooms: [
            {
              id: "r-unauth",
              name: "Conflua",
              workspacePath: "/work/conflua",
              rawWorkspacePath: "/work/conflua",
              repositoryKey: "github.com/preflite/conflua",
            },
          ],
          syncedAt: "2026-12-17T01:00:00Z",
        },
      ],
    };

    const allOffline = buildDesktopShuttleEntries({
      currentRepositoryKey: "github.com/preflite/conflua",
      currentRoomId: "r-local",
      activePeerTarget: undefined,
      index,
      targets: [dualLan, dualGate],
      localFallbackLabel: "Local",
      liveStatuses: { "dual-lan": "offline", "dual-gate": "offline", "unauth-1": "offline" },
    });
    expect(allOffline.find((e) => e.key === "device:dev-dual")?.liveStatus).toBe("offline");
    expect(allOffline.find((e) => e.key === "device:dev-unauth")?.liveStatus).toBe("unauthorized");

    const oneOnlineWins = buildDesktopShuttleEntries({
      currentRepositoryKey: "github.com/preflite/conflua",
      currentRoomId: "r-local",
      activePeerTarget: undefined,
      index,
      targets: [dualLan, dualGate],
      localFallbackLabel: "Local",
      liveStatuses: { "dual-lan": "offline", "dual-gate": "online" },
    });
    expect(oneOnlineWins.find((e) => e.key === "device:dev-dual")?.liveStatus).toBe("online");

    const checkingWins = buildDesktopShuttleEntries({
      currentRepositoryKey: "github.com/preflite/conflua",
      currentRoomId: "r-local",
      activePeerTarget: undefined,
      index,
      targets: [dualLan, dualGate],
      localFallbackLabel: "Local",
      liveStatuses: { "dual-lan": "offline", "dual-gate": "checking" },
    });
    expect(checkingWins.find((e) => e.key === "device:dev-dual")?.liveStatus).toBe("checking");

    const partialOfflineFallsBack = buildDesktopShuttleEntries({
      currentRepositoryKey: "github.com/preflite/conflua",
      currentRoomId: "r-local",
      activePeerTarget: undefined,
      index,
      targets: [dualLan, dualGate],
      localFallbackLabel: "Local",
      liveStatuses: { "dual-lan": "offline" },
    });
    expect(partialOfflineFallsBack.find((e) => e.key === "device:dev-dual")?.liveStatus).toBe(
      "online",
    );
  });

  it("uses Android liveStatus map and index liveStatus while preserving current and unauthorized priority", () => {
    const entries = buildAndroidShuttleEntries({
      currentRepositoryKey: "github.com/preflite/conflua",
      currentRoomId: "r-1",
      index: {
        ok: true,
        devices: [
          {
            deviceId: "and-1",
            serverDeviceId: "pc-1",
            label: "Current PC",
            isActive: true,
            liveStatus: "offline",
            projects: [
              {
                id: "r-1",
                name: "Conflua",
                workspacePath: "D:/work/conflua",
                repositoryKey: "github.com/preflite/conflua",
              },
            ],
          },
          {
            deviceId: "and-2",
            serverDeviceId: "pc-2",
            label: "Index Offline PC",
            isActive: false,
            liveStatus: "offline",
            projects: [
              {
                id: "r-2",
                name: "Conflua",
                workspacePath: "/work/conflua",
                repositoryKey: "github.com/preflite/conflua",
              },
            ],
          },
          {
            deviceId: "and-3",
            serverDeviceId: "pc-3",
            label: "Revoked PC",
            isActive: false,
            liveStatus: "offline",
            projects: [
              {
                id: "r-3",
                name: "Conflua",
                workspacePath: "/work/conflua",
                repositoryKey: "github.com/preflite/conflua",
              },
            ],
          },
        ],
      },
      shellInfo: {
        apiVersion: 6,
        platform: "android",
        appVersion: "1.5.0",
        deviceLabel: "Pixel",
        activeDeviceId: "and-1",
        activeEndpointId: "ep-1",
        deviceCount: 3,
        canScanQr: false,
        devices: [
          {
            id: "and-3",
            serverDeviceId: "pc-3",
            label: "Revoked PC",
            labelCustomized: false,
            lastUsedAt: 1,
            endpoints: [
              {
                id: "ep-3",
                mode: "gate",
                origin: "https://gate.example.com",
                serverDeviceId: "pc-3",
                lastUsedAt: 1,
                authState: "revoked",
              },
            ],
          },
        ],
      },
      liveStatuses: { "and-1": "offline", "and-3": "offline" },
    });

    expect(entries.find((e) => e.key === "android:and-1")?.liveStatus).toBe("online");
    expect(entries.find((e) => e.key === "android:and-2")?.liveStatus).toBe("offline");
    expect(entries.find((e) => e.key === "android:and-3")?.liveStatus).toBe("unauthorized");
  });
});
