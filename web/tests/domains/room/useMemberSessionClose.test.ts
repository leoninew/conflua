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
});
