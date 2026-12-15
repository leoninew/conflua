import { describe, expect, it } from "vitest";

import { validateWorktreeBaseBranch, validateWorktreeName } from "@/domains/channel/worktreeName";

describe("worktreeName", () => {
  it("validates optional ASCII slugs", () => {
    expect(validateWorktreeName("")).toBeUndefined();
    expect(validateWorktreeName("  ")).toBeUndefined();
    expect(validateWorktreeName("AI-MCP_1")).toBeUndefined();
    expect(validateWorktreeName("bad slug")).toBe("validation.worktreeName");
    expect(validateWorktreeName("-leading")).toBe("validation.worktreeName");
    expect(validateWorktreeName("con")).toBe("validation.worktreeNameReserved");
  });

  it("validates worktree base branch names consistently with git ref rules", () => {
    expect(validateWorktreeBaseBranch("")).toBeUndefined();
    expect(validateWorktreeBaseBranch("   ")).toBeUndefined();
    expect(validateWorktreeBaseBranch("develop")).toBeUndefined();
    expect(validateWorktreeBaseBranch("origin/release/1.2.0")).toBeUndefined();
    expect(validateWorktreeBaseBranch("8b5c02f")).toBeUndefined();
    expect(validateWorktreeBaseBranch(" feature/ai_mcp-1 ")).toBeUndefined();

    for (const invalid of [
      "-n",
      "--force",
      "@",
      "main..dev",
      "HEAD@{1}",
      "a//b",
      "/main",
      "main/",
      "main.",
      "feature./branch",
      ".hidden",
      "feature/.hidden",
      "feature/branch.lock",
      "bad branch",
      "bad\tbranch",
      "bad\nbranch",
      "main~1",
      "main^",
      "a:b",
      "a?b",
      "a*b",
      "a[0]",
      "a\\b",
    ]) {
      expect(validateWorktreeBaseBranch(invalid), invalid).toBe("validation.worktreeBaseBranch");
    }
  });
});
