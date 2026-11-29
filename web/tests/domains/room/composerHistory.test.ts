import { describe, expect, it } from "vitest";

import {
  createComposerHistory,
  humanHistoryMessages,
  type ComposerHistoryEntry,
} from "@/domains/room/composerHistory";
import type { RoomMessage } from "@/services/roomApi";

import { roomFixture } from "../../fixtures/room";

function message(
  id: string,
  seq: number,
  senderId: string,
  content: string,
  capabilities: RoomMessage["capabilities"] = [],
): RoomMessage {
  return {
    id,
    publicationId: `pub-${id}`,
    seq,
    senderId,
    senderName: senderId,
    content,
    capabilities,
    mentionedMemberIds: [],
    recipientIds: [],
    replyToMessageId: null,
    createdAt: "2026-11-29T00:00:00Z",
    deliveries: [],
  };
}

describe("composer history", () => {
  it("filters only human messages in chronological order", () => {
    const { members } = roomFixture();
    const messages = [
      message("m1", 1, "user", "第一条"),
      message("m2", 2, "frontend-worker", "助手回复"),
      message("m3", 3, "user", "第二条\n多行"),
      message("m4", 4, "backend-worker", "另一条回复"),
    ];

    expect(humanHistoryMessages(messages, members)).toEqual([
      { id: "m1", content: "第一条", capabilities: [] },
      { id: "m3", content: "第二条\n多行", capabilities: [] },
    ]);
  });

  it("ignores arrow keys when there is unsent content, whitespace, empty history, or arrow down on empty input", () => {
    const history = createComposerHistory();
    const entries: ComposerHistoryEntry[] = [{ id: "m1", content: "上一条" }];

    expect(history.step("up", "正在输入", entries)).toEqual({ handled: false });
    expect(history.step("down", "正在输入", entries)).toEqual({ handled: false });
    expect(history.step("up", " ", entries)).toEqual({ handled: false });
    expect(history.step("up", "\n", entries)).toEqual({ handled: false });
    expect(history.step("down", "", entries)).toEqual({ handled: false });
    expect(history.step("up", "", [])).toEqual({ handled: false });
    expect(history.isBrowsing()).toBe(false);
  });

  it("navigates up through history, stops at oldest, steps down, and clears after the last message", () => {
    const history = createComposerHistory();
    const skill = { type: "skill", id: "dev-check", name: "dev-check" } as const;
    const mcp = { type: "mcp_server", id: "srv-1", name: "docs" } as const;
    const entries: ComposerHistoryEntry[] = [
      { id: "m1", content: "第一条\n第二行" },
      { id: "m2", content: "用 [dev-check](skill:dev-check) 检查", capabilities: [skill, mcp] },
      { id: "m3", content: "最后一条" },
    ];

    expect(history.step("up", "", entries)).toEqual({
      handled: true,
      action: "fill",
      entry: entries[2],
      skills: [],
    });
    expect(history.isBrowsing()).toBe(true);

    expect(history.step("up", entries[2].content, entries)).toEqual({
      handled: true,
      action: "fill",
      entry: entries[1],
      skills: [skill],
    });

    expect(history.step("up", entries[1].content, entries)).toEqual({
      handled: true,
      action: "fill",
      entry: entries[0],
      skills: [],
    });

    expect(history.step("up", entries[0].content, entries)).toEqual({
      handled: true,
      action: "stay",
    });

    expect(history.step("down", entries[0].content, entries)).toEqual({
      handled: true,
      action: "fill",
      entry: entries[1],
      skills: [skill],
    });

    expect(history.step("down", entries[1].content, entries)).toEqual({
      handled: true,
      action: "fill",
      entry: entries[2],
      skills: [],
    });

    expect(history.step("down", entries[2].content, entries)).toEqual({
      handled: true,
      action: "clear",
    });
    expect(history.isBrowsing()).toBe(false);
    expect(history.step("down", "", entries)).toEqual({ handled: false });
  });

  it("exits browsing when reset after manual edits and restarts from the latest once cleared", () => {
    const history = createComposerHistory();
    const entries: ComposerHistoryEntry[] = [
      { id: "m1", content: "旧消息" },
      { id: "m2", content: "新消息" },
    ];

    expect(history.step("up", "", entries)).toMatchObject({ action: "fill", entry: entries[1] });
    history.reset();
    expect(history.isBrowsing()).toBe(false);

    expect(history.step("up", "新消息（已修改）", entries)).toEqual({ handled: false });
    expect(history.step("down", "新消息（已修改）", entries)).toEqual({ handled: false });

    expect(history.step("up", "", entries)).toMatchObject({ action: "fill", entry: entries[1] });
  });

  it("tracks the active message by id when older or newer messages arrive and exits safely if removed", () => {
    const history = createComposerHistory();
    const initial: ComposerHistoryEntry[] = [
      { id: "m2", content: "第二条" },
      { id: "m3", content: "第三条" },
    ];

    expect(history.step("up", "", initial)).toMatchObject({ action: "fill", entry: initial[1] });

    const expanded: ComposerHistoryEntry[] = [
      { id: "m1", content: "更早消息" },
      ...initial,
      { id: "m4", content: "刚收到的人类消息" },
    ];

    expect(history.step("up", "第三条", expanded)).toMatchObject({
      action: "fill",
      entry: expanded[1],
    });
    expect(history.step("down", "第二条", expanded)).toMatchObject({
      action: "fill",
      entry: expanded[2],
    });
    expect(history.step("down", "第三条", expanded)).toMatchObject({
      action: "fill",
      entry: expanded[3],
    });

    expect(history.step("up", "刚收到的人类消息", [])).toEqual({ handled: false });
    expect(history.isBrowsing()).toBe(false);
  });
});
