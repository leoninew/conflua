import { describe, expect, it, vi } from "vitest";
import { effectScope, nextTick, ref } from "vue";

import { useComposerFocus, type ComposerFocusInstance } from "@/domains/room/useComposerFocus";
import type { RoomMainTab } from "@/domains/room/useRoomPanel";

function createComposerMock(): ComposerFocusInstance {
  return {
    focus: vi.fn(),
    focusMember: vi.fn().mockResolvedValue(undefined),
    focusGroup: vi.fn().mockResolvedValue(undefined),
  };
}

describe("useComposerFocus", () => {
  it("focuses the editor immediately when already in chat and composer is mounted", async () => {
    const activeMainTab = ref<RoomMainTab>("chat");
    const instance = createComposerMock();
    const composer = ref<ComposerFocusInstance | undefined>(instance);

    const scope = effectScope();
    const focus = scope.run(() => useComposerFocus({ activeMainTab, composer }))!;
    try {
      await focus.focusEditorInChat();
      expect(instance.focus).toHaveBeenCalledOnce();
      expect(activeMainTab.value).toBe("chat");
    } finally {
      scope.stop();
    }
  });

  it("switches from tasks to chat and waits for delayed composer mount before focusing", async () => {
    const activeMainTab = ref<RoomMainTab>("tasks");
    const instance = createComposerMock();
    const composer = ref<ComposerFocusInstance | undefined>(undefined);

    const scope = effectScope();
    const focus = scope.run(() => useComposerFocus({ activeMainTab, composer }))!;
    try {
      await focus.focusEditorInChat();
      expect(activeMainTab.value).toBe("chat");
      expect(instance.focus).not.toHaveBeenCalled();

      // Simulate TabsContent delayed mount after the first nextTick
      composer.value = instance;
      await nextTick();
      expect(instance.focus).toHaveBeenCalledOnce();
    } finally {
      scope.stop();
    }
  });

  it("is a safe no-op in archived readonly channels or when no composer is available", async () => {
    const activeMainTab = ref<RoomMainTab>("tasks");
    const readonly = ref(true);
    const instance = createComposerMock();
    const composer = ref<ComposerFocusInstance | undefined>(instance);

    const scope = effectScope();
    const focus = scope.run(() => useComposerFocus({ activeMainTab, composer, readonly }))!;
    try {
      await focus.focusEditorInChat();
      expect(activeMainTab.value).toBe("tasks");
      expect(instance.focus).not.toHaveBeenCalled();

      readonly.value = false;
      composer.value = undefined;
      activeMainTab.value = "chat";
      await expect(focus.focusEditorInChat()).resolves.toBeUndefined();
      focus.clear();
    } finally {
      scope.stop();
    }
  });

  it("preserves member and group focus across tab switches", async () => {
    const activeMainTab = ref<RoomMainTab>("tasks");
    const instance = createComposerMock();
    const composer = ref<ComposerFocusInstance | undefined>(undefined);

    const scope = effectScope();
    const focus = scope.run(() => useComposerFocus({ activeMainTab, composer }))!;
    try {
      await focus.focusInChat({ kind: "member", id: "m-1" });
      expect(activeMainTab.value).toBe("chat");
      composer.value = instance;
      await nextTick();
      expect(instance.focusMember).toHaveBeenCalledWith("m-1");
    } finally {
      scope.stop();
    }
  });
});
