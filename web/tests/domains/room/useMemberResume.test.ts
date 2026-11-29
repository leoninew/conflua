import { createPinia, setActivePinia } from "pinia";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ref } from "vue";

import { useMemberResume } from "@/domains/room/useMemberResume";
import { ApiClientError } from "@/services/api";
import { resumeRoomMember } from "@/services/roomApi";
import type { ChangedMember, Member } from "@/services/roomApi";
import { useToastsStore } from "@/stores/toasts";

import { roomFixture } from "../../fixtures/room";

vi.mock("@/services/roomApi", () => ({ resumeRoomMember: vi.fn() }));

function offlineMember(overrides: Partial<Member> = {}): Member {
  return {
    ...roomFixture().members[0],
    presence: "offline",
    ...overrides,
  };
}

function resumedReceipt(member: Member): ChangedMember {
  const snapshot = roomFixture();
  return {
    ...member,
    presence: "available",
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
  const resume = useMemberResume(
    () => room.value,
    () => channel.value,
    refresh,
  );
  return { room, channel, refresh, ...resume, toasts: useToastsStore() };
}

describe("member session resume", () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    const member = offlineMember();
    vi.mocked(resumeRoomMember).mockReset().mockResolvedValue(resumedReceipt(member));
  });

  it.each(["offline", "unknown"] as const)(
    "resumes a bound %s member, shows success toast and refreshes metadata",
    async (presence) => {
      const member = offlineMember({ presence });
      const receipt = resumedReceipt(member);
      vi.mocked(resumeRoomMember).mockResolvedValueOnce(receipt);
      const state = harness();

      await state.resumeMember(member);

      expect(resumeRoomMember).toHaveBeenCalledWith("room", member.id, "channel");
      expect(state.toasts.items[0]).toMatchObject({
        tone: "success",
        message: { key: "notice.memberResumed", params: { name: member.name } },
      });
      expect(state.refresh).toHaveBeenCalledWith("room", "channel", receipt);
      expect(state.resumingMemberIds.value).toEqual([]);
    },
  );

  it("blocks repeated submissions for the same member while awaiting the response", async () => {
    let complete!: (result: ChangedMember) => void;
    vi.mocked(resumeRoomMember).mockReturnValueOnce(
      new Promise((resolve) => {
        complete = resolve;
      }),
    );
    const state = harness();
    const member = offlineMember();
    const request = state.resumeMember(member);
    await state.resumeMember(member);

    expect(resumeRoomMember).toHaveBeenCalledTimes(1);
    expect(state.resumingMemberIds.value).toEqual([member.id]);
    complete(resumedReceipt(member));
    await request;
    expect(state.resumingMemberIds.value).toEqual([]);
  });

  it("ignores stale completions after switching channels", async () => {
    let complete!: (result: ChangedMember) => void;
    vi.mocked(resumeRoomMember).mockReturnValueOnce(
      new Promise((resolve) => {
        complete = resolve;
      }),
    );
    const state = harness();
    const member = offlineMember();
    const request = state.resumeMember(member);
    state.channel.value = "other";

    expect(state.resumingMemberIds.value).toEqual([]);
    complete(resumedReceipt(member));
    await request;
    expect(state.toasts.items).toEqual([]);
    expect(state.refresh).not.toHaveBeenCalled();
  });

  it("maps resume error codes and preserves requestId while refreshing without receipt", async () => {
    vi.mocked(resumeRoomMember).mockRejectedValueOnce(
      new ApiClientError("safe", "http_error", {
        code: "session_not_found",
        requestId: "req-resume",
        status: 409,
      }),
    );
    const state = harness();
    await state.resumeMember(offlineMember());

    expect(state.toasts.items[0]).toMatchObject({
      tone: "error",
      message: { key: "errors.session_not_found", requestId: "req-resume" },
    });
    expect(state.refresh).toHaveBeenCalledWith("room", "channel", undefined);
  });

  it("keeps resume success separate from refresh failures", async () => {
    const state = harness();
    state.refresh.mockRejectedValueOnce(new Error("network"));
    await state.resumeMember(offlineMember());

    expect(state.toasts.items.map((toast) => toast.message.key)).toEqual([
      "notice.memberResumed",
      "errors.sessionRefresh",
    ]);
  });

  it("ignores available, busy, unbound, human and deleted members", async () => {
    const state = harness();
    const members = roomFixture().members;
    await state.resumeMember({ ...members[0], presence: "busy" });
    await state.resumeMember({ ...members[1], presence: "available" });
    await state.resumeMember(offlineMember({ sessionId: null }));
    await state.resumeMember(offlineMember({ kind: "human" }));
    await state.resumeMember(offlineMember({ deletedAt: "2026-11-29T00:00:00Z" }));
    expect(resumeRoomMember).not.toHaveBeenCalled();
  });
});
