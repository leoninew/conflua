import { effectScope } from "vue";
import type { EffectScope } from "vue";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { draftSnapshot, useRoomDraft } from "@/domains/room/useRoomDraft";
import { formatSkillReference, referencedCapabilities } from "@/domains/room/inlineSkills";
import { channelResourceKey } from "@/services/cacheKeys";
import { createMessageDraftStorage } from "@/stores/messageDrafts";

describe("room draft editing", () => {
  const saved = new Map<string, string>();
  const storage = createMessageDraftStorage({
    getItem: (key) => saved.get(key) ?? null,
    setItem: (key, value) => saved.set(key, value),
    removeItem: (key) => saved.delete(key),
  });
  const scopes: EffectScope[] = [];

  function editor() {
    const scope = effectScope();
    scopes.push(scope);
    return scope.run(() => useRoomDraft(storage))!;
  }

  beforeEach(() => {
    vi.useFakeTimers();
    saved.clear();
  });
  afterEach(() => {
    scopes.splice(0).forEach((scope) => scope.stop());
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it("debounces model persistence by 300ms and restores drafts in a new editor", () => {
    const first = editor();
    first.open("room");
    first.drafts.value.room.content = "  已提交中文\nnext line  ";
    first.drafts.value.room.capabilities = [{ type: "skill", id: "skill", name: "example" }];
    first.drafts.value.room.replyToMessageId = "quote";

    // Not written synchronously on every keystroke before 300ms debounce
    expect(storage.load("room")).toBeUndefined();
    vi.advanceTimersByTime(299);
    expect(storage.load("room")).toBeUndefined();
    vi.advanceTimersByTime(1);

    expect(storage.load("room")?.content).toBe("  已提交中文\nnext line  ");
    const restored = editor();
    restored.open("room");
    expect(restored.drafts.value.room).toEqual(first.drafts.value.room);
  });

  it("flushes pending draft immediately on pagehide without waiting for debounce", () => {
    const fakeWindow = new EventTarget();
    vi.stubGlobal("window", fakeWindow);

    const editing = editor();
    editing.open("room");
    editing.drafts.value.room.content = "unsaved before tab close";
    expect(storage.load("room")).toBeUndefined();

    fakeWindow.dispatchEvent(new Event("pagehide"));
    expect(storage.load("room")?.content).toBe("unsaved before tab close");
  });

  it("flushes and keeps each room's text, routing and quote while switching rooms", () => {
    const editing = editor();
    editing.open("first");
    editing.drafts.value.first = {
      content: "first draft",
      mentionedMemberIds: ["member"],
      replyToMessageId: "quote",
    };
    editing.open("second");
    editing.drafts.value.second.content = "second draft";
    editing.open("first");

    expect(editing.drafts.value.first).toEqual(storage.load("first"));
    expect(storage.load("second")?.content).toBe("second draft");
  });

  it("restores inline skill positions and identities together with the quoted message", () => {
    const skill = { type: "skill", id: "skill-check", name: "dev-check" } as const;
    const marker = formatSkillReference(skill);
    const content = `@Architect   前文🙂 ${marker}\n再用 ${marker} 检查  `;
    const memberMentions = [{ id: "member", name: "Architect", start: 0, end: 10 }];
    const editing = editor();
    editing.open("room");
    editing.drafts.value.room = {
      content,
      mentionedMemberIds: ["member"],
      memberMentions,
      capabilities: referencedCapabilities(content, [skill]),
      replyToMessageId: "quote",
    };
    vi.advanceTimersByTime(300);

    const restored = editor();
    restored.open("room");
    const draft = restored.drafts.value.room;

    expect(draft.content).toBe(content);
    expect(draft.replyToMessageId).toBe("quote");
    expect(draft.capabilities).toEqual([skill]);
    expect(draft.memberMentions).toEqual(memberMentions);
    expect(referencedCapabilities(draft.content, draft.capabilities ?? [])).toEqual([skill]);
  });

  it("persists cleared text and cancelled quotes without restoring old content", () => {
    const editing = editor();
    editing.open("room");
    editing.drafts.value.room.content = "old content";
    editing.drafts.value.room.replyToMessageId = "quote";
    editing.drafts.value.room.content = "";
    vi.advanceTimersByTime(300);

    expect(storage.load("room")?.replyToMessageId).toBe("quote");
    editing.drafts.value.room.replyToMessageId = undefined;
    vi.advanceTimersByTime(300);
    expect(storage.load("room")).toBeUndefined();
    editing.open("room");
    expect(editing.drafts.value.room.content).toBe("");
  });

  it("restores an editable draft independently of a cached publication and respects clearing it", () => {
    const original = {
      content: "  @Worker  ",
      mentionedMemberIds: ["agent"],
      memberMentions: [{ id: "agent", name: "Worker", start: 2, end: 9 }],
    };
    storage.save("room", original);
    const pending = {
      publicationId: "original-id",
      content: "sent snapshot",
      mentionedMemberIds: ["original-member"],
    };
    const key = channelResourceKey("room", "publication");
    saved.set(key, JSON.stringify(pending));
    const editing = editor();
    editing.open("room");
    expect(editing.drafts.value.room).toEqual(original);
    editing.drafts.value.room.content = "corrected text";
    vi.advanceTimersByTime(300);
    const restored = editor();
    restored.open("room");
    expect(restored.drafts.value.room.content).toBe("corrected text");
    restored.drafts.value.room = { content: "", mentionedMemberIds: [] };
    vi.advanceTimersByTime(300);
    const reopened = editor();
    reopened.open("room");
    expect(reopened.drafts.value.room.content).toBe("");
    expect(saved.get(key)).toBe(JSON.stringify(pending));
  });

  it("flushes debounced edits inside finish() and clears sent content while retaining routing", () => {
    const editing = editor();
    editing.open("other");
    editing.drafts.value.other.content = "other draft";
    editing.open("sent");
    editing.drafts.value.sent = {
      content: "sent text",
      mentionedMemberIds: ["member"],
      capabilities: [{ type: "skill", id: "skill", name: "example" }],
      replyToMessageId: "quote",
    };
    const sent = editing.drafts.value.sent;
    // Even without waiting 300ms, finish() flushes and validates cleanly
    expect(editing.finish("sent", sent, draftSnapshot(sent))).toBe(true);

    expect(storage.load("sent")).toEqual({
      content: "",
      mentionedMemberIds: ["member"],
    });
    expect(storage.load("other")?.content).toBe("other draft");
    const restored = editor();
    restored.open("sent");
    expect(restored.drafts.value.sent.content).toBe("");
    expect(restored.drafts.value.sent.mentionedMemberIds).toEqual(["member"]);
    expect(restored.drafts.value.sent.capabilities).toBeUndefined();
    expect(restored.drafts.value.sent.replyToMessageId).toBeUndefined();
  });
});
