import { messageText } from "@/domains/room/inlineSkills";
import type { CapabilityReference } from "@/services/roomApi";

export type CollapsedComposerSummary =
  | { kind: "draft"; text: string }
  | { kind: "reply"; sender: string }
  | { kind: "recipients"; targets: string }
  | { kind: "empty" };

export type ComposerCollapseAction =
  | "expand"
  | "collapse"
  | "submit-start"
  | "submit-success"
  | "submit-error"
  | "quote"
  | "focus-member"
  | "focus-group"
  | "select-timeline-member"
  | "channel-change"
  | "viewport-desktop";

export function resolveCollapsedComposerSummary(input: {
  content: string;
  capabilities?: CapabilityReference[];
  replyToSenderName?: string;
  recipientNames: string[];
}): CollapsedComposerSummary {
  const draft = messageText(input.content, input.capabilities).replace(/\s+/g, " ").trim();
  if (draft) {
    return { kind: "draft", text: draft };
  }
  const replySender = input.replyToSenderName?.trim();
  if (replySender) {
    return { kind: "reply", sender: replySender };
  }
  const names = input.recipientNames.map((name) => name.trim()).filter(Boolean);
  if (names.length) {
    return { kind: "recipients", targets: names.map((name) => `@${name}`).join(" ") };
  }
  return { kind: "empty" };
}

export function reduceComposerExpanded(
  currentExpanded: boolean,
  collapsible: boolean,
  action: ComposerCollapseAction,
): boolean {
  if (!collapsible || action === "viewport-desktop") {
    return false;
  }
  switch (action) {
    case "expand":
    case "quote":
    case "focus-member":
    case "focus-group":
    case "select-timeline-member":
      return true;
    case "collapse":
    case "submit-success":
    case "channel-change":
      return false;
    case "submit-start":
    case "submit-error":
      return currentExpanded;
  }
}
