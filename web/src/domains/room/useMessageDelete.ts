import { ref, type ComputedRef, type Ref } from "vue";

import type { useMessageQueue } from "@/domains/room/useMessageQueue";
import type { useRoomPanel } from "@/domains/room/useRoomPanel";
import type { MessageDescriptor } from "@/i18n";
import { describeApiError } from "@/services/api";
import { deleteRoomMessage, type RoomMessage } from "@/services/roomApi";
import { useSpeechPlayback } from "@/services/speechPlayback";
import { useRoomsStore } from "@/stores/rooms";
import { useToastsStore } from "@/stores/toasts";

export type MessageDeleteOptions = {
  currentRoomId: Ref<string | undefined>;
  currentChannelId: Ref<string | undefined>;
  isArchivedChannel: ComputedRef<boolean>;
  replyTo: Ref<RoomMessage | undefined>;
  getDraftReplyMessageId?: () => string | undefined;
  cancelReply: () => void;
  roomPanel: ReturnType<typeof useRoomPanel>;
  messageQueue: ReturnType<typeof useMessageQueue>;
};

export function useMessageDelete(options: MessageDeleteOptions) {
  const roomsStore = useRoomsStore();
  const speech = useSpeechPlayback();
  const toasts = useToastsStore();

  const target = ref<RoomMessage>();
  const deleting = ref(false);
  const error = ref<MessageDescriptor | null>(null);
  let requestVersion = 0;

  function open(message: RoomMessage): void {
    if (
      options.isArchivedChannel.value ||
      deleting.value ||
      !options.currentRoomId.value ||
      !options.currentChannelId.value
    ) {
      return;
    }
    error.value = null;
    target.value = message;
  }

  function close(): void {
    if (deleting.value) {
      return;
    }
    target.value = undefined;
    error.value = null;
  }

  function reset(): void {
    requestVersion++;
    target.value = undefined;
    deleting.value = false;
    error.value = null;
  }

  async function confirm(): Promise<boolean> {
    const message = target.value;
    const roomId = options.currentRoomId.value;
    const channelId = options.currentChannelId.value;
    if (deleting.value || !message || !roomId || !channelId || options.isArchivedChannel.value) {
      return false;
    }
    const version = ++requestVersion;
    const isCurrent = () =>
      version === requestVersion &&
      target.value?.id === message.id &&
      options.currentRoomId.value === roomId &&
      options.currentChannelId.value === channelId;

    deleting.value = true;
    error.value = null;
    try {
      await deleteRoomMessage(roomId, message.id, channelId);
      roomsStore.removeMessages(roomId, [message.id], channelId);
      if (speech.speakingMessageId.value === message.id) {
        speech.stopSpeech();
      }
      if (options.currentRoomId.value === roomId && options.currentChannelId.value === channelId) {
        const activeReplyId = options.replyTo.value?.id ?? options.getDraftReplyMessageId?.();
        if (activeReplyId === message.id) {
          options.cancelReply();
        }
        if (
          options.roomPanel.target.value?.kind === "message" &&
          options.roomPanel.target.value.message.id === message.id
        ) {
          options.roomPanel.closeDetails();
        }
        void options.messageQueue.refresh();
      }
      if (isCurrent()) {
        target.value = undefined;
        error.value = null;
      }
      toasts.success({ key: "notice.messageDeleted" });
      return true;
    } catch (caught) {
      const described = describeApiError(caught, "errors.remove");
      if (isCurrent()) {
        error.value = described;
      } else {
        toasts.error(described);
      }
      return false;
    } finally {
      if (version === requestVersion) {
        deleting.value = false;
      }
    }
  }

  return {
    target,
    deleting,
    error,
    open,
    close,
    reset,
    confirm,
  };
}
