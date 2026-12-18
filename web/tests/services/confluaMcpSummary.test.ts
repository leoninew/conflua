import { describe, expect, it } from "vitest";

import {
  formatConfluaMcpSummary,
  formatJsonDetail,
  renderConfluaMcpSummary,
} from "@/services/memberTerminal";

describe("confluaMcpSummary", () => {
  it("maps message, context, catalog, task, member, channel, queue and image actions to i18n keys", () => {
    expect(
      formatConfluaMcpSummary({
        tool: "message_publish",
        category: "message",
        actionKey: "message_publish",
        fields: { seq: 5, recipientCount: 2, replyToSeq: 3, preview: "Done with T03" },
      }),
    ).toEqual({
      summaryKey: "terminal.confluaMcp.messagePublishWithSeq",
      summaryParams: { seq: 5 },
      badgeText: "↩ #3",
      previewText: "Done with T03",
    });

    expect(
      formatConfluaMcpSummary({
        tool: "message_publish",
        category: "message",
        actionKey: "message_publish",
        fields: { recipientCount: 1 },
      }),
    ).toEqual({
      summaryKey: "terminal.confluaMcp.messagePublish",
      summaryParams: {},
      badgeText: "@1",
    });

    expect(
      formatConfluaMcpSummary({
        tool: "member_context",
        category: "context",
        actionKey: "member_context",
        fields: { count: 12, keyword: "drawer" },
      }),
    ).toEqual({
      summaryKey: "terminal.confluaMcp.memberContextWithCount",
      summaryParams: { count: 12 },
      previewText: "drawer",
    });

    expect(
      formatConfluaMcpSummary({
        tool: "member_catalog",
        category: "member",
        actionKey: "member_catalog",
        fields: { memberCount: 4, channelName: "main" },
      }),
    ).toEqual({
      summaryKey: "terminal.confluaMcp.memberCatalogWithCount",
      summaryParams: { memberCount: 4 },
      badgeText: "main",
    });

    expect(
      formatConfluaMcpSummary({
        tool: "task_update",
        category: "task",
        actionKey: "task_update",
        fields: { taskSeq: 4, status: "done", title: "T03 state" },
      }),
    ).toEqual({
      summaryKey: "terminal.confluaMcp.taskUpdateWithStatus",
      summaryParams: { taskSeq: 4, status: "done" },
      statusKey: "tasks.states.done",
      previewText: "T03 state",
    });

    expect(
      formatConfluaMcpSummary({
        tool: "member_add",
        category: "member",
        actionKey: "member_add",
        fields: { memberName: "前端开发", runtime: "antigravity" },
      }),
    ).toEqual({
      summaryKey: "terminal.confluaMcp.memberAddWithName",
      summaryParams: { memberName: "前端开发" },
      badgeText: "antigravity",
    });

    expect(
      formatConfluaMcpSummary({
        tool: "member_close_session",
        category: "member",
        actionKey: "member_close_session",
        fields: { memberName: "前端开发", runtime: "codex" },
      }),
    ).toEqual({
      summaryKey: "terminal.confluaMcp.memberCloseSessionWithName",
      summaryParams: { memberName: "前端开发" },
      badgeText: "codex",
    });

    expect(
      formatConfluaMcpSummary({
        tool: "channel_archive",
        category: "channel",
        actionKey: "channel_archive",
        fields: { channelName: "legacy" },
      }),
    ).toEqual({
      summaryKey: "terminal.confluaMcp.channelArchiveWithName",
      summaryParams: { channelName: "legacy" },
    });

    expect(
      formatConfluaMcpSummary({
        tool: "queue_clear",
        category: "queue",
        actionKey: "queue_clear",
        fields: { count: 3 },
      }),
    ).toEqual({
      summaryKey: "terminal.confluaMcp.queueClearWithCount",
      summaryParams: { count: 3 },
    });

    expect(
      formatConfluaMcpSummary({
        tool: "image_upload",
        category: "message",
        actionKey: "image_upload",
        fields: { filename: "preview.png" },
      }),
    ).toEqual({
      summaryKey: "terminal.confluaMcp.imageUploadWithFilename",
      summaryParams: { filename: "preview.png" },
    });
  });

  it("normalizes dot/prefix action aliases, falls back to generic, and localizes task status via renderConfluaMcpSummary", () => {
    expect(
      formatConfluaMcpSummary({
        tool: "mcp__conflua__message_publication_get",
        category: "message",
        actionKey: "publication.get",
        fields: { seq: 9, status: "delivered" },
      }),
    ).toEqual({
      summaryKey: "terminal.confluaMcp.messagePublicationGetWithSeq",
      summaryParams: { seq: 9 },
      badgeText: "delivered",
    });

    expect(
      formatConfluaMcpSummary({
        tool: "preferences_get",
        category: "preferences",
        actionKey: "generic",
        fields: { errorMessage: "Timeout" },
      }),
    ).toEqual({
      summaryKey: "terminal.confluaMcp.generic",
      summaryParams: { tool: "preferences_get" },
      previewText: "Timeout",
    });

    const rendered = renderConfluaMcpSummary(
      {
        tool: "task_update",
        category: "task",
        actionKey: "task_update",
        fields: { taskSeq: 1, status: "done", title: "Drawer" },
      },
      (key, params) => {
        if (key === "tasks.states.done") {
          return "已完成";
        }
        if (key === "terminal.confluaMcp.taskUpdateWithStatus") {
          return `更新任务 T${params?.taskSeq} → ${params?.status}`;
        }
        return key;
      },
    );
    expect(rendered).toEqual({
      summaryText: "更新任务 T1 → 已完成",
      previewText: "Drawer",
    });
  });

  it("pretty-prints objects and nested JSON strings while leaving plain text untouched", () => {
    expect(formatJsonDetail(null)).toBe("");
    expect(formatJsonDetail(undefined)).toBe("");
    expect(formatJsonDetail("plain text output")).toBe("plain text output");
    expect(formatJsonDetail("{not valid json}")).toBe("{not valid json}");
    expect(formatJsonDetail('{"a":1,"b":"ok"}')).toBe('{\n  "a": 1,\n  "b": "ok"\n}');
    expect(
      formatJsonDetail({
        content: [{ type: "text", text: '{"requestId":"req_1","data":{"seq":5}}' }],
      }),
    ).toBe(
      JSON.stringify(
        {
          content: [{ type: "text", text: { requestId: "req_1", data: { seq: 5 } } }],
        },
        null,
        2,
      ),
    );
  });
});
