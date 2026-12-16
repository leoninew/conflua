import { describe, expect, it, vi } from "vitest";
import { effectScope } from "vue";

import {
  buildDeleteOptions,
  canRemoveWorktreeFromPreview,
  defaultBranchDeleteState,
  defaultCloseSessionState,
  isDeleteConfirmBlocked,
  isDeleteDialogLocked,
  resolveChannelDeleteDetailKey,
  resolveDeleteConfirmLabelKey,
  resolveWorktreeBlockReasonKey,
  resolveWorktreeBranchBlockReasonKey,
  resolveWorktreeCleanupFailureKey,
  useRoomDeletion,
} from "@/domains/room/roomDeleteDialog";
import type { DeleteTarget } from "@/domains/room/roomDeleteDialog";
import { ApiClientError } from "@/services/api";
import type { Channel, WorktreeRemovalPreview } from "@/services/channelApi";

import { roomFixture } from "../../fixtures/room";

function channelFixture(overrides: Partial<Channel> = {}): Channel {
  return {
    id: "channel-api",
    roomId: "room-1",
    name: "API",
    description: "",
    workingPath: "D:/project",
    isDefault: false,
    status: "active",
    workspaceKind: "existing",
    createdAt: null,
    ...overrides,
  };
}

function worktreePreviewFixture(
  overrides: Partial<WorktreeRemovalPreview> = {},
): WorktreeRemovalPreview {
  return {
    channelId: "channel-wt",
    workingPath: "D:/project-ai-mcp",
    branch: "conflua/ai-mcp",
    baseBranch: "develop",
    baseCommit: "8b5c02f123",
    directoryExists: true,
    isValidWorktree: true,
    isDirty: false,
    uncommittedChangesCount: 0,
    currentBranch: "conflua/ai-mcp",
    branchMatchesChannel: true,
    branchExists: true,
    branchCheckedOutElsewhere: false,
    unmergedCommitCount: 0,
    isBranchMergedOrUnchanged: true,
    canRemoveWorktree: true,
    worktreeBlockReason: null,
    canDeleteBranch: true,
    requiresForceDeleteBranch: false,
    branchBlockReason: null,
    ...overrides,
  };
}

