import { createPinia, setActivePinia } from "pinia";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { shouldDismissActivityDrawerOnPointerDown } from "@/domains/room/MemberActivityDrawer.vue";
import {
  markContextMenuDismissEvent,
  openContextMenu,
  resetContextMenuForTest,
} from "@/services/contextMenu";
import type { Member, RoomMetadata, RoomSnapshot } from "@/services/roomApi";
import { useMemberActivityStore } from "@/stores/memberActivity";
import { resetInstanceStores } from "@/stores/remoteSession";
import { useToastsStore } from "@/stores/toasts";

const interruptRoomMemberMock = vi.fn();
const fetchRoomMetadataMock = vi.fn();

vi.mock("@/services/roomApi", async () => {
  const actual = await vi.importActual<Record<string, unknown>>("@/services/roomApi");
  return {
    ...actual,
    interruptRoomMember: (...args: unknown[]) => interruptRoomMemberMock(...args),
    fetchRoomMetadata: (...args: unknown[]) => fetchRoomMetadataMock(...args),
  };
});

function makeMember(overrides: Partial<Member> = {}): Member {
  return {
    id: "agent-1",
    name: "Dev",
    kind: "agent",
    presence: "busy",
    hostingMode: "managed",
    sessionId: "sess-1",
    createdAt: "2026-12-31T00:00:00Z",
    ...overrides,
  } as Member;
}

function makeSnapshot(members: Member[]): RoomSnapshot {
  return {
    room: {
      id: "room-a",
      name: "Project A",
      workspacePath: "D:/a",
      rawWorkspacePath: "D:/a",
      description: "",
    },
    channelId: "ch-a1",
    status: "active",
    members,
    sessions: [
      {
        id: "sess-1",
        name: "dev-session",
        runtime: "codex",
      },
    ],
    groups: [],
    messages: [],
  } as unknown as RoomSnapshot;
}

