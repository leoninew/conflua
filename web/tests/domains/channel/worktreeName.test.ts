import { describe, expect, it } from "vitest";

import {
  deriveWorktreeSlug,
  previewSiblingWorktreePath,
  validateWorktreeName,
} from "@/domains/channel/worktreeName";

describe("worktreeName", () => {
  it("validates optional ASCII slugs", () => {
    expect(validateWorktreeName("")).toBeUndefined();
    expect(validateWorktreeName("  ")).toBeUndefined();
    expect(validateWorktreeName("AI-MCP_1")).toBeUndefined();
    expect(validateWorktreeName("bad slug")).toBe("validation.worktreeName");
    expect(validateWorktreeName("-leading")).toBe("validation.worktreeName");
    expect(validateWorktreeName("con")).toBe("validation.worktreeNameReserved");
  });

  it("derives readable slugs and sibling previews", () => {
    const now = new Date("2026-12-05T03:00:00Z");
    expect(deriveWorktreeSlug("1205 题目 AI-MCP", now)).toBe("1205-ai-mcp");
    expect(deriveWorktreeSlug("题目录入优化", now)).toBe("wt-1205-1");
    expect(
      previewSiblingWorktreePath("D:\\SourceCodes\\mywork\\conflua", "题目录入", "AI-MCP", now),
    ).toBe("D:/SourceCodes/mywork/conflua-ai-mcp");
    expect(previewSiblingWorktreePath("/workspace/conflua", "1205 AI-MCP", "", now)).toBe(
      "/workspace/conflua-1205-ai-mcp",
    );
    expect(previewSiblingWorktreePath("D:/", "API", "api", now)).toBeUndefined();
    expect(previewSiblingWorktreePath("//server/share", "API", "api", now)).toBeUndefined();
    expect(previewSiblingWorktreePath("//server/share/conflua", "API", "api", now)).toBe(
      "//server/share/conflua-api",
    );
  });
});
