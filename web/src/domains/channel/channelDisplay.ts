import type { Channel } from "@/services/channelApi";

export type ChannelIconName = "chat" | "git-branch";

/** Returns whether a channel uses an isolated Git worktree workspace. */
export function isWorktreeChannel(channel?: Pick<Channel, "workspaceKind"> | null): boolean {
  return channel?.workspaceKind === "worktree";
}

/** Returns the localized display name for a channel (using `channel.default` for default channels). */
export function channelDisplayName(
  channel: Pick<Channel, "name" | "isDefault">,
  t: (key: string) => string,
): string {
  return channel.isDefault ? t("channel.default") : channel.name;
}

/** Returns the icon name representing a channel in sidebar and detail views. */
export function channelIconName(channel?: Pick<Channel, "workspaceKind"> | null): ChannelIconName {
  return isWorktreeChannel(channel) ? "git-branch" : "chat";
}

/** Returns the trimmed channel description for sidebar tooltips, or undefined when empty. */
export function channelDescriptionTooltip(
  channel?: Pick<Channel, "description"> | null,
): string | undefined {
  const description = channel?.description?.trim();
  return description || undefined;
}

/** Returns the full directory path tooltip for a worktree channel, or undefined otherwise. */
export function channelWorktreeTooltip(
  channel?: Pick<Channel, "workspaceKind" | "workingPath"> | null,
): string | undefined {
  if (!isWorktreeChannel(channel)) {
    return undefined;
  }
  return channel?.workingPath.trim() ? channel.workingPath : undefined;
}
