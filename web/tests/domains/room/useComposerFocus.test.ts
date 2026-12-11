import { describe, expect, it, vi } from "vitest";
import { effectScope, nextTick, ref } from "vue";

import { useComposerFocus, type ComposerFocusInstance } from "@/domains/room/useComposerFocus";
import type { RoomMainTab } from "@/domains/room/useRoomPanel";

function createComposerMock(): ComposerFocusInstance {
  return {
    focusMember: vi.fn(async () => {}),
    focusGroup: vi.fn(async () => {}),
  };
}

describe("useComposerFocus", () => {
  it("focuses immediately when already on the chat tab with a mounted composer", async () => {
    const scope = effectScope();
    try {
      const activeMainTab = ref<RoomMainTab>("chat");
      const instance = createComposerMock();
      const composer = ref<ComposerFocusInstance | undefined>(instance);

      const focus = scope.run(() => useComposerFocus({ activeMainTab, composer }))!;
      await focus.focusInChat({ kind: "member", id: "member-1" });

      expect(activeMainTab.value).toBe("chat");
      expect(instance.focusMember).toHaveBeenCalledTimes(1);
      expect(instance.focusMember).toHaveBeenCalledWith("member-1");
      expect(instance.focusGroup).not.toHaveBeenCalled();
    } finally {
      scope.stop();
    }
  });

  it("applies member and group focus when composer mounts on a later tick after switching from members tab", async () => {
    const scope = effectScope();
    try {
      const activeMainTab = ref<RoomMainTab>("members");
      const composer = ref<ComposerFocusInstance | undefined>(undefined);
      const instance = createComposerMock();

      const focus = scope.run(() => useComposerFocus({ activeMainTab, composer }))!;

      // Simulates Reka UI TabsContent Presence mounting the composer one tick after nextTick().
      await focus.focusInChat({ kind: "member", id: "member-2" });
      expect(activeMainTab.value).toBe("chat");
      expect(instance.focusMember).not.toHaveBeenCalled();

      composer.value = instance;
      await nextTick();

      expect(instance.focusMember).toHaveBeenCalledTimes(1);
      expect(instance.focusMember).toHaveBeenCalledWith("member-2");

      // Switching back to members unmounts composer, then messaging a group remounts it later.
      activeMainTab.value = "members";
      composer.value = undefined;
      await nextTick();

      const nextInstance = createComposerMock();
      await focus.focusInChat({ kind: "group", id: "group-1" });
      expect(activeMainTab.value).toBe("chat");
      expect(nextInstance.focusGroup).not.toHaveBeenCalled();

      composer.value = nextInstance;
      await nextTick();

      expect(nextInstance.focusGroup).toHaveBeenCalledTimes(1);
      expect(nextInstance.focusGroup).toHaveBeenCalledWith("group-1");
    } finally {
      scope.stop();
    }
  });

  it("applies focus once when composer mounts on the first tick", async () => {
    const scope = effectScope();
    try {
      const activeMainTab = ref<RoomMainTab>("members");
      const composer = ref<ComposerFocusInstance | undefined>(undefined);
      const instance = createComposerMock();

      const focus = scope.run(() => useComposerFocus({ activeMainTab, composer }))!;

      const pending = focus.focusInChat({ kind: "member", id: "member-3" });
      composer.value = instance;
      await pending;

      expect(instance.focusMember).toHaveBeenCalledTimes(1);
      expect(instance.focusMember).toHaveBeenCalledWith("member-3");
    } finally {
      scope.stop();
    }
  });

  it("drops stale pending target when cleared or superseded before mount", async () => {
    const scope = effectScope();
    try {
      const activeMainTab = ref<RoomMainTab>("members");
      const composer = ref<ComposerFocusInstance | undefined>(undefined);
      const instance = createComposerMock();

      const focus = scope.run(() => useComposerFocus({ activeMainTab, composer }))!;

      await focus.focusInChat({ kind: "member", id: "member-1" });
      focus.clear();
      composer.value = instance;
      await nextTick();

      expect(instance.focusMember).not.toHaveBeenCalled();

      composer.value = undefined;
      activeMainTab.value = "members";
      await nextTick();

      const first = focus.focusInChat({ kind: "member", id: "member-1" });
      await focus.focusInChat({ kind: "member", id: "member-2" });
      await first;

      composer.value = instance;
      await nextTick();

      expect(instance.focusMember).toHaveBeenCalledTimes(1);
      expect(instance.focusMember).toHaveBeenCalledWith("member-2");
    } finally {
      scope.stop();
    }
  });
});
