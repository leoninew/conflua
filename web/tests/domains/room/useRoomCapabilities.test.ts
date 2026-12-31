import { setImmediate } from "node:timers/promises";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { effectScope, ref } from "vue";

import { useRoomCapabilities } from "@/domains/room/useRoomCapabilities";
import { fetchRoomSkills } from "@/services/roomApi";
import type { AgentRuntime, SkillCatalog } from "@/services/roomApi";

import { skillsFixture } from "../../fixtures/capabilities";
import { roomFixture } from "../../fixtures/room";

vi.mock("@/services/roomApi", () => ({ fetchRoomSkills: vi.fn() }));

function harness(initialRuntimes: AgentRuntime[] = []) {
  const fixture = roomFixture();
  const room = ref(fixture.room);
  const channel = ref("channel-default");
  const targetRuntimes = ref<AgentRuntime[]>(initialRuntimes);
  let capabilities!: ReturnType<typeof useRoomCapabilities>;
  const scope = effectScope();
  scope.run(() => {
    capabilities = useRoomCapabilities(
      () => room.value,
      () => channel.value,
      () => targetRuntimes.value,
    );
  });
  return { scope, room, channel, targetRuntimes, capabilities };
}

describe("room skill loading", () => {
  const scopes: ReturnType<typeof harness>["scope"][] = [];
  beforeEach(() => {
    vi.mocked(fetchRoomSkills).mockReset().mockResolvedValue(skillsFixture());
  });
  afterEach(() => {
    scopes.forEach((scope) => scope.stop());
    scopes.length = 0;
  });

  function setup(initialRuntimes: AgentRuntime[] = []) {
    const result = harness(initialRuntimes);
    scopes.push(result.scope);
    return result;
  }

  it("loads skills lazily on ensureLoaded, isolates the room catalog, and refreshes explicitly", async () => {
    const { room, capabilities } = setup();
    await setImmediate();
    expect(fetchRoomSkills).not.toHaveBeenCalled();

    capabilities.ensureLoaded();
    await setImmediate();
    expect(fetchRoomSkills).toHaveBeenCalledTimes(1);
    expect(capabilities.catalog.value.skills).toHaveLength(3);

    // Calling ensureLoaded again while cache is warm does not refetch
    capabilities.ensureLoaded();
    await setImmediate();
    expect(fetchRoomSkills).toHaveBeenCalledTimes(1);

    room.value = { ...room.value, id: "same-project" };
    await setImmediate();
    expect(fetchRoomSkills).toHaveBeenCalledTimes(1);
    expect(capabilities.catalog.value.skills).toEqual([]);

    capabilities.ensureLoaded();
    await setImmediate();
    expect(fetchRoomSkills).toHaveBeenCalledTimes(2);
    expect(capabilities.catalog.value.skills).toHaveLength(3);

    capabilities.refresh();
    await setImmediate();
    expect(fetchRoomSkills).toHaveBeenCalledTimes(3);
    expect(vi.mocked(fetchRoomSkills).mock.calls[2].slice(0, 2)).toEqual(["same-project", true]);
  });

  it("clears the catalog on room change and loads the new room only when requested", async () => {
    const { room, capabilities } = setup();
    capabilities.ensureLoaded();
    await setImmediate();
    expect(capabilities.catalog.value.skills).toHaveLength(3);

    vi.mocked(fetchRoomSkills).mockResolvedValueOnce({ skills: [], errors: [] });
    room.value = { ...room.value, id: "other", workspacePath: "D:/other" };
    await setImmediate();
    expect(fetchRoomSkills).toHaveBeenCalledTimes(1);
    expect(capabilities.catalog.value.skills).toEqual([]);
    expect(capabilities.catalog.value.skillsLoading).toBe(false);

    capabilities.ensureLoaded();
    await setImmediate();
    expect(fetchRoomSkills).toHaveBeenCalledTimes(2);
    expect(capabilities.catalog.value.skills).toEqual([]);
    expect(capabilities.catalog.value.skillsLoading).toBe(false);
  });

  it("keeps catalogs separate per channel and automatically hydrates a cached channel on return", async () => {
    const { channel, capabilities } = setup();
    capabilities.ensureLoaded();
    await setImmediate();
    vi.mocked(fetchRoomSkills).mockResolvedValueOnce({ skills: [], errors: [] });
    channel.value = "channel-other";
    await setImmediate();
    expect(fetchRoomSkills).toHaveBeenCalledTimes(1);
    expect(capabilities.catalog.value.skills).toEqual([]);

    capabilities.ensureLoaded();
    await setImmediate();
    expect(fetchRoomSkills).toHaveBeenCalledTimes(2);
    expect(capabilities.catalog.value.skills).toEqual([]);

    channel.value = "channel-default";
    await setImmediate();

    expect(fetchRoomSkills).toHaveBeenCalledTimes(2);
    expect(capabilities.catalog.value.skills).toHaveLength(3);
  });

  it("invalidates cached skills when the workspace path changes and reloads on next request", async () => {
    const { room, capabilities } = setup();
    capabilities.ensureLoaded();
    await setImmediate();
    vi.mocked(fetchRoomSkills).mockResolvedValueOnce({ skills: [], errors: [] });
    room.value = { ...room.value, workspacePath: "D:/changed" };
    await setImmediate();
    expect(fetchRoomSkills).toHaveBeenCalledTimes(1);
    expect(capabilities.catalog.value.skills).toEqual([]);

    capabilities.ensureLoaded();
    await setImmediate();
    expect(fetchRoomSkills).toHaveBeenCalledTimes(2);
    expect(capabilities.catalog.value.skills).toEqual([]);
  });

  it("preserves valid-TTL cached skills across pause/resume and reloads after TTL expiry", async () => {
    const nowSpy = vi.spyOn(Date, "now").mockReturnValue(1_000_000);
    try {
      const { capabilities } = setup();
      await setImmediate();
      capabilities.pause();
      capabilities.resume();
      await setImmediate();
      expect(fetchRoomSkills).not.toHaveBeenCalled();

      capabilities.ensureLoaded();
      await setImmediate();
      expect(fetchRoomSkills).toHaveBeenCalledTimes(1);
      expect(capabilities.catalog.value.skills).toHaveLength(3);

      // Returning within 60s TTL reuses resolved cache without issuing a duplicate request.
      nowSpy.mockReturnValue(1_030_000);
      capabilities.pause();
      capabilities.resume();
      await setImmediate();
      expect(fetchRoomSkills).toHaveBeenCalledTimes(1);
      expect(capabilities.catalog.value.skills).toHaveLength(3);

      // After TTL expires, resume reloads skills from the server.
      nowSpy.mockReturnValue(1_061_000);
      capabilities.pause();
      capabilities.resume();
      await setImmediate();
      expect(fetchRoomSkills).toHaveBeenCalledTimes(2);
    } finally {
      nowSpy.mockRestore();
    }
  });

  it("keeps partial skill results distinct from failure and allows an explicit retry", async () => {
    vi.mocked(fetchRoomSkills).mockResolvedValueOnce({
      ...skillsFixture(),
      errors: [{ code: "skill_load_failed", error: "部分技能加载失败" }],
    });
    const { capabilities } = setup();
    capabilities.ensureLoaded();
    await setImmediate();
    expect(capabilities.catalog.value.skills).toHaveLength(3);
    expect(capabilities.catalog.value.issues).toEqual([{ key: "errors.skill_load_failed" }]);
    vi.mocked(fetchRoomSkills).mockRejectedValueOnce(new Error("offline"));
    capabilities.refresh();
    await setImmediate();
    expect(capabilities.catalog.value.skills).toEqual([]);
    expect(capabilities.catalog.value.issues).toContainEqual({ key: "errors.skills" });
    capabilities.refresh();
    await setImmediate();
    expect(capabilities.catalog.value.skills).toHaveLength(3);
    expect(capabilities.catalog.value.issues).toEqual([]);
  });

  it("isolates cache per sorted target runtimes, reloads on switch when requested, and hydrates cached runtimes", async () => {
    const agyCatalog: SkillCatalog = {
      skills: [skillsFixture().skills[0]],
      errors: [],
    };
    const intersectionCatalog: SkillCatalog = {
      skills: [skillsFixture().skills[1], skillsFixture().skills[2]],
      errors: [],
    };
    const { targetRuntimes, capabilities } = setup(["antigravity"]);

    // Switching runtimes before any explicit load stays lazy
    targetRuntimes.value = ["codex", "antigravity"];
    await setImmediate();
    expect(fetchRoomSkills).not.toHaveBeenCalled();

    vi.mocked(fetchRoomSkills).mockResolvedValueOnce(intersectionCatalog);
    capabilities.ensureLoaded();
    await setImmediate();
    expect(fetchRoomSkills).toHaveBeenCalledTimes(1);
    expect(vi.mocked(fetchRoomSkills).mock.calls[0][4]).toEqual(["antigravity", "codex"]);
    expect(capabilities.catalog.value.skills).toEqual(intersectionCatalog.skills);

    // Equivalent order/duplicates hit the same normalized key without refetching
    targetRuntimes.value = ["antigravity", "codex", "antigravity"];
    await setImmediate();
    expect(fetchRoomSkills).toHaveBeenCalledTimes(1);

    // Switching to a different runtime set after loading automatically fetches the new scope
    vi.mocked(fetchRoomSkills).mockResolvedValueOnce(agyCatalog);
    targetRuntimes.value = ["antigravity"];
    await setImmediate();
    expect(fetchRoomSkills).toHaveBeenCalledTimes(2);
    expect(vi.mocked(fetchRoomSkills).mock.calls[1][4]).toEqual(["antigravity"]);
    expect(capabilities.catalog.value.skills).toEqual(agyCatalog.skills);

    // Switching back hydrates the cached intersection catalog synchronously without a network request
    targetRuntimes.value = ["codex", "antigravity"];
    await Promise.resolve();
    expect(fetchRoomSkills).toHaveBeenCalledTimes(2);
    expect(capabilities.catalog.value.skillsLoading).toBe(false);
    expect(capabilities.catalog.value.skills).toEqual(intersectionCatalog.skills);
  });

  it("ignores stale responses when target runtimes change while a request is in flight", async () => {
    let resolveCodex!: (catalog: SkillCatalog) => void;
    let resolveAgy!: (catalog: SkillCatalog) => void;
    const codexCatalog: SkillCatalog = { skills: [skillsFixture().skills[0]], errors: [] };
    const agyCatalog: SkillCatalog = { skills: [skillsFixture().skills[1]], errors: [] };

    vi.mocked(fetchRoomSkills)
      .mockImplementationOnce(
        () =>
          new Promise<SkillCatalog>((resolve) => {
            resolveCodex = resolve;
          }),
      )
      .mockImplementationOnce(
        () =>
          new Promise<SkillCatalog>((resolve) => {
            resolveAgy = resolve;
          }),
      );

    const { targetRuntimes, capabilities } = setup(["codex"]);
    capabilities.ensureLoaded();
    await setImmediate();
    expect(capabilities.catalog.value.skillsLoading).toBe(true);

    targetRuntimes.value = ["antigravity"];
    await setImmediate();
    expect(fetchRoomSkills).toHaveBeenCalledTimes(2);

    resolveAgy(agyCatalog);
    await setImmediate();
    expect(capabilities.catalog.value.skills).toEqual(agyCatalog.skills);
    expect(capabilities.catalog.value.skillsLoading).toBe(false);

    // Stale codex response arriving later must not overwrite antigravity skills
    resolveCodex(codexCatalog);
    await setImmediate();
    expect(capabilities.catalog.value.skills).toEqual(agyCatalog.skills);
  });
});
