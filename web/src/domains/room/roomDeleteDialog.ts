import { ref } from "vue";

import type { MessageDescriptor } from "@/i18n";
import { ApiClientError, describeApiError } from "@/services/api";
import type {
  ChannelDeletionPartial,
  GroupRemovalPartial,
  RoomDeletionPartial,
  SessionBinding,
} from "@/services/api";
import type { Channel } from "@/services/channelApi";
import type { DeleteRoomOptions, Member, MemberGroup, Room } from "@/services/roomApi";

export type DeleteTarget =
  | { kind: "room"; node: Room }
  | { kind: "channel"; node: Channel }
  | { kind: "member"; node: Member }
  | { kind: "group"; node: MemberGroup };

export type DeleteOptions = { closeSession: boolean };

export function isDeleteDialogLocked(params: {
  locked?: boolean;
  groupRemovalPartial?: GroupRemovalPartial;
  channelDeletionPartial?: ChannelDeletionPartial;
  roomDeletionPartial?: RoomDeletionPartial;
}): boolean {
  return Boolean(
    params.locked ||
    params.groupRemovalPartial ||
    params.channelDeletionPartial ||
    params.roomDeletionPartial,
  );
}

export function isDeleteConfirmBlocked(params: {
  target?: DeleteTarget;
  locked?: boolean;
  groupRemovalPartial?: GroupRemovalPartial;
  channelDeletionPartial?: ChannelDeletionPartial;
  roomDeletionPartial?: RoomDeletionPartial;
  groupHasContents?: boolean;
  confirmContents: boolean;
  sessionId: string | null;
  closeSession: boolean;
  checking: boolean;
  checkError?: MessageDescriptor;
  blockingBindings: SessionBinding[];
}): boolean {
  if (isDeleteDialogLocked(params)) {
    return true;
  }
  if (params.target?.kind === "group") {
    return Boolean(params.groupHasContents) && !params.confirmContents;
  }
  return (
    !!params.sessionId &&
    params.closeSession &&
    (params.checking || !!params.checkError || params.blockingBindings.length > 0)
  );
}

export function resolveDeleteConfirmLabelKey(
  target: DeleteTarget | undefined,
  sessionId: string | null,
  closeSession: boolean,
): "forms.removeTitle" | "forms.deleteAndClose" | "forms.confirmDelete" {
  if (target?.kind === "group") {
    return "forms.removeTitle";
  }
  return sessionId && closeSession ? "forms.deleteAndClose" : "forms.confirmDelete";
}

export function buildDeleteOptions(
  target: DeleteTarget | undefined,
  sessionId: string | null,
  closeSession: boolean,
): DeleteOptions {
  if (target?.kind === "room") {
    return { closeSession };
  }
  if (target?.kind === "channel") {
    return { closeSession: target.node.status !== "archived" && closeSession };
  }
  return { closeSession: !!sessionId && closeSession };
}

export function useRoomDeletion(deps: {
  removeRoom: (roomId: string, options?: DeleteRoomOptions) => Promise<void>;
  isActiveRoom: (roomId: string) => boolean;
  onAfterActiveRoomDeleted: () => Promise<void>;
  onRoomDeleted: () => void;
}) {
  const target = ref<Room>();
  const deleting = ref(false);
  const error = ref<MessageDescriptor | null>(null);
  const partial = ref<RoomDeletionPartial>();

  function open(room: Room): void {
    error.value = null;
    partial.value = undefined;
    target.value = room;
  }

  function close(): void {
    if (deleting.value) {
      return;
    }
    target.value = undefined;
    error.value = null;
    partial.value = undefined;
  }

  async function confirm({ closeSession }: DeleteOptions): Promise<boolean> {
    const room = target.value;
    if (!room || deleting.value || partial.value) {
      return false;
    }
    const wasActive = deps.isActiveRoom(room.id);
    deleting.value = true;
    error.value = null;
    try {
      await deps.removeRoom(room.id, { closeSession });
    } catch (caught) {
      if (caught instanceof ApiClientError && caught.roomDeletionPartial?.roomId === room.id) {
        partial.value = caught.roomDeletionPartial;
        error.value = describeApiError(caught, "errors.room_delete_partial");
        if (wasActive) {
          await deps.onAfterActiveRoomDeleted();
        }
        return false;
      }
      error.value = describeApiError(caught, "errors.remove");
      return false;
    } finally {
      deleting.value = false;
    }
    target.value = undefined;
    partial.value = undefined;
    deps.onRoomDeleted();
    if (wasActive) {
      await deps.onAfterActiveRoomDeleted();
    }
    return true;
  }

  return {
    target,
    deleting,
    error,
    partial,
    open,
    close,
    confirm,
  };
}
