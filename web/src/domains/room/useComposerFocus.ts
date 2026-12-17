import { nextTick, watch, type Ref } from "vue";

import type { RoomMainTab } from "@/domains/room/useRoomPanel";

export type ComposerFocusTarget =
  { kind: "editor" } | { kind: "member"; id: string } | { kind: "group"; id: string };

export interface ComposerFocusInstance {
  focus?: () => void;
  focusMember: (memberId: string) => Promise<void>;
  focusGroup: (groupId: string | null) => Promise<void>;
}

/**
 * Coordinates focusing the composer editor, a member, or a group across main-tab switches.
 * Reka UI's `TabsContent` (`Presence`) delays mounting hidden tabs past the first `nextTick`,
 * so pending targets are applied via a post-flush watcher once `composer` mounts.
 */
export function useComposerFocus(options: {
  activeMainTab: Ref<RoomMainTab>;
  composer: Ref<ComposerFocusInstance | undefined>;
  readonly?: Ref<boolean>;
}) {
  let pendingTarget: ComposerFocusTarget | undefined;

  function applyTarget(
    instance: ComposerFocusInstance,
    target: ComposerFocusTarget,
  ): Promise<void> {
    if (target.kind === "editor") {
      instance.focus?.();
      return Promise.resolve();
    }
    if (target.kind === "member") {
      return instance.focusMember(target.id);
    }
    return instance.focusGroup(target.id);
  }

  watch(
    options.composer,
    (instance) => {
      if (
        !instance ||
        options.activeMainTab.value !== "chat" ||
        !pendingTarget ||
        (pendingTarget.kind === "editor" && options.readonly?.value)
      ) {
        return;
      }
      const target = pendingTarget;
      pendingTarget = undefined;
      void applyTarget(instance, target);
    },
    { flush: "post" },
  );

  async function focusInChat(target: ComposerFocusTarget): Promise<void> {
    if (target.kind === "editor" && options.readonly?.value) {
      return;
    }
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
      pendingTarget === target &&
      !(target.kind === "editor" && options.readonly?.value)
    ) {
      pendingTarget = undefined;
      await applyTarget(options.composer.value, target);
    }
  }

  async function focusEditorInChat(): Promise<void> {
    if (options.readonly?.value) {
      return;
    }
    return focusInChat({ kind: "editor" });
  }

  function clear(): void {
    pendingTarget = undefined;
  }

  return { focusInChat, focusEditorInChat, clear };
}
