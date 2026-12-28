import { afterEach, describe, expect, it, vi } from "vitest";

import {
  claimMobileWebColdSplash,
  markSkipMobileWebColdSplash,
} from "@/domains/remote/remoteNavigation";
import {
  isWorkspaceRouteName,
  resolveSecondaryBackTarget,
  resolveWorkspaceScopeKey,
  snapshotWorkspaceLocation,
} from "@/domains/remote/workspaceReturn";
import {
  enableLanMode,
  enableRemoteMode,
  resetRemoteContextForTest,
} from "@/services/remoteContext";

describe("workspaceReturn", () => {
  afterEach(() => {
    resetRemoteContextForTest();
    vi.unstubAllGlobals();
  });

  it("identifies workspace route names and builds isolated scope keys", () => {
    expect(isWorkspaceRouteName("room")).toBe(true);
    expect(isWorkspaceRouteName("room-entry")).toBe(true);
    expect(isWorkspaceRouteName("channel")).toBe(true);
    expect(isWorkspaceRouteName("connections")).toBe(false);
    expect(isWorkspaceRouteName("preferences")).toBe(false);

    expect(resolveWorkspaceScopeKey({ remoteMode: false })).toBe("local");
    expect(resolveWorkspaceScopeKey({ activePeerId: "peer-1", remoteMode: false })).toBe(
      "peer:peer-1",
    );
    expect(resolveWorkspaceScopeKey({ remoteMode: true, serverDeviceId: "pc-home-01" })).toBe(
      "remote:pc-home-01",
    );
  });

  it("returns exact recorded workspace route when scope matches and session is active", () => {
    const location = snapshotWorkspaceLocation({
      path: "/channel/c1",
      query: { device: "pc-home-01", tab: "messages" },
      hash: "#unread",
    });

    expect(
      resolveSecondaryBackTarget({
        recorded: { scope: "remote:pc-home-01", location },
        currentScope: "remote:pc-home-01",
        remoteMode: true,
        canRunWorkspaceSession: true,
        accessMode: "gate",
        serverDeviceId: "pc-home-01",
      }),
    ).toEqual({
      path: "/channel/c1",
      query: { device: "pc-home-01", tab: "messages" },
      hash: "#unread",
    });
  });

  it("ignores stale recorded routes after switching device and falls back with full context", () => {
    enableRemoteMode("pc-work-02");
    const staleLocation = snapshotWorkspaceLocation({
      path: "/channel/old",
      query: { device: "pc-home-01" },
      hash: "",
    });

    expect(
      resolveSecondaryBackTarget({
        recorded: { scope: "remote:pc-home-01", location: staleLocation },
        currentScope: "remote:pc-work-02",
        remoteMode: true,
        canRunWorkspaceSession: true,
        accessMode: "gate",
        serverDeviceId: "pc-work-02",
      }),
    ).toEqual({
      name: "room",
      query: { device: "pc-work-02" },
    });

    resetRemoteContextForTest();
    enableLanMode("pc-lan-01", "Desk");
    expect(
      resolveSecondaryBackTarget({
        recorded: null,
        currentScope: "remote:pc-lan-01",
        remoteMode: true,
        canRunWorkspaceSession: true,
        accessMode: "lan",
        serverDeviceId: "pc-lan-01",
      }),
    ).toEqual({ name: "room", query: {} });

    resetRemoteContextForTest();
    expect(
      resolveSecondaryBackTarget({
        recorded: null,
        currentScope: "local",
        remoteMode: false,
        canRunWorkspaceSession: true,
        accessMode: "local",
      }),
    ).toEqual({ name: "room" });

    expect(
      resolveSecondaryBackTarget({
        recorded: null,
        currentScope: "remote:",
        remoteMode: true,
        canRunWorkspaceSession: false,
        accessMode: "gate",
      }),
    ).toEqual({ name: "connections" });

    // Entering client-settings from remote-pair without an active session returns to that pairing page.
    expect(
      resolveSecondaryBackTarget({
        recorded: null,
        fallbackLocation: snapshotWorkspaceLocation({
          path: "/remote/pair",
          query: { device: "pc-01" },
          hash: "",
        }),
        currentScope: "remote:pc-01",
        remoteMode: true,
        canRunWorkspaceSession: false,
        accessMode: "gate",
        serverDeviceId: "pc-01",
      }),
    ).toEqual({
      path: "/remote/pair",
      query: { device: "pc-01" },
      hash: "",
    });
  });

  it("consumes skip-splash marker once for mobile web cold splash", () => {
    const store = new Map<string, string>();
    vi.stubGlobal("window", {
      matchMedia: () => ({ matches: true }),
      sessionStorage: {
        getItem: (key: string) => store.get(key) ?? null,
        setItem: (key: string, value: string) => void store.set(key, value),
        removeItem: (key: string) => void store.delete(key),
      },
    });

    markSkipMobileWebColdSplash();
    expect(claimMobileWebColdSplash()).toBe(false);
    // One-shot skip marker has been cleared, so the next claim shows cold splash normally.
    expect(claimMobileWebColdSplash()).toBe(true);
    // Already shown in this session.
    expect(claimMobileWebColdSplash()).toBe(false);
  });
});
