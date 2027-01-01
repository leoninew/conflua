import { getCurrentScope, nextTick, onScopeDispose, ref, watch, type Ref } from "vue";

import type { RoomMainTab } from "@/domains/room/useRoomPanel";
import {
  consumeAndroidPendingShare,
  sharedImageToFile,
  subscribeAndroidShareReceived,
  type AndroidSharedPayload,
} from "@/services/capacitorShell";
import type { useToastsStore } from "@/stores/toasts";

export interface SharedDraftTarget {
  applySharedDraft: (payload: { text?: string; files?: File[] }) => boolean;
}

export interface RoomAndroidShareOptions {
  active: () => boolean;
  mobile: () => boolean;
  activeMainTab: Ref<RoomMainTab>;
  currentRoomId: () => string | undefined;
  currentChannelId: () => string | undefined;
  hasSnapshot: () => boolean;
  isArchivedChannel: () => boolean;
  closeMobileViewer: () => void;
  getComposer: () => SharedDraftTarget | undefined;
  toasts: Pick<ReturnType<typeof useToastsStore>, "info" | "success">;
}

export function useRoomAndroidShare(options: RoomAndroidShareOptions) {
  const pendingSharedPayload = ref<AndroidSharedPayload | null>(null);
  let lastArchivedShareNoticeKey: string | null = null;
  let applyingSharedDraft = false;
  let stopAndroidShareListener: (() => void) | undefined;

  async function tryApplyPendingShare(): Promise<void> {
    if (applyingSharedDraft) {
      return;
    }
    const pending = pendingSharedPayload.value;
    const channelId = options.currentChannelId();
    if (!pending || !options.active() || !options.hasSnapshot() || !channelId) {
      return;
    }
    if (options.isArchivedChannel()) {
      const noticeKey = `${pending.id}:${options.currentRoomId() ?? ""}:${channelId}`;
      if (lastArchivedShareNoticeKey !== noticeKey) {
        lastArchivedShareNoticeKey = noticeKey;
        options.toasts.info({ key: "share.archivedChannelNotice" });
      }
      return;
    }

    applyingSharedDraft = true;
    try {
      if (options.mobile()) {
        options.closeMobileViewer();
        if (options.activeMainTab.value !== "chat") {
          options.activeMainTab.value = "chat";
          await nextTick();
        }
      }
      const latest = pendingSharedPayload.value;
      const composer = options.getComposer();
      if (!latest || options.isArchivedChannel() || !composer) {
        return;
      }
      const files: File[] = [];
      for (const image of latest.images) {
        try {
          files.push(sharedImageToFile(image));
        } catch {
          // Ignore malformed image entries without aborting valid text/images.
        }
      }
      const text = typeof latest.text === "string" ? latest.text : undefined;
      if ((!text || !text.trim()) && files.length === 0) {
        pendingSharedPayload.value = null;
        lastArchivedShareNoticeKey = null;
        options.toasts.info({ key: "share.emptyNotice" });
        return;
      }
      const applied = composer.applySharedDraft({
        ...(text !== undefined ? { text } : {}),
        ...(files.length > 0 ? { files } : {}),
      });
      if (applied) {
        pendingSharedPayload.value = null;
        lastArchivedShareNoticeKey = null;
        options.toasts.success({ key: "share.appliedToDraft" });
      }
    } finally {
      applyingSharedDraft = false;
    }
  }

  function checkIncomingAndroidShare(): void {
    const incoming = consumeAndroidPendingShare();
    if (!incoming) {
      return;
    }
    pendingSharedPayload.value = incoming;
    lastArchivedShareNoticeKey = null;
    void tryApplyPendingShare();
  }

  function start(): void {
    if (!stopAndroidShareListener) {
      stopAndroidShareListener = subscribeAndroidShareReceived(checkIncomingAndroidShare);
    }
    checkIncomingAndroidShare();
  }

  function stop(): void {
    stopAndroidShareListener?.();
    stopAndroidShareListener = undefined;
  }

  watch(
    [options.active, options.hasSnapshot, options.isArchivedChannel, options.getComposer],
    () => {
      if (pendingSharedPayload.value) {
        void tryApplyPendingShare();
      }
    },
    { flush: "post" },
  );

  if (getCurrentScope()) {
    onScopeDispose(stop);
  }

  return {
    pendingSharedPayload,
    tryApplyPendingShare,
    checkIncomingAndroidShare,
    start,
    stop,
  };
}
