import { nextTick, watch, type Ref } from "vue";

import type { RoomMainTab } from "@/domains/room/useRoomPanel";

export type ComposerFocusTarget = { kind: "member"; id: string } | { kind: "group"; id: string };

export interface ComposerFocusInstance {
  focusMember: (memberId: string) => Promise<void>;
  focusGroup: (groupId: string | null) => Promise<void>;
}

/**
 * Coordinates focusing a member or group in the room composer across main-tab switches.
 * Reka UI's `TabsContent` (`Presence`) delays mounting hidden tabs past the first `nextTick`,
 * so pending targets are applied via a post-flush watcher once `composer` mounts.
 */
export function useComposerFocus(options: {
  activeMainTab: Ref<RoomMainTab>;
  composer: Ref<ComposerFocusInstance | undefined>;
}) {
  let pendingTarget: ComposerFocusTarget | undefined;

  function applyTarget(
    instance: ComposerFocusInstance,
    target: ComposerFocusTarget,
  ): Promise<void> {
    if (target.kind === "member") {
      return instance.focusMember(target.id);
    }
    return instance.focusGroup(target.id);
  }

  watch(
    options.composer,
    (instance) => {
      if (!instance || options.activeMainTab.value !== "chat" || !pendingTarget) {
        return;
      }
      const target = pendingTarget;
      pendingTarget = undefined;
      void applyTarget(instance, target);
    },
    { flush: "post" },
  );

  async function focusInChat(target: ComposerFocusTarget): Promise<void> {
    if (options.activeMainTab.value === "chat" && options.composer.value) {
      pendingTarget = undefined;
      await applyTarget(options.composer.value, target);
      return;
    }
    pendingTarget = target;
    options.activeMainTab.value = "chat";
    await nextTick();
    if (
      options.activeMainTab.value === "chat" &&
      options.composer.value &&
      pendingTarget === target
    ) {
      pendingTarget = undefined;
      await applyTarget(options.composer.value, target);
    }
  }

  function clear(): void {
    pendingTarget = undefined;
  }

  return { focusInChat, clear };
}
