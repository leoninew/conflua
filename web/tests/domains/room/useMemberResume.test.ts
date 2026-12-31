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

  it.each([
    ["session_not_found", "rejected", "thread_read", undefined, 409, "session_not_found"],
    ["session_not_found", "rejected", "thread_history", undefined, 409, "memberResumeSessionLost"],
    [
      "session_binding_changed",
      "partial",
      "binding_check",
      undefined,
      409,
      "memberResumeBindingChanged",
    ],
    [
      "session_resume_unknown",
      "partial",
      "observation_save",
      undefined,
      503,
      "memberResumeObservationSave",
    ],
    ["session_error", "partial", "session_state_check", true, 409, "memberResumeUnarchivedError"],
    [
      "session_identity_mismatch",
      "partial",
      "session_state_check",
      true,
      503,
      "memberResumeUnarchivedIdentity",
    ],
    [
      "session_resume_rejected",
      "partial",
      "thread_resume",
      true,
      409,
      "memberResumeUnarchivedRejected",
    ],
    [
      "session_resume_unknown",
      "unknown",
      "thread_resume",
      true,
      503,
      "memberResumeUnarchivedUnknown",
    ],
    ["session_resume_unknown", "unknown", "thread_resume", undefined, 503, "memberResumeUnknown"],
  ] as const)(
    "shows the confirmed result for %s/%s/%s (unarchived=%s)",
    async (code, outcome, phase, unarchived, status, key) => {
      vi.mocked(resumeRoomMember).mockRejectedValueOnce(
        new ApiClientError("private", "http_error", {
          code,
          phase,
          outcome,
          unarchived,
          status,
          requestId: "req-resume",
        }),
      );
      const state = harness();
      await state.resumeMember(offlineMember());

      expect(state.toasts.items[0]).toMatchObject({
        tone: "error",
        message: { key: `errors.${key}`, requestId: "req-resume" },
      });
      expect(state.refresh).toHaveBeenCalledWith("room", "channel", undefined);
    },
  );

  it.each(["network_error", "timeout", "contract_mismatch"] as const)(
    "shows an unconfirmed result for %s and reports a refresh failure separately",
    async (kind) => {
      vi.mocked(resumeRoomMember).mockRejectedValueOnce(
        new ApiClientError("private", kind, { requestId: "req-resume" }),
      );
      const state = harness();
      state.refresh.mockRejectedValueOnce(new Error("private refresh error"));
      await state.resumeMember(offlineMember());
      expect(state.toasts.items.map((toast) => toast.message)).toEqual([
        { key: "errors.memberResumeUnknown", requestId: "req-resume" },
        { key: "errors.sessionRefresh" },
      ]);
      expect(resumeRoomMember).toHaveBeenCalledTimes(1);
      expect(state.resumingMemberIds.value).toEqual([]);
    },
  );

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

  it("resumes offline members with bounded concurrency and shows a single summary toast", async () => {
    const first = offlineMember({ id: "m1", name: "甲" });
    const online = offlineMember({ id: "m-online", name: "在线", presence: "available" });
    const second = offlineMember({ id: "m2", name: "乙", presence: "unknown" });
    const third = offlineMember({ id: "m3", name: "丙" });
    const fourth = offlineMember({ id: "m4", name: "丁", presence: "unknown" });

    const resolvers = new Map<string, (result: ChangedMember) => void>();
    vi.mocked(resumeRoomMember).mockImplementation(
      (_roomId, memberId) =>
        new Promise((resolve) => {
          resolvers.set(memberId, resolve);
        }),
    );

    const state = harness();
    const run = state.resumeMembers([first, online, second, third, fourth, first]);

    expect(state.batchResuming.value).toBe(true);
    expect(resumeRoomMember).toHaveBeenCalledTimes(3);
    expect(resumeRoomMember).toHaveBeenNthCalledWith(1, "room", "m1", "channel");
    expect(resumeRoomMember).toHaveBeenNthCalledWith(2, "room", "m2", "channel");
    expect(resumeRoomMember).toHaveBeenNthCalledWith(3, "room", "m3", "channel");
    expect(state.resumingMemberIds.value).toEqual(["m1", "m2", "m3"]);

    // Overlapping batch trigger in same scope is ignored
    await state.resumeMembers([fourth]);
    expect(resumeRoomMember).toHaveBeenCalledTimes(3);

    // Completing any in-flight member immediately dispatches the next queued member
    resolvers.get("m2")!(resumedReceipt(second));
    await vi.waitFor(() => {
      expect(resumeRoomMember).toHaveBeenCalledTimes(4);
    });
    expect(resumeRoomMember).toHaveBeenNthCalledWith(4, "room", "m4", "channel");
    expect(state.resumingMemberIds.value).toEqual(["m1", "m3", "m4"]);

    resolvers.get("m1")!(resumedReceipt(first));
    resolvers.get("m3")!(resumedReceipt(third));
    resolvers.get("m4")!(resumedReceipt(fourth));
    await run;

    expect(state.batchResuming.value).toBe(false);
    expect(state.resumingMemberIds.value).toEqual([]);
    expect(state.refresh).toHaveBeenCalledTimes(1);
    expect(state.refresh).toHaveBeenCalledWith(
      "room",
      "channel",
      expect.objectContaining({ id: "m4" }),
    );
    expect(state.toasts.items).toHaveLength(1);
    expect(state.toasts.items[0]).toMatchObject({
      tone: "success",
      message: { key: "notice.membersResumed", params: { count: 4 } },
    });
  });

  it("continues resuming remaining members when one fails and reports partial summary", async () => {
    const first = offlineMember({ id: "m1", name: "甲" });
    const second = offlineMember({ id: "m2", name: "乙" });
    vi.mocked(resumeRoomMember)
      .mockRejectedValueOnce(new ApiClientError("failed", "http_error", { status: 409 }))
      .mockResolvedValueOnce(resumedReceipt(second));

    const state = harness();
    await state.resumeMembers([first, second]);

    expect(resumeRoomMember).toHaveBeenCalledTimes(2);
    expect(state.refresh).toHaveBeenCalledTimes(1);
    expect(state.refresh).toHaveBeenCalledWith("room", "channel", undefined);
    expect(state.toasts.items).toHaveLength(1);
    expect(state.toasts.items[0]).toMatchObject({
      tone: "error",
      message: { key: "notice.membersResumePartial", params: { succeeded: 1, failed: 1 } },
    });
  });

  it("stops dispatching queued batch resumes when switching channels mid-run", async () => {
    const members = [
      offlineMember({ id: "m1", name: "甲" }),
      offlineMember({ id: "m2", name: "乙" }),
      offlineMember({ id: "m3", name: "丙" }),
      offlineMember({ id: "m4", name: "丁" }),
    ];
    const resolvers = new Map<string, (result: ChangedMember) => void>();
    vi.mocked(resumeRoomMember).mockImplementation(
      (_roomId, memberId) =>
        new Promise((resolve) => {
          resolvers.set(memberId, resolve);
        }),
    );

    const state = harness();
    const run = state.resumeMembers(members);
    expect(resumeRoomMember).toHaveBeenCalledTimes(3);

    state.channel.value = "other-channel";
    expect(state.batchResuming.value).toBe(false);

    for (const member of members.slice(0, 3)) {
      resolvers.get(member.id)!(resumedReceipt(member));
    }
    await run;

    expect(resumeRoomMember).toHaveBeenCalledTimes(3);
    expect(state.toasts.items).toEqual([]);
  });
});
