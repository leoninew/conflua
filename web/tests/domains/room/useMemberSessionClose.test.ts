import { createPinia, setActivePinia } from "pinia";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ref } from "vue";

import { useMemberSessionClose } from "@/domains/room/useMemberSessionClose";
import { ApiClientError } from "@/services/api";
import { closeRoomMemberSession } from "@/services/roomApi";
import type { ChangedMember, Member } from "@/services/roomApi";
import { useToastsStore } from "@/stores/toasts";

import { roomFixture } from "../../fixtures/room";

vi.mock("@/services/roomApi", () => ({ closeRoomMemberSession: vi.fn() }));

function availableMember(overrides: Partial<Member> = {}): Member {
  return {
    ...roomFixture().members[1],
    presence: "available",
    ...overrides,
  };
}

function closedReceipt(member: Member): ChangedMember {
  const snapshot = roomFixture();
  return {
    ...member,
    presence: "offline",
    metadata: {
      room: snapshot.room,
      members: snapshot.members,
      groups: snapshot.groups,
      sessions: snapshot.sessions,
      eventId: snapshot.eventId,
      summary: snapshot.summary,
    },
  };
}

function harness() {
  const room = ref<string | undefined>("room");
  const channel = ref("channel");
  const refresh = vi.fn().mockResolvedValue(undefined);
  const close = useMemberSessionClose(
    () => room.value,
    () => channel.value,
    refresh,
  );
  return { room, channel, refresh, ...close, toasts: useToastsStore() };
}

