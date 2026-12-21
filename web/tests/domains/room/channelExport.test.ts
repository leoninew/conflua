import { afterEach, describe, expect, it, vi } from "vitest";

import {
  EXPORT_MAX_PAGES,
  EXPORT_PAGE_LIMIT,
  buildChannelExportFilename,
  buildMessageExportFilename,
  downloadMarkdownFile,
  fetchAllChannelMessages,
  formatChannelMarkdownExport,
  formatMessageMarkdownExport,
} from "@/domains/room/channelExport";
import type { Member, MessagePage, RoomMessage } from "@/services/roomApi";

function makeMessage(seq: number, overrides: Partial<RoomMessage> = {}): RoomMessage {
  return {
    id: `msg-${seq}`,
    publicationId: `pub-${seq}`,
    seq,
    senderId: "m-user",
    senderName: "用户",
    content: `Message ${seq}`,
    mentionedMemberIds: [],
    recipientIds: ["m-agent"],
    replyToMessageId: null,
    createdAt: `2026-12-17T08:00:${String(seq).padStart(2, "0")}Z`,
    deliveries: [],
    ...overrides,
  };
}

const members: Member[] = [
  {
    id: "m-user",
    kind: "human",
    sessionId: null,
    groupId: null,
    name: "用户",
    initials: "用户",
    presence: "available",
    activity: "",
    activitySource: "human",
    observedAt: null,
    deletedAt: null,
  },
  {
    id: "m-agent",
    kind: "agent",
    sessionId: "sess-1",
    groupId: null,
    name: "前端开发-1",
    initials: "前",
    presence: "available",
    activity: "",
    activitySource: "codex",
    observedAt: null,
    deletedAt: null,
  },
];

describe("channelExport", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  it("pages backwards, deduplicates, sorts ascending, and marks truncation at maxPages", async () => {
    expect(EXPORT_MAX_PAGES).toBe(50);
    expect(EXPORT_PAGE_LIMIT).toBe(100);

    const fetcher = vi
      .fn<() => Promise<MessagePage>>()
      .mockResolvedValueOnce({
        messages: [makeMessage(3), makeMessage(4)],
        hasMore: true,
        nextBeforeSeq: 3,
        hasNewer: false,
      })
      .mockResolvedValueOnce({
        messages: [makeMessage(1), makeMessage(2), makeMessage(3)],
        hasMore: false,
        nextBeforeSeq: null,
        hasNewer: true,
      });

    const full = await fetchAllChannelMessages("room-1", "ch-1", { fetcher });
    expect(full.truncated).toBe(false);
    expect(full.messages.map((m) => m.seq)).toEqual([1, 2, 3, 4]);
    expect(fetcher).toHaveBeenNthCalledWith(1, "room-1", { limit: 100 }, undefined, "ch-1");
    expect(fetcher).toHaveBeenNthCalledWith(
      2,
      "room-1",
      { beforeSeq: 3, limit: 100 },
      undefined,
      "ch-1",
    );

    const cappedFetcher = vi.fn<() => Promise<MessagePage>>().mockResolvedValue({
      messages: [makeMessage(10)],
      hasMore: true,
      nextBeforeSeq: 9,
      hasNewer: false,
    });
    const capped = await fetchAllChannelMessages("room-1", "ch-1", {
      fetcher: cappedFetcher,
      maxPages: 1,
      pageLimit: 10,
    });
    expect(capped.truncated).toBe(true);
    expect(capped.messages).toHaveLength(1);
  });

  it("formats Markdown with header, truncation notice, replies, and skill names", () => {
    const md = formatChannelMarkdownExport({
      roomName: "Conflua",
      channelName: "default",
      exportedAt: new Date("2026-12-17T08:30:00Z"),
      truncated: true,
      members,
      messages: [
        makeMessage(2, {
          senderId: "m-agent",
          senderName: "前端开发-1",
          recipientIds: ["m-user"],
          replyToMessageId: "msg-1",
          content: "已完成",
        }),
        makeMessage(1, {
          content: "请按 [dev-check](skill:dev-check) 检查",
          capabilities: [{ type: "skill", id: "dev-check", name: "dev-check" }],
        }),
      ],
    });

    expect(md).toContain("# Conflua / #default");
    expect(md).toContain("- Exported at: 2026-12-17T08:30:00.000Z");
    expect(md).toContain("- Messages: 2");
    expect(md).toContain("50-page limit");
    expect(md.indexOf("## #1")).toBeLessThan(md.indexOf("## #2"));
    expect(md).toContain("## #1 · 用户 (@前端开发-1) · 2026-12-17T08:00:01Z");
    expect(md).toContain("请按 /dev-check 检查");
    expect(md).toContain("> Reply to #1 (用户)");
  });

  it("builds safe export filenames and triggers Blob downloads cleanly", () => {
    const fixed = new Date(2026, 11, 17);
    expect(buildChannelExportFilename("Conflua / App", "feat: ux*", fixed)).toBe(
      "Conflua-App-feat-ux-20261217.md",
    );
    expect(buildMessageExportFilename("Conflua / App", "feat: ux*", 42, fixed)).toBe(
      "Conflua-App-feat-ux-msg-42-20261217.md",
    );
    expect(
      formatMessageMarkdownExport(
        makeMessage(1, {
          content: "# Report\n\nUse [dev-check](skill:dev-check)",
          capabilities: [{ type: "skill", id: "dev-check", name: "dev-check" }],
        }),
      ),
    ).toBe("# Report\n\nUse /dev-check\n");
    expect(formatMessageMarkdownExport(makeMessage(2, { content: "" }))).toBe("");

    const click = vi.fn();
    const remove = vi.fn();
    const appendChild = vi.fn();
    const anchor = { href: "", download: "", style: { display: "" }, click, remove };
    const createObjectURL = vi.fn(() => "blob:conflua/1");
    const revokeObjectURL = vi.fn();

    vi.stubGlobal("document", {
      createElement: () => anchor,
      body: { appendChild },
    });
    vi.stubGlobal("URL", { createObjectURL, revokeObjectURL });

    expect(downloadMarkdownFile("conflua-default-20261217.md", "# test\n")).toBe(true);
    expect(createObjectURL).toHaveBeenCalledOnce();
    expect(appendChild).toHaveBeenCalledWith(anchor);
    expect(anchor.download).toBe("conflua-default-20261217.md");
    expect(anchor.href).toBe("blob:conflua/1");
    expect(click).toHaveBeenCalledOnce();
    expect(remove).toHaveBeenCalledOnce();
    expect(revokeObjectURL).toHaveBeenCalledWith("blob:conflua/1");
  });
});
