import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import errorsFixture from "../../../crates/conflua-protocol/fixtures/v1/errors.json";
import { appCacheKey, channelCacheKey, clientCacheKey } from "@/services/cacheKeys";
import {
  appendRemoteInstanceQuery,
  consumePendingDeviceLabel,
  enableLanMode,
  enableRemoteMode,
  forgetInstance,
  getActiveServerDeviceId,
  initializeRemoteContextFromLocation,
  isRemoteAuthorized,
  isRemoteMode,
  isValidServerDeviceId,
  markAuthorized,
  markOffline,
  notifyRemoteRevoked,
  onRemoteInstanceChange,
  onRemoteRevoked,
  rememberInstance,
  renameLanLabel,
  resetRemoteContextForTest,
  resolveRemoteApiUrl,
  selectInstance,
  setPendingDeviceLabel,
  useRemoteContext,
} from "@/services/remoteContext";

function memoryStorage(): Storage {
  const data = new Map<string, string>();
  return {
    get length() {
      return data.size;
    },
    key: (index) => [...data.keys()][index] ?? null,
    getItem: (key) => data.get(key) ?? null,
    setItem: (key, value) => void data.set(key, value),
    removeItem: (key) => void data.delete(key),
    clear: () => data.clear(),
  };
}

describe("remoteContext", () => {
  beforeEach(() => {
    resetRemoteContextForTest();
  });

  afterEach(() => {
    resetRemoteContextForTest();
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it("matches the frozen serverDeviceIdPattern contract", () => {
    const fixturePattern = new RegExp(errorsFixture.serverDeviceIdPattern);
    for (const id of ["pc-home-01", "work_PC_2", "abcd", "a".repeat(32)]) {
      expect(fixturePattern.test(id)).toBe(true);
      expect(isValidServerDeviceId(id)).toBe(true);
    }
    for (const bad of ["", "abc", "a".repeat(33), "pc home", "pc/1", "pc.1", "../etc"]) {
      expect(fixturePattern.test(bad)).toBe(false);
      expect(isValidServerDeviceId(bad)).toBe(false);
    }
  });

  it("never enters remote mode inside Tauri desktop shell", () => {
    vi.stubGlobal("window", {
      __confluaDesktopShell: { kind: "tauri", apiVersion: 1 },
      localStorage: memoryStorage(),
      location: { pathname: "/remote", search: "?device=pc-home-01" },
    });

    initializeRemoteContextFromLocation();
    enableRemoteMode("pc-home-01");

    expect(isRemoteMode()).toBe(false);
    expect(getActiveServerDeviceId()).toBeUndefined();
  });

  it("activates remote mode from /remote or ?device= and only persists known instances after authorization", () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date("2026-12-10T10:00:00.000Z"));
    const local = memoryStorage();
    vi.stubGlobal("window", {
      localStorage: local,
      location: { pathname: "/channel/01ABC", search: "?device=pc-home-01" },
    });

    initializeRemoteContextFromLocation();
    expect(isRemoteMode()).toBe(true);
    expect(getActiveServerDeviceId()).toBe("pc-home-01");

    const remote = useRemoteContext();
    expect(remote.knownInstances.value).toEqual([]);

    selectInstance("pc-pending-03");
    expect(remote.knownInstances.value).toEqual([]);

    markAuthorized("pc-home-01");
    expect(remote.knownInstances.value.map((item) => item.serverDeviceId)).toEqual(["pc-home-01"]);

    vi.advanceTimersByTime(1000);
    rememberInstance("pc-work-02", "Office Desktop");
    expect(remote.knownInstances.value.map((item) => item.serverDeviceId)).toEqual([
      "pc-home-01",
      "pc-work-02",
    ]);

    // Switching back to or renaming an existing device preserves stable list order
    vi.advanceTimersByTime(1000);
    markAuthorized("pc-home-01");
    vi.advanceTimersByTime(1000);
    rememberInstance("pc-work-02", "Office Desktop");
    expect(remote.knownInstances.value.map((item) => item.serverDeviceId)).toEqual([
      "pc-home-01",
      "pc-work-02",
    ]);

    resetRemoteContextForTest();
    vi.stubGlobal("window", {
      localStorage: local,
      location: { pathname: "/remote", search: "" },
    });
    initializeRemoteContextFromLocation();

    expect(isRemoteMode()).toBe(true);
    expect(useRemoteContext().knownInstances.value.map((item) => item.serverDeviceId)).toEqual([
      "pc-home-01",
      "pc-work-02",
    ]);
    expect(useRemoteContext().knownInstances.value[1].label).toBe("Office Desktop");

    // Refreshing /remote/pair restores current instance without recording an unauthorized ID
    resetRemoteContextForTest();
    vi.stubGlobal("window", {
      localStorage: local,
      location: { pathname: "/remote/pair", search: "" },
    });
    initializeRemoteContextFromLocation();
    enableRemoteMode();
    expect(getActiveServerDeviceId()).toBe("pc-home-01");
    expect(useRemoteContext().knownInstances.value.map((item) => item.serverDeviceId)).toEqual([
      "pc-home-01",
      "pc-work-02",
    ]);

    enableRemoteMode("pc-unpaired-04");
    expect(getActiveServerDeviceId()).toBe("pc-unpaired-04");
    expect(useRemoteContext().knownInstances.value.map((item) => item.serverDeviceId)).toEqual([
      "pc-home-01",
      "pc-work-02",
    ]);

    forgetInstance("pc-work-02");
    expect(useRemoteContext().knownInstances.value.map((item) => item.serverDeviceId)).toEqual([
      "pc-home-01",
    ]);
  });

  it("notifies instance switch and distinguishes revocation from offline", () => {
    const local = memoryStorage();
    vi.stubGlobal("window", {
      localStorage: local,
      location: { pathname: "/remote", search: "" },
    });
    initializeRemoteContextFromLocation();

    const switches: Array<[string | undefined, string | undefined]> = [];
    const revocations: string[] = [];
    const offSwitch = onRemoteInstanceChange((next, prev) => switches.push([next, prev]));
    const offRevoke = onRemoteRevoked((code) => revocations.push(code));

    expect(selectInstance("pc-home-01")).toBe(true);
    markAuthorized("pc-home-01");
    expect(isRemoteAuthorized()).toBe(true);

    markOffline("device_offline");
    expect(useRemoteContext().authState.value).toBe("offline");
    expect(revocations).toEqual([]);

    notifyRemoteRevoked("grant_revoked");
    expect(useRemoteContext().authState.value).toBe("revoked");
    expect(revocations).toEqual(["grant_revoked"]);

    expect(selectInstance("pc-work-02")).toBe(true);
    expect(useRemoteContext().authState.value).toBe("unknown");
    expect(switches).toEqual([
      ["pc-home-01", undefined],
      ["pc-work-02", "pc-home-01"],
    ]);

    offSwitch();
    offRevoke();
  });

  it("appends ?device= to /api/* and WS URLs only in remote mode", () => {
    expect(resolveRemoteApiUrl("/api/channel/c1/image/img-1")).toBe("/api/channel/c1/image/img-1");

    vi.stubGlobal("window", {
      localStorage: memoryStorage(),
      location: { origin: "https://gate.example", pathname: "/", search: "?device=pc-home-01" },
    });
    initializeRemoteContextFromLocation();

    expect(resolveRemoteApiUrl("/api/channel/c1/image/img-1")).toBe(
      "/api/channel/c1/image/img-1?device=pc-home-01",
    );
    expect(resolveRemoteApiUrl("https://gate.example/api/channel/c1/image/img-1")).toBe(
      "https://gate.example/api/channel/c1/image/img-1?device=pc-home-01",
    );
    expect(resolveRemoteApiUrl("https://cdn.example/api/image.png")).toBe(
      "https://cdn.example/api/image.png",
    );
    expect(resolveRemoteApiUrl("/static/logo.png")).toBe("/static/logo.png");

    const wsUrl = appendRemoteInstanceQuery(
      new URL("wss://gate.example/api/channel/c1/event/stream?after_event_id=5"),
    );
    expect(wsUrl.toString()).toBe(
      "wss://gate.example/api/channel/c1/event/stream?after_event_id=5&device=pc-home-01",
    );
  });

  it("keeps LAN resources and cache keys scoped to the origin even after authorization", () => {
    const localKey = appCacheKey("appearance");
    enableLanMode("pc-home-01");
    markAuthorized("pc-home-01");
    expect(isRemoteAuthorized()).toBe(true);
    expect(appCacheKey("appearance")).toBe(localKey);
    const resource = "/api/channel/c1/image?id=123#preview";
    expect(resolveRemoteApiUrl(resource)).toBe(resource);
    expect(selectInstance("other-pc")).toBe(false);
  });

  it("persists custom LAN device labels without writing storage during enableLanMode", () => {
    const local = memoryStorage();
    vi.stubGlobal("window", {
      localStorage: local,
      location: { origin: "http://192.168.1.20:9082", pathname: "/", search: "" },
    });

    enableLanMode("lan-pc-1", "WORK-PC");
    expect(useRemoteContext().lanLabel.value).toBe("WORK-PC");
    expect(local.length).toBe(0);

    expect(renameLanLabel("   ")).toBe(false);
    expect(local.length).toBe(0);

    expect(renameLanLabel("  Studio Desktop  ")).toBe(true);
    expect(useRemoteContext().lanLabel.value).toBe("Studio Desktop");

    resetRemoteContextForTest();
    enableLanMode("lan-pc-1", "WORK-PC");
    expect(useRemoteContext().lanLabel.value).toBe("Studio Desktop");
  });

  it("purges instance-scoped localStorage and sessionStorage when forgetting an instance", () => {
    const local = memoryStorage();
    const session = memoryStorage();
    vi.stubGlobal("window", {
      localStorage: local,
      sessionStorage: session,
      location: { pathname: "/", search: "" },
    });

    enableRemoteMode("pc-home-01");
    rememberInstance("pc-home-01", "Home PC");
    rememberInstance("pc-work-02", "Work PC");

    const homeSelected = appCacheKey("selected-room", { kind: "instance", id: "pc-home-01" });
    const homeDraft = channelCacheKey("r1", "c1", "draft", { kind: "instance", id: "pc-home-01" });
    const workSelected = appCacheKey("selected-room", { kind: "instance", id: "pc-work-02" });
    const clientTheme = clientCacheKey("theme");

    local.setItem(homeSelected, JSON.stringify("r1"));
    session.setItem(homeDraft, "draft");
    local.setItem(workSelected, JSON.stringify("r2"));
    local.setItem(clientTheme, JSON.stringify("dark"));

    forgetInstance("pc-home-01");

    expect(local.getItem(homeSelected)).toBeNull();
    expect(session.getItem(homeDraft)).toBeNull();
    expect(local.getItem(workSelected)).toBe(JSON.stringify("r2"));
    expect(local.getItem(clientTheme)).toBe(JSON.stringify("dark"));
  });

  it("holds pending device labels only in memory and consumes them on markAuthorized", () => {
    const local = memoryStorage();
    vi.stubGlobal("window", {
      localStorage: local,
      location: { pathname: "/remote", search: "" },
    });
    initializeRemoteContextFromLocation();
    enableRemoteMode();

    setPendingDeviceLabel("pc-lab-01", "  Lab Workstation  ");
    expect(local.length).toBe(0);
    expect(useRemoteContext().knownInstances.value).toEqual([]);

    markAuthorized("pc-lab-01");
    expect(useRemoteContext().knownInstances.value).toHaveLength(1);
    expect(useRemoteContext().knownInstances.value[0]).toMatchObject({
      serverDeviceId: "pc-lab-01",
      label: "Lab Workstation",
    });
    expect(consumePendingDeviceLabel("pc-lab-01")).toBeUndefined();

    setPendingDeviceLabel("pc-lab-02", "Draft Name");
    markAuthorized("pc-lab-02", "Explicit Name");
    expect(useRemoteContext().knownInstances.value[1]).toMatchObject({
      serverDeviceId: "pc-lab-02",
      label: "Explicit Name",
    });
    expect(consumePendingDeviceLabel("pc-lab-02")).toBeUndefined();
  });
});