describe("RoomDeleteDialog logic", () => {
  it("computes lock, block state, labels, and confirm options across target kinds", () => {
    const fixture = roomFixture();
    const roomTarget: DeleteTarget = { kind: "room", node: fixture.room };
    const channelTarget: DeleteTarget = { kind: "channel", node: channelFixture() };
    const archivedChannelTarget: DeleteTarget = {
      kind: "channel",
      node: { ...channelFixture(), status: "archived" },
    };
    const memberTarget: DeleteTarget = { kind: "member", node: fixture.members[1] };
    const groupTarget: DeleteTarget = {
      kind: "group",
      node: { id: "grp-1", name: "Core", parentGroupId: null },
    };

    expect(buildDeleteOptions(roomTarget, null, true)).toEqual({ closeSession: true });
    expect(buildDeleteOptions(roomTarget, null, false)).toEqual({ closeSession: false });
    expect(buildDeleteOptions(channelTarget, null, true)).toEqual({ closeSession: true });
    expect(buildDeleteOptions(channelTarget, null, false)).toEqual({ closeSession: false });
    expect(buildDeleteOptions(archivedChannelTarget, null, true)).toEqual({ closeSession: false });
    expect(buildDeleteOptions(groupTarget, null, true)).toEqual({ closeSession: false });
    expect(buildDeleteOptions(memberTarget, "sess-1", true)).toEqual({ closeSession: true });
    expect(buildDeleteOptions(memberTarget, "sess-1", false)).toEqual({ closeSession: false });

    expect(defaultCloseSessionState(roomTarget)).toBe(true);
    expect(defaultCloseSessionState(channelTarget)).toBe(true);
    expect(defaultCloseSessionState(groupTarget)).toBe(true);
    expect(
      defaultCloseSessionState({
        kind: "member",
        node: { ...fixture.members[1], presence: "offline" },
      }),
    ).toBe(false);
    expect(
      defaultCloseSessionState({
        kind: "member",
        node: { ...fixture.members[1], presence: "available" },
      }),
    ).toBe(true);
    expect(
      defaultCloseSessionState({
        kind: "member",
        node: { ...fixture.members[1], presence: "busy" },
      }),
    ).toBe(true);
    expect(
      defaultCloseSessionState({
        kind: "member",
        node: { ...fixture.members[1], presence: "unknown" },
      }),
    ).toBe(true);

    expect(resolveDeleteConfirmLabelKey(roomTarget, null, true)).toBe("forms.confirmDelete");
    expect(resolveDeleteConfirmLabelKey(roomTarget, null, false)).toBe("forms.confirmDelete");
    expect(resolveDeleteConfirmLabelKey(memberTarget, "sess-1", true)).toBe("forms.deleteAndClose");
    expect(resolveDeleteConfirmLabelKey(memberTarget, "sess-1", false)).toBe("forms.confirmDelete");
    expect(resolveDeleteConfirmLabelKey(groupTarget, null, false)).toBe("forms.removeTitle");

    expect(
      isDeleteConfirmBlocked({
        target: roomTarget,
        confirmContents: false,
        sessionId: null,
        closeSession: false,
        checking: false,
        blockingBindings: [],
      }),
    ).toBe(false);

    expect(
      isDeleteConfirmBlocked({
        target: groupTarget,
        groupHasContents: true,
        confirmContents: false,
        sessionId: null,
        closeSession: false,
        checking: false,
        blockingBindings: [],
      }),
    ).toBe(true);

    const partial = {
      roomId: fixture.room.id,
      sessionCloseFailures: [
        {
          sessionId: "sess-1",
          code: "session_close_rejected",
          status: "rejected" as const,
          bindings: [],
        },
      ],
    };
    expect(isDeleteDialogLocked({ roomDeletionPartial: partial })).toBe(true);
    expect(
      isDeleteDialogLocked({
        channelDeletionPartial: {
          channelId: channelTarget.node.id,
          sessionCloseFailures: partial.sessionCloseFailures,
        },
      }),
    ).toBe(true);
    expect(
      isDeleteConfirmBlocked({
        target: roomTarget,
        roomDeletionPartial: partial,
        confirmContents: false,
        sessionId: null,
        closeSession: true,
        checking: false,
        blockingBindings: [],
      }),
    ).toBe(true);
  });

  it("submits room deletion with closeSession option and handles partial recovery", async () => {
    const room = roomFixture().room;
    const removeRoom = vi.fn().mockResolvedValueOnce(undefined);
    const onAfterActiveRoomDeleted = vi.fn().mockResolvedValue(undefined);
    const onRoomDeleted = vi.fn();

    const scope = effectScope();
    try {
      const flow = scope.run(() =>
        useRoomDeletion({
          removeRoom,
          isActiveRoom: (id) => id === room.id,
          onAfterActiveRoomDeleted,
          onRoomDeleted,
        }),
      )!;

      flow.open(room);
      expect(flow.target.value).toEqual(room);
      expect(await flow.confirm({ closeSession: false })).toBe(true);
      expect(removeRoom).toHaveBeenCalledWith(room.id, { closeSession: false });
      expect(onRoomDeleted).toHaveBeenCalledOnce();
      expect(onAfterActiveRoomDeleted).toHaveBeenCalledOnce();
      expect(flow.target.value).toBeUndefined();

      const partial = {
        roomId: room.id,
        sessionCloseFailures: [
          {
            sessionId: "sess-1",
            code: "session_close_unknown",
            status: "unknown" as const,
            bindings: [],
          },
        ],
      };
      removeRoom.mockRejectedValueOnce(
        new ApiClientError("Partial room delete", "http_error", {
          code: "room_delete_partial",
          outcome: "partial",
          status: 503,
          requestId: "req_room_partial",
          roomDeletionPartial: partial,
        }),
      );

      flow.open(room);
      expect(await flow.confirm({ closeSession: true })).toBe(false);
      expect(removeRoom).toHaveBeenLastCalledWith(room.id, { closeSession: true });
      expect(flow.target.value).toEqual(room);
      expect(flow.partial.value).toEqual(partial);
      expect(flow.error.value).toEqual({
        key: "errors.room_delete_partial",
        requestId: "req_room_partial",
      });
      expect(onAfterActiveRoomDeleted).toHaveBeenCalledTimes(2);
      expect(onRoomDeleted).toHaveBeenCalledTimes(1);

      expect(await flow.confirm({ closeSession: true })).toBe(false);
      expect(removeRoom).toHaveBeenCalledTimes(2);

      flow.close();
      expect(flow.target.value).toBeUndefined();
      expect(flow.partial.value).toBeUndefined();
      expect(flow.error.value).toBeNull();
    } finally {
      scope.stop();
    }
  });

  it("handles strategy-3 worktree channel deletion options, defaults, guards, and reason keys", () => {
    const activeWorktreeTarget: DeleteTarget = {
      kind: "channel",
      node: channelFixture({
        id: "channel-wt",
        workspaceKind: "worktree",
        workingPath: "D:/project-ai-mcp",
        branch: "conflua/ai-mcp",
        baseBranch: "develop",
      }),
    };
    const archivedWorktreeTarget: DeleteTarget = {
      kind: "channel",
      node: channelFixture({
        id: "channel-wt-arch",
        status: "archived",
        workspaceKind: "worktree",
        workingPath: "D:/project-old",
        branch: "conflua/old",
      }),
    };

    // Default unchecked removeWorktree keeps deleteBranch/forceDeleteBranch false.
    expect(
      buildDeleteOptions(activeWorktreeTarget, null, true, {
        removeWorktree: false,
        deleteBranch: true,
        forceDeleteBranch: true,
      }),
    ).toEqual({
      closeSession: true,
      removeWorktree: false,
      deleteBranch: false,
      forceDeleteBranch: false,
    });

    // Checking removeWorktree on active channel forces closeSession=true even if unchecked.
    expect(
      buildDeleteOptions(activeWorktreeTarget, null, false, {
        removeWorktree: true,
        deleteBranch: true,
        forceDeleteBranch: false,
      }),
    ).toEqual({
      closeSession: true,
      removeWorktree: true,
      deleteBranch: true,
      forceDeleteBranch: false,
    });

    // Explicit force delete requires deleteBranch=true.
    expect(
      buildDeleteOptions(activeWorktreeTarget, null, true, {
        removeWorktree: true,
        deleteBranch: true,
        forceDeleteBranch: true,
      }),
    ).toEqual({
      closeSession: true,
      removeWorktree: true,
      deleteBranch: true,
      forceDeleteBranch: true,
    });
    expect(
      buildDeleteOptions(activeWorktreeTarget, null, true, {
        removeWorktree: true,
        deleteBranch: false,
        forceDeleteBranch: true,
      }),
    ).toEqual({
      closeSession: true,
      removeWorktree: true,
      deleteBranch: false,
      forceDeleteBranch: false,
    });

    // Archived worktree channel keeps closeSession=false even when removing worktree.
    expect(
      buildDeleteOptions(archivedWorktreeTarget, null, true, {
        removeWorktree: true,
        deleteBranch: true,
        forceDeleteBranch: false,
      }),
    ).toEqual({
      closeSession: false,
      removeWorktree: true,
      deleteBranch: true,
      forceDeleteBranch: false,
    });

    // Branch deletion defaults by merge state.
    const cleanMerged = worktreePreviewFixture();
    const unmerged = worktreePreviewFixture({
      isBranchMergedOrUnchanged: false,
      unmergedCommitCount: 3,
      requiresForceDeleteBranch: true,
    });
    const switched = worktreePreviewFixture({
      branchMatchesChannel: false,
      currentBranch: "feature/manual",
      canDeleteBranch: false,
      branchBlockReason: "worktree_branch_switched",
    });
    const dirty = worktreePreviewFixture({
      isDirty: true,
      uncommittedChangesCount: 2,
      canRemoveWorktree: false,
      worktreeBlockReason: "worktree_dirty",
    });

    expect(defaultBranchDeleteState(cleanMerged)).toEqual({
      deleteBranch: true,
      forceDeleteBranch: false,
    });
    expect(defaultBranchDeleteState(unmerged)).toEqual({
      deleteBranch: false,
      forceDeleteBranch: false,
    });
    expect(defaultBranchDeleteState(switched)).toEqual({
      deleteBranch: false,
      forceDeleteBranch: false,
    });

    expect(canRemoveWorktreeFromPreview(cleanMerged, false, undefined)).toBe(true);
    expect(canRemoveWorktreeFromPreview(dirty, false, undefined)).toBe(false);
    expect(canRemoveWorktreeFromPreview(cleanMerged, true, undefined)).toBe(false);
    expect(
      canRemoveWorktreeFromPreview(cleanMerged, false, { key: "errors.worktreePreviewLoad" }),
    ).toBe(false);

    // Channel-only delete stays unblocked even when worktree is dirty.
    expect(
      isDeleteConfirmBlocked({
        target: activeWorktreeTarget,
        confirmContents: false,
        sessionId: null,
        closeSession: true,
        checking: false,
        blockingBindings: [],
        removeWorktree: false,
        worktreePreview: dirty,
      }),
    ).toBe(false);

    // Confirm is blocked if removeWorktree is true while preview disallows it.
    expect(
      isDeleteConfirmBlocked({
        target: activeWorktreeTarget,
        confirmContents: false,
        sessionId: null,
        closeSession: true,
        checking: false,
        blockingBindings: [],
        removeWorktree: true,
        worktreePreview: dirty,
      }),
    ).toBe(true);

    // Detail copy switches away from "unaffected working directory" when removing worktree.
    expect(resolveChannelDeleteDetailKey({ archived: false, removeWorktree: false })).toBe(
      "forms.removeActiveChannel",
    );
    expect(resolveChannelDeleteDetailKey({ archived: false, removeWorktree: true })).toBe(
      "forms.removeActiveChannelWithWorktree",
    );
    expect(resolveChannelDeleteDetailKey({ archived: true, removeWorktree: false })).toBe(
      "forms.removeChannel",
    );
    expect(resolveChannelDeleteDetailKey({ archived: true, removeWorktree: true })).toBe(
      "forms.removeArchivedChannelWithWorktree",
    );

    // Block and cleanup failure keys map cleanly with safe fallbacks.
    expect(resolveWorktreeBlockReasonKey("worktree_dirty")).toBe("errors.worktree_dirty");
    expect(resolveWorktreeBlockReasonKey("worktree_identity_mismatch")).toBe(
      "errors.worktree_identity_mismatch",
    );
    expect(resolveWorktreeBranchBlockReasonKey("worktree_branch_switched")).toBe(
      "channel.worktreeBranchSwitchedBlocked",
    );
    expect(resolveWorktreeBranchBlockReasonKey("worktree_branch_in_use")).toBe(
      "channel.worktreeBranchInUseBlocked",
    );
    expect(resolveWorktreeCleanupFailureKey("worktree_remove_failed")).toBe(
      "errors.worktree_remove_failed",
    );
    expect(resolveWorktreeCleanupFailureKey("worktree_branch_delete_failed")).toBe(
      "errors.worktree_branch_delete_failed",
    );
    expect(resolveWorktreeCleanupFailureKey("unknown_internal_code")).toBe(
      "errors.worktree_git_failed",
    );
  });
});
