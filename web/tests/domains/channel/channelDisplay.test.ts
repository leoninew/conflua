import { describe, expect, it } from "vitest";

import {
  channelDescriptionTooltip,
  channelIconName,
  channelWorktreeTooltip,
  isWorktreeChannel,
} from "@/domains/channel/channelDisplay";

describe("channel display helpers", () => {
  it("identifies worktree channels only when workspaceKind is worktree", () => {
    expect(isWorktreeChannel({ workspaceKind: "worktree" })).toBe(true);
    expect(isWorktreeChannel({ workspaceKind: "existing" })).toBe(false);
    expect(isWorktreeChannel(undefined)).toBe(false);
    expect(isWorktreeChannel(null)).toBe(false);
  });

  it("maps worktree channels to git-branch icon and other channels to chat", () => {
    expect(channelIconName({ workspaceKind: "worktree" })).toBe("git-branch");
    expect(channelIconName({ workspaceKind: "existing" })).toBe("chat");
    expect(channelIconName(undefined)).toBe("chat");
    expect(channelIconName(null)).toBe("chat");
  });

  it("returns full workingPath tooltip only for worktree channels with a non-empty path", () => {
    expect(
      channelWorktreeTooltip({
        workspaceKind: "worktree",
        workingPath: "D:/repo/.worktrees/feature-auth",
      }),
    ).toBe("D:/repo/.worktrees/feature-auth");
    expect(
      channelWorktreeTooltip({
        workspaceKind: "existing",
        workingPath: "D:/repo",
      }),
    ).toBeUndefined();
    expect(
      channelWorktreeTooltip({
        workspaceKind: "worktree",
        workingPath: "   ",
      }),
    ).toBeUndefined();
    expect(channelWorktreeTooltip(undefined)).toBeUndefined();
    expect(channelWorktreeTooltip(null)).toBeUndefined();
  });

  it("returns trimmed channel description tooltip only when non-empty", () => {
    expect(channelDescriptionTooltip({ description: "Release coordination" })).toBe(
      "Release coordination",
    );
    expect(channelDescriptionTooltip({ description: "  Worktree notes  " })).toBe("Worktree notes");
    expect(channelDescriptionTooltip({ description: "   " })).toBeUndefined();
    expect(channelDescriptionTooltip({ description: "" })).toBeUndefined();
    expect(channelDescriptionTooltip(undefined)).toBeUndefined();
    expect(channelDescriptionTooltip(null)).toBeUndefined();
  });
});
