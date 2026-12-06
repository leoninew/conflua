import { setImmediate } from "node:timers/promises";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { effectScope, ref } from "vue";

import { useRoomCapabilities } from "@/domains/room/useRoomCapabilities";
import { fetchRoomSkills } from "@/services/roomApi";

import { skillsFixture } from "../../fixtures/capabilities";
import { roomFixture } from "../../fixtures/room";

vi.mock("@/services/roomApi", () => ({ fetchRoomSkills: vi.fn() }));

function harness() {
  const fixture = roomFixture();
  const room = ref(fixture.room);
  const channel = ref("channel-default");
  let capabilities!: ReturnType<typeof useRoomCapabilities>;
  const scope = effectScope();
  scope.run(() => {
    capabilities = useRoomCapabilities(
      () => room.value,
      () => channel.value,
    );
  });
  return { scope, room, channel, capabilities };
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

  function setup() {
    const result = harness();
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

  it("only reloads on resume when capabilities were already requested", async () => {
    const { capabilities } = setup();
    await setImmediate();
    capabilities.pause();
    capabilities.resume();
    await setImmediate();
    expect(fetchRoomSkills).not.toHaveBeenCalled();

    capabilities.ensureLoaded();
    await setImmediate();
    expect(fetchRoomSkills).toHaveBeenCalledTimes(1);

    capabilities.pause();
    capabilities.resume();
    await setImmediate();
    expect(fetchRoomSkills).toHaveBeenCalledTimes(2);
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
});