describe("useMemberActivityStore", () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    interruptRoomMemberMock.mockReset();
    fetchRoomMetadataMock.mockReset();
  });

  it("opens only hosted non-offline agents, scopes visibility per project, and restores on return", () => {
    const store = useMemberActivityStore();
    store.setActiveScope({ roomId: "room-a", channelId: "ch-a1" });

    expect(
      store.open({
        roomId: "room-a",
        roomName: "Project A",
        channelId: "ch-a1",
        channelName: "general",
        isDefaultChannel: true,
        member: makeMember({ hostingMode: "external" }),
      }),
    ).toBe(false);
    expect(store.isOpen).toBe(false);

    expect(
      store.open({
        roomId: "room-a",
        roomName: "Project A",
        channelId: "ch-a1",
        channelName: "general",
        isDefaultChannel: true,
        member: makeMember(),
      }),
    ).toBe(true);
    expect(store.isOpen).toBe(true);

    // Same project, different channel: stays visible with original bound channel.
    store.setActiveScope({ roomId: "room-a", channelId: "ch-a2" });
    expect(store.isOpen).toBe(true);
    expect(store.target?.channelId).toBe("ch-a1");

    // Switching to Project B hides Project A's drawer without discarding it.
    store.setActiveScope({ roomId: "room-b", channelId: "ch-b1" });
    expect(store.isOpen).toBe(false);
    expect(store.target).toBeNull();
    store.syncFromRoom({
      roomId: "room-b",
      roomName: "Project B",
      channelId: "ch-b1",
      channelName: "other",
      isDefaultChannel: false,
      snapshot: makeSnapshot([]),
    });
    expect(store.isOpen).toBe(false);

    // closeForMember ignores matching memberId in another room/channel.
    store.closeForMember("room-b", "ch-b1", "agent-1");
    expect(store.targetsByRoom["room-a"]).toBeDefined();

    // Opening another agent in Project B keeps Project A's drawer isolated and intact.
    expect(
      store.open({
        roomId: "room-b",
        roomName: "Project B",
        channelId: "ch-b1",
        channelName: "other",
        isDefaultChannel: false,
        member: makeMember({ id: "agent-b", name: "QA" }),
      }),
    ).toBe(true);
    expect(store.target?.member.id).toBe("agent-b");

    // Closing Project B only clears Project B.
    store.close();
    expect(store.isOpen).toBe(false);

    // Returning to Project A restores Project A's drawer automatically.
    store.setActiveScope({ roomId: "room-a", channelId: "ch-a1" });
    expect(store.isOpen).toBe(true);
    expect(store.target?.roomId).toBe("room-a");
    expect(store.target?.channelId).toBe("ch-a1");
    expect(store.target?.member.id).toBe("agent-1");

    // Syncing the bound room/channel updates member presence and closes when removed/external.
    store.syncFromRoom({
      roomId: "room-a",
      roomName: "Project A Renamed",
      channelId: "ch-a1",
      channelName: "dev",
      isDefaultChannel: false,
      snapshot: makeSnapshot([makeMember({ presence: "available" })]),
    });
    expect(store.target?.roomName).toBe("Project A Renamed");
    expect(store.target?.member.presence).toBe("available");
    expect(store.target?.runtime).toBe("codex");

    store.syncFromRoom({
      roomId: "room-a",
      channelId: "ch-a1",
      snapshot: makeSnapshot([makeMember({ hostingMode: "external" })]),
    });
    expect(store.isOpen).toBe(false);
  });

  it("toggles drawer open for a member, closes on repeat toggle for same member, and switches seamlessly to another member", () => {
    const store = useMemberActivityStore();
    store.setActiveScope({ roomId: "room-a", channelId: "ch-a1" });

    const targetA = {
      roomId: "room-a",
      roomName: "Project A",
      channelId: "ch-a1",
      channelName: "general",
      isDefaultChannel: true,
      member: makeMember({ id: "agent-1", name: "Dev" }),
    };
    const targetB = {
      roomId: "room-a",
      roomName: "Project A",
      channelId: "ch-a1",
      channelName: "general",
      isDefaultChannel: true,
      member: makeMember({ id: "agent-2", name: "QA", sessionId: "sess-2" }),
    };

    expect(store.toggle(targetA)).toBe(true);
    expect(store.isOpen).toBe(true);
    expect(store.target?.member.id).toBe("agent-1");

    expect(store.toggle(targetA)).toBe(false);
    expect(store.isOpen).toBe(false);
    expect(store.target).toBeNull();

    expect(store.toggle(targetA)).toBe(true);
    expect(store.target?.member.id).toBe("agent-1");

    expect(store.toggle(targetB)).toBe(true);
    expect(store.isOpen).toBe(true);
    expect(store.target?.member.id).toBe("agent-2");
  });

  it("tracks live session progress case-insensitively and clears on completion or reset", () => {
    const store = useMemberActivityStore();

    store.applyLiveProgress({
      type: "member_activity_progress",
      channelId: "ch-a1",
      sessionId: "Sess-ABC",
      turnId: "turn-1",
      stepCount: 0,
      startedAt: "2027-01-02T10:00:00.000Z",
      isRunning: true,
    });
    expect(store.getLiveProgress("sess-abc")).toEqual({
      channelId: "ch-a1",
      sessionId: "Sess-ABC",
      turnId: "turn-1",
      stepCount: 0,
      startedAt: "2027-01-02T10:00:00.000Z",
      isRunning: true,
    });

    // Preserves startedAt when a subsequent frame for the same turn omits startedAt
    store.applyLiveProgress({
      type: "member_activity_progress",
      channelId: "ch-a1",
      sessionId: "sess-abc",
      turnId: "turn-1",
      stepCount: 3,
      startedAt: null,
      isRunning: true,
    });
    expect(store.getLiveProgress("SESS-ABC")).toMatchObject({
      stepCount: 3,
      startedAt: "2027-01-02T10:00:00.000Z",
      isRunning: true,
    });

    // Clears entry when isRunning becomes false
    store.applyLiveProgress({
      type: "member_activity_progress",
      channelId: "ch-a1",
      sessionId: "sess-abc",
      turnId: "turn-1",
      stepCount: 3,
      startedAt: null,
      isRunning: false,
    });
    expect(store.getLiveProgress("sess-abc")).toBeUndefined();

    // Clears all progress entries on store reset
    store.applyLiveProgress({
      type: "member_activity_progress",
      channelId: "ch-a1",
      sessionId: "sess-xyz",
      turnId: "turn-2",
      stepCount: 2,
      startedAt: "2027-01-02T10:01:00.000Z",
      isRunning: true,
    });
    store.reset();
    expect(store.liveProgressBySession).toEqual({});
  });

  it("interrupts the bound room/channel/member and updates the remembered project target across switches", async () => {
    const store = useMemberActivityStore();
    const toasts = useToastsStore();
    store.setActiveScope({ roomId: "room-a", channelId: "ch-a1" });

    store.open({
      roomId: "room-a",
      roomName: "Project A",
      channelId: "ch-a1",
      channelName: "dev",
      isDefaultChannel: false,
      member: makeMember({ presence: "busy" }),
    });

    interruptRoomMemberMock.mockResolvedValue({ status: "interrupted" });
    fetchRoomMetadataMock.mockResolvedValue({
      room: { id: "room-a", name: "Project A" },
      members: [makeMember({ presence: "available" })],
      sessions: [{ id: "sess-1", name: "dev-session", runtime: "codex" }],
      groups: [],
    } as unknown as RoomMetadata);

    const interruptPromise = store.interruptTarget();
    // Even if user switches to Project B mid-request, Project A's remembered state updates cleanly.
    store.setActiveScope({ roomId: "room-b", channelId: "ch-b1" });
    await interruptPromise;

    expect(interruptRoomMemberMock).toHaveBeenCalledWith("room-a", "agent-1", "ch-a1");
    expect(fetchRoomMetadataMock).toHaveBeenCalledWith("room-a", undefined, "ch-a1");
    expect(store.isOpen).toBe(false);
    expect(store.targetsByRoom["room-a"]?.member.presence).toBe("available");
    expect(toasts.items.at(-1)).toMatchObject({
      tone: "success",
      message: { key: "notice.memberInterrupted", params: { name: "Dev" } },
    });

    store.setPendingMessage("room-a", "ch-a1", "agent-1");
    expect(store.consumePendingMessage("room-b", "ch-b1")).toBeUndefined();
    expect(store.consumePendingMessage("room-a", "ch-a1")).toBe("agent-1");
    expect(store.consumePendingMessage("room-a", "ch-a1")).toBeUndefined();

    // Switching remote instance clears all remembered project drawers.
    store.setPendingMessage("room-a", "ch-a1", "agent-1");
    resetInstanceStores();
    expect(store.targetsByRoom).toEqual({});
    expect(store.isOpen).toBe(false);
    expect(store.pendingMessageRequest).toBeNull();
  });

  it("dismisses on outside primary pointerdown while ignoring drawer internals, project navigation, activity triggers, and modals", () => {
    const insideTarget = { closest: () => null };
    const drawer = { contains: (node: Node) => node === (insideTarget as unknown as Node) };
    const outsideTarget = { closest: () => null };
    const projectTabTarget = {
      closest: (selector: string) => (selector.includes(".app-navigation") ? {} : null),
    };
    const activityTriggerTarget = {
      closest: (selector: string) =>
        selector.includes(".sidebar-member-activity-button") ? {} : null,
    };
    const modalTarget = {
      closest: (selector: string) => (selector.includes('[role="dialog"]') ? {} : null),
    };

    expect(
      shouldDismissActivityDrawerOnPointerDown(
        { pointerType: "mouse", button: 0, target: outsideTarget as unknown as EventTarget },
        drawer,
      ),
    ).toBe(true);
    expect(
      shouldDismissActivityDrawerOnPointerDown(
        { pointerType: "touch", button: 0, target: outsideTarget as unknown as EventTarget },
        drawer,
      ),
    ).toBe(true);
    expect(
      shouldDismissActivityDrawerOnPointerDown(
        { pointerType: "mouse", button: 2, target: outsideTarget as unknown as EventTarget },
        drawer,
      ),
    ).toBe(false);
    expect(
      shouldDismissActivityDrawerOnPointerDown(
        { pointerType: "mouse", button: 0, target: insideTarget as unknown as EventTarget },
        drawer,
      ),
    ).toBe(false);
    expect(
      shouldDismissActivityDrawerOnPointerDown(
        { pointerType: "mouse", button: 0, target: projectTabTarget as unknown as EventTarget },
        drawer,
      ),
    ).toBe(false);
    expect(
      shouldDismissActivityDrawerOnPointerDown(
        {
          pointerType: "mouse",
          button: 0,
          target: activityTriggerTarget as unknown as EventTarget,
        },
        drawer,
      ),
    ).toBe(false);
    expect(
      shouldDismissActivityDrawerOnPointerDown(
        { pointerType: "mouse", button: 0, target: modalTarget as unknown as EventTarget },
        drawer,
      ),
    ).toBe(false);

    // Resize handles never close the drawer on pointerdown
    const resizeHandleTarget = {
      closest: (selector: string) => (selector.includes("[data-resize-handle]") ? {} : null),
    };
    const drawerResizeHandleTarget = {
      closest: (selector: string) => (selector.includes("[data-drawer-resize-handle]") ? {} : null),
    };
    expect(
      shouldDismissActivityDrawerOnPointerDown(
        {
          pointerType: "mouse",
          button: 0,
          target: resizeHandleTarget as unknown as EventTarget,
        },
        drawer,
      ),
    ).toBe(false);
    expect(
      shouldDismissActivityDrawerOnPointerDown(
        {
          pointerType: "mouse",
          button: 0,
          target: drawerResizeHandleTarget as unknown as EventTarget,
        },
        drawer,
      ),
    ).toBe(false);

    // Context menu host interaction and consumed dismiss events never close the drawer
    const contextMenuHostTarget = {
      closest: (selector: string) => (selector.includes("[data-context-menu-host]") ? {} : null),
    };
    expect(
      shouldDismissActivityDrawerOnPointerDown(
        {
          pointerType: "mouse",
          button: 0,
          target: contextMenuHostTarget as unknown as EventTarget,
        },
        drawer,
      ),
    ).toBe(false);

    const markedEvent = {
      pointerType: "mouse",
      button: 0,
      target: outsideTarget as unknown as EventTarget,
    } as unknown as PointerEvent;
    markContextMenuDismissEvent(markedEvent);
    expect(shouldDismissActivityDrawerOnPointerDown(markedEvent, drawer)).toBe(false);

    vi.stubGlobal("window", {
      matchMedia: () => ({
        matches: false,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      }),
    });
    openContextMenu({
      x: 10,
      y: 10,
      items: [{ id: "a", label: "A", onSelect: vi.fn() }],
    });
    expect(
      shouldDismissActivityDrawerOnPointerDown(
        { pointerType: "mouse", button: 0, target: outsideTarget as unknown as EventTarget },
        drawer,
      ),
    ).toBe(false);
    resetContextMenuForTest();
    vi.unstubAllGlobals();
  });
});
