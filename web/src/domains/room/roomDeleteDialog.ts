import { ref } from "vue";

import type { MessageDescriptor } from "@/i18n";
import en from "@/i18n/en";
import { ApiClientError, describeApiError } from "@/services/api";
import type {
  ChannelDeletionPartial,
  GroupRemovalPartial,
  RoomDeletionPartial,
  SessionBinding,
} from "@/services/api";
import type {
  Channel,
  WorktreeBlockReason,
  WorktreeBranchBlockReason,
  WorktreeRemovalPreview,
} from "@/services/channelApi";
import type { DeleteRoomOptions, Member, MemberGroup, Room } from "@/services/roomApi";

export type DeleteTarget =
  | { kind: "room"; node: Room }
  | { kind: "channel"; node: Channel }
  | { kind: "member"; node: Member }
  | { kind: "group"; node: MemberGroup };

export type DeleteOptions = {
  closeSession: boolean;
  removeWorktree?: boolean;
  deleteBranch?: boolean;
  forceDeleteBranch?: boolean;
};

export type WorktreeDeleteSelection = {
  removeWorktree: boolean;
  deleteBranch: boolean;
  forceDeleteBranch: boolean;
};

export function defaultCloseSessionState(target: DeleteTarget | undefined): boolean {
  if (target?.kind === "member") {
    return target.node.presence !== "offline";
  }
  return true;
}

export function canRemoveWorktreeFromPreview(
  preview: WorktreeRemovalPreview | undefined,
  loading: boolean,
  error: MessageDescriptor | undefined,
): boolean {
  return !loading && !error && Boolean(preview?.canRemoveWorktree);
}

export function defaultBranchDeleteState(preview: WorktreeRemovalPreview | undefined): {
  deleteBranch: boolean;
  forceDeleteBranch: boolean;
} {
  if (
    !preview ||
    !preview.branchExists ||
    !preview.canDeleteBranch ||
    preview.requiresForceDeleteBranch
  ) {
    return { deleteBranch: false, forceDeleteBranch: false };
  }
  return { deleteBranch: true, forceDeleteBranch: false };
}

export function resolveChannelDeleteDetailKey(params: {
  archived: boolean;
  removeWorktree: boolean;
}):
  | "forms.removeActiveChannel"
  | "forms.removeChannel"
  | "forms.removeActiveChannelWithWorktree"
  | "forms.removeArchivedChannelWithWorktree" {
  if (params.removeWorktree) {
    return params.archived
      ? "forms.removeArchivedChannelWithWorktree"
      : "forms.removeActiveChannelWithWorktree";
  }
  return params.archived ? "forms.removeChannel" : "forms.removeActiveChannel";
}

export function resolveWorktreeBlockReasonKey(
  reason: WorktreeBlockReason | null | undefined,
): string {
  switch (reason) {
    case "worktree_dirty":
      return "errors.worktree_dirty";
    case "worktree_identity_mismatch":
      return "errors.worktree_identity_mismatch";
    case "worktree_git_unavailable":
      return "errors.worktree_git_unavailable";
    case "worktree_git_failed":
    default:
      return "errors.worktree_git_failed";
  }
}

export function resolveWorktreeBranchBlockReasonKey(
  reason: WorktreeBranchBlockReason | null | undefined,
): string {
  switch (reason) {
    case "worktree_branch_missing":
      return "channel.worktreeBranchAlreadyMissing";
    case "worktree_branch_switched":
      return "channel.worktreeBranchSwitchedBlocked";
    case "worktree_branch_in_use":
      return "channel.worktreeBranchInUseBlocked";
    case "worktree_git_unavailable":
      return "errors.worktree_git_unavailable";
    case "worktree_git_failed":
    default:
      return "errors.worktree_git_failed";
  }
}

export function resolveWorktreeCleanupFailureKey(code: string): string {
  return Object.hasOwn(en.errors, code) ? `errors.${code}` : "errors.worktree_git_failed";
}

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
  removeWorktree?: boolean;
  worktreePreviewLoading?: boolean;
  worktreePreviewError?: MessageDescriptor;
  worktreePreview?: WorktreeRemovalPreview;
}): boolean {
  if (isDeleteDialogLocked(params)) {
    return true;
  }
  if (params.target?.kind === "group") {
    return Boolean(params.groupHasContents) && !params.confirmContents;
  }
  if (
    params.target?.kind === "channel" &&
    params.target.node.workspaceKind === "worktree" &&
    params.removeWorktree
  ) {
    return !canRemoveWorktreeFromPreview(
      params.worktreePreview,
      Boolean(params.worktreePreviewLoading),
      params.worktreePreviewError,
    );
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
  worktree?: WorktreeDeleteSelection,
): DeleteOptions {
  if (target?.kind === "room") {
    return { closeSession };
  }
  if (target?.kind === "channel") {
    const isWorktree = target.node.workspaceKind === "worktree";
    const removeWorktree = isWorktree && Boolean(worktree?.removeWorktree);
    const effectiveCloseSession =
      target.node.status !== "archived" && (removeWorktree ? true : closeSession);
    if (!isWorktree) {
      return { closeSession: effectiveCloseSession };
    }
    const deleteBranch = removeWorktree && Boolean(worktree?.deleteBranch);
    const forceDeleteBranch = deleteBranch && Boolean(worktree?.forceDeleteBranch);
    return {
      closeSession: effectiveCloseSession,
      removeWorktree,
      deleteBranch,
      forceDeleteBranch,
    };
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