describe("member session close", () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    const member = availableMember();
    vi.mocked(closeRoomMemberSession).mockReset().mockResolvedValue(closedReceipt(member));
  });

  it("closes an available bound member session, shows success toast and applies metadata", async () => {
    const member = availableMember();
    const receipt = closedReceipt(member);
    vi.mocked(closeRoomMemberSession).mockResolvedValueOnce(receipt);
    const state = harness();

    await state.closeMemberSession(member);

    expect(closeRoomMemberSession).toHaveBeenCalledWith("room", member.id, "channel");
    expect(state.toasts.items[0]).toMatchObject({
      tone: "success",
      message: { key: "notice.memberSessionClosed", params: { name: member.name } },
    });
    expect(state.refresh).toHaveBeenCalledWith("room", "channel", receipt);
    expect(state.closingSessionMemberIds.value).toEqual([]);
  });

  it("blocks duplicate submissions while awaiting response and ignores stale scope completion", async () => {
    let complete!: (result: ChangedMember) => void;
    vi.mocked(closeRoomMemberSession).mockReturnValueOnce(
      new Promise((resolve) => {
        complete = resolve;
      }),
    );
    const state = harness();
    const member = availableMember();
    const request = state.closeMemberSession(member);
    await state.closeMemberSession(member);

    expect(closeRoomMemberSession).toHaveBeenCalledTimes(1);
    expect(state.closingSessionMemberIds.value).toEqual([member.id]);

    state.channel.value = "other";
    expect(state.closingSessionMemberIds.value).toEqual([]);
    complete(closedReceipt(member));
    await request;
    expect(state.toasts.items).toEqual([]);
    expect(state.refresh).not.toHaveBeenCalled();
  });

  it("reports API errors and refreshes session status", async () => {
    vi.mocked(closeRoomMemberSession).mockRejectedValueOnce(
      new ApiClientError("busy", "http_error", { code: "member_busy", status: 409 }),
    );
    const state = harness();
    await state.closeMemberSession(availableMember());

    expect(state.toasts.items[0]).toMatchObject({
      tone: "error",
      message: { key: "errors.member_busy" },
    });
    expect(state.refresh).toHaveBeenCalledWith("room", "channel", undefined);
  });

  it("ignores busy, offline, unknown, unbound, human and deleted members", async () => {
    const state = harness();
    const members = roomFixture().members;
    await state.closeMemberSession({ ...members[0], presence: "busy" });
    await state.closeMemberSession(availableMember({ presence: "offline" }));
    await state.closeMemberSession(availableMember({ presence: "unknown" }));
    await state.closeMemberSession(availableMember({ sessionId: null }));
    await state.closeMemberSession(availableMember({ kind: "human" }));
    await state.closeMemberSession(availableMember({ deletedAt: "2026-11-29T00:00:00Z" }));
    expect(closeRoomMemberSession).not.toHaveBeenCalled();
  });

  it("closes available member sessions with bounded concurrency and shows a single summary toast", async () => {
    const first = availableMember({ id: "m1", name: "甲" });
    const busy = availableMember({ id: "m-busy", name: "忙碌", presence: "busy" });
    const offline = availableMember({ id: "m-offline", name: "离线", presence: "offline" });
    const second = availableMember({ id: "m2", name: "乙" });
    const third = availableMember({ id: "m3", name: "丙" });
    const fourth = availableMember({ id: "m4", name: "丁" });

    const resolvers = new Map<string, (result: ChangedMember) => void>();
    vi.mocked(closeRoomMemberSession).mockImplementation(
      (_roomId, memberId) =>
        new Promise((resolve) => {
          resolvers.set(memberId, resolve);
        }),
    );

    const state = harness();
    const run = state.closeMemberSessions([first, busy, offline, second, third, fourth, first]);

    expect(state.batchClosingSessions.value).toBe(true);
    expect(closeRoomMemberSession).toHaveBeenCalledTimes(3);
    expect(closeRoomMemberSession).toHaveBeenNthCalledWith(1, "room", "m1", "channel");
    expect(closeRoomMemberSession).toHaveBeenNthCalledWith(2, "room", "m2", "channel");
    expect(closeRoomMemberSession).toHaveBeenNthCalledWith(3, "room", "m3", "channel");
    expect(state.closingSessionMemberIds.value).toEqual(["m1", "m2", "m3"]);

    // Overlapping batch trigger in same scope is ignored
    await state.closeMemberSessions([fourth]);
    expect(closeRoomMemberSession).toHaveBeenCalledTimes(3);

    // Completing any in-flight member immediately dispatches the next queued member
    resolvers.get("m2")!(closedReceipt(second));
    await vi.waitFor(() => {
      expect(closeRoomMemberSession).toHaveBeenCalledTimes(4);
    });
    expect(closeRoomMemberSession).toHaveBeenNthCalledWith(4, "room", "m4", "channel");
    expect(state.closingSessionMemberIds.value).toEqual(["m1", "m3", "m4"]);

    resolvers.get("m1")!(closedReceipt(first));
    resolvers.get("m3")!(closedReceipt(third));
    resolvers.get("m4")!(closedReceipt(fourth));
    await run;

    expect(state.batchClosingSessions.value).toBe(false);
    expect(state.closingSessionMemberIds.value).toEqual([]);
    expect(state.refresh).toHaveBeenCalledTimes(1);
    expect(state.refresh).toHaveBeenCalledWith(
      "room",
      "channel",
      expect.objectContaining({ id: "m4" }),
    );
    expect(state.toasts.items).toHaveLength(1);
    expect(state.toasts.items[0]).toMatchObject({
      tone: "success",
      message: { key: "notice.memberSessionsClosed", params: { count: 4 } },
    });
  });

  it("shows single-member toast when batch close has only one closable member", async () => {
    const only = availableMember({ id: "m1", name: "甲" });
    const offline = availableMember({ id: "m-offline", name: "离线", presence: "offline" });
    vi.mocked(closeRoomMemberSession).mockResolvedValueOnce(closedReceipt(only));

    const state = harness();
    await state.closeMemberSessions([only, offline]);

    expect(closeRoomMemberSession).toHaveBeenCalledTimes(1);
    expect(state.toasts.items).toHaveLength(1);
    expect(state.toasts.items[0]).toMatchObject({
      tone: "success",
      message: { key: "notice.memberSessionClosed", params: { name: "甲" } },
    });
  });

  it("continues closing remaining sessions when one fails and reports partial or all-failed summary", async () => {
    const first = availableMember({ id: "m1", name: "甲" });
    const second = availableMember({ id: "m2", name: "乙" });
    vi.mocked(closeRoomMemberSession)
      .mockRejectedValueOnce(new ApiClientError("busy", "http_error", { status: 409 }))
      .mockResolvedValueOnce(closedReceipt(second));

    const state = harness();
    await state.closeMemberSessions([first, second]);

    expect(closeRoomMemberSession).toHaveBeenCalledTimes(2);
    expect(state.refresh).toHaveBeenCalledTimes(1);
    expect(state.refresh).toHaveBeenCalledWith("room", "channel", undefined);
    expect(state.toasts.items).toHaveLength(1);
    expect(state.toasts.items[0]).toMatchObject({
      tone: "error",
      message: { key: "notice.memberSessionsClosePartial", params: { succeeded: 1, failed: 1 } },
    });

    vi.mocked(closeRoomMemberSession)
      .mockRejectedValueOnce(new ApiClientError("busy", "http_error", { status: 409 }))
      .mockRejectedValueOnce(new ApiClientError("busy", "http_error", { status: 409 }));
    await state.closeMemberSessions([first, second]);

    expect(state.toasts.items[1]).toMatchObject({
      tone: "error",
      message: { key: "notice.memberSessionsCloseFailed", params: { failed: 2 } },
    });
  });

  it("stops dispatching queued batch closes when switching channels mid-run", async () => {
    const members = [
      availableMember({ id: "m1", name: "甲" }),
      availableMember({ id: "m2", name: "乙" }),
      availableMember({ id: "m3", name: "丙" }),
      availableMember({ id: "m4", name: "丁" }),
    ];
    const resolvers = new Map<string, (result: ChangedMember) => void>();
    vi.mocked(closeRoomMemberSession).mockImplementation(
      (_roomId, memberId) =>
        new Promise((resolve) => {
          resolvers.set(memberId, resolve);
        }),
    );

    const state = harness();
    const run = state.closeMemberSessions(members);
    expect(closeRoomMemberSession).toHaveBeenCalledTimes(3);

    state.channel.value = "other-channel";
    expect(state.batchClosingSessions.value).toBe(false);

    for (const member of members.slice(0, 3)) {
      resolvers.get(member.id)!(closedReceipt(member));
    }
    await run;

    expect(closeRoomMemberSession).toHaveBeenCalledTimes(3);
    expect(state.toasts.items).toEqual([]);
  });
});
