import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import errorsFixture from "../../../gate/protocol/v1/fixtures/errors.json";
import { appCacheKey } from "@/services/cacheKeys";
import {
  appendRemoteInstanceQuery,
  enableLanMode,
  enableRemoteMode,
  forgetInstance,
  forgetSavedConnection,
  getActiveInstanceId,
  initializeRemoteContextFromLocation,
  isRemoteAuthorized,
  isRemoteMode,
  isValidInstanceId,
  markAuthorized,
  markOffline,
  notifyRemoteRevoked,
  onRemoteInstanceChange,
  onRemoteRevoked,
  rememberInstance,
  rememberSavedConnection,
  renameLanLabel,
  renameSavedConnection,
  resetRemoteContextForTest,
  resolveRemoteApiUrl,
  selectInstance,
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
    vi.unstubAllGlobals();
  });

  it("matches the frozen instanceIdPattern contract", () => {
    const fixturePattern = new RegExp(errorsFixture.instanceIdPattern);
    for (const id of ["pc-home-01", "work_PC_2", "abcd", "a".repeat(32)]) {
      expect(fixturePattern.test(id)).toBe(true);
      expect(isValidInstanceId(id)).toBe(true);
    }
    for (const bad of ["", "abc", "a".repeat(33), "pc home", "pc/1", "pc.1", "../etc"]) {
      expect(fixturePattern.test(bad)).toBe(false);
      expect(isValidInstanceId(bad)).toBe(false);
    }
  });

  it("never enters remote mode inside pywebview desktop shell", () => {
    vi.stubGlobal("window", {
      pywebview: { api: {} },
      localStorage: memoryStorage(),
      location: { pathname: "/remote", search: "?instance=pc-home-01" },
    });

    initializeRemoteContextFromLocation();
    enableRemoteMode("pc-home-01");

    expect(isRemoteMode()).toBe(false);
    expect(getActiveInstanceId()).toBeUndefined();
  });

  it("activates remote mode from /remote or ?instance= and only persists known instances after authorization", () => {
    const local = memoryStorage();
    vi.stubGlobal("window", {
      localStorage: local,
      location: { pathname: "/channel/01ABC", search: "?instance=pc-home-01" },
    });

    initializeRemoteContextFromLocation();
    expect(isRemoteMode()).toBe(true);
    expect(getActiveInstanceId()).toBe("pc-home-01");

    const remote = useRemoteContext();
    expect(remote.knownInstances.value).toEqual([]);

    selectInstance("pc-pending-03");
    expect(remote.knownInstances.value).toEqual([]);

    markAuthorized("pc-home-01");
    expect(remote.knownInstances.value.map((item) => item.instanceId)).toEqual(["pc-home-01"]);

    rememberInstance("pc-work-02", "Office Desktop");
    expect(remote.knownInstances.value.map((item) => item.instanceId)).toEqual([
      "pc-work-02",
      "pc-home-01",
    ]);

    resetRemoteContextForTest();
    vi.stubGlobal("window", {
      localStorage: local,
      location: { pathname: "/remote", search: "" },
    });
    initializeRemoteContextFromLocation();

    expect(isRemoteMode()).toBe(true);
    expect(useRemoteContext().knownInstances.value.map((item) => item.instanceId)).toEqual([
      "pc-work-02",
      "pc-home-01",
    ]);
    expect(useRemoteContext().knownInstances.value[0].label).toBe("Office Desktop");

    // Refreshing /remote/pair restores current instance without recording an unauthorized ID
    resetRemoteContextForTest();
    vi.stubGlobal("window", {
      localStorage: local,
      location: { pathname: "/remote/pair", search: "" },
    });
    initializeRemoteContextFromLocation();
    enableRemoteMode();
    expect(getActiveInstanceId()).toBe("pc-home-01");
    expect(useRemoteContext().knownInstances.value.map((item) => item.instanceId)).toEqual([
      "pc-work-02",
      "pc-home-01",
    ]);

    enableRemoteMode("pc-unpaired-04");
    expect(getActiveInstanceId()).toBe("pc-unpaired-04");
    expect(useRemoteContext().knownInstances.value.map((item) => item.instanceId)).toEqual([
      "pc-work-02",
      "pc-home-01",
    ]);

    forgetInstance("pc-work-02");
    expect(useRemoteContext().knownInstances.value.map((item) => item.instanceId)).toEqual([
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

    markOffline("instance_offline");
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

  it("appends ?instance= to /api/* and WS URLs only in remote mode", () => {
    expect(resolveRemoteApiUrl("/api/channel/c1/image/img-1")).toBe("/api/channel/c1/image/img-1");

    vi.stubGlobal("window", {
      localStorage: memoryStorage(),
      location: { origin: "https://gate.example", pathname: "/", search: "?instance=pc-home-01" },
    });
    initializeRemoteContextFromLocation();

    expect(resolveRemoteApiUrl("/api/channel/c1/image/img-1")).toBe(
      "/api/channel/c1/image/img-1?instance=pc-home-01",
    );
    expect(resolveRemoteApiUrl("https://gate.example/api/channel/c1/image/img-1")).toBe(
      "https://gate.example/api/channel/c1/image/img-1?instance=pc-home-01",
    );
    expect(resolveRemoteApiUrl("https://cdn.example/api/image.png")).toBe(
      "https://cdn.example/api/image.png",
    );
    expect(resolveRemoteApiUrl("/static/logo.png")).toBe("/static/logo.png");

    const wsUrl = appendRemoteInstanceQuery(
      new URL("wss://gate.example/api/channel/c1/event/stream?after_event_id=5"),
    );
    expect(wsUrl.toString()).toBe(
      "wss://gate.example/api/channel/c1/event/stream?after_event_id=5&instance=pc-home-01",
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

  it("persists, renames, and removes saved client connections without writing during enableLanMode", () => {
    const local = memoryStorage();
    vi.stubGlobal("window", {
      localStorage: local,
      location: { origin: "http://192.168.1.20:9082", pathname: "/", search: "" },
    });

    enableLanMode("lan-pc-1", "WORK-PC");
    expect(local.length).toBe(0);

    const lanItem = rememberSavedConnection({
      mode: "lan",
      url: "http://192.168.1.30:9082",
      origin: "http://192.168.1.30:9082",
      label: "Lab PC",
    });
    const gateItem = rememberSavedConnection({
      mode: "gate",
      url: "https://conflua.example.com/remote/pair?instance=office-pc",
      origin: "https://conflua.example.com",
      instanceId: "office-pc",
    });

    expect(lanItem).not.toBeNull();
    expect(gateItem).not.toBeNull();
    if (!lanItem || !gateItem) {
      throw new Error("Expected saved connections to be created");
    }

    expect(useRemoteContext().savedConnections.value.map((item) => item.id)).toEqual([
      gateItem.id,
      lanItem.id,
    ]);
    expect(gateItem.label).toBe("office-pc");

    expect(renameSavedConnection(lanItem.id, "  Studio LAN  ")).toBe(true);
    expect(renameSavedConnection(lanItem.id, "   ")).toBe(false);

    resetRemoteContextForTest();
    enableLanMode("lan-pc-1", "WORK-PC");
    expect(
      useRemoteContext().savedConnections.value.find((item) => item.id === lanItem.id)?.label,
    ).toBe("Studio LAN");

    forgetSavedConnection(lanItem.id);
    expect(useRemoteContext().savedConnections.value.map((item) => item.id)).toEqual([gateItem.id]);
  });
});
