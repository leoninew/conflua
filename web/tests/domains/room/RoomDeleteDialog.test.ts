import { describe, expect, it, vi } from "vitest";
import { effectScope } from "vue";

import {
  buildDeleteOptions,
  isDeleteConfirmBlocked,
  isDeleteDialogLocked,
  resolveDeleteConfirmLabelKey,
  useRoomDeletion,
} from "@/domains/room/roomDeleteDialog";
import type { DeleteTarget } from "@/domains/room/roomDeleteDialog";
import { ApiClientError } from "@/services/api";
import type { Channel } from "@/services/channelApi";

import { roomFixture } from "../../fixtures/room";

function channelFixture(): Channel {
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
});
