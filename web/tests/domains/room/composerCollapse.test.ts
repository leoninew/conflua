import { describe, expect, it } from "vitest";

import {
  reduceComposerExpanded,
  resolveCollapsedComposerSummary,
} from "@/domains/room/composerCollapse";

describe("composerCollapse", () => {
  it("prioritizes unsent draft text over reply and recipients", () => {
    expect(
      resolveCollapsedComposerSummary({
        content: "  你好\n世界  ",
        replyToSenderName: "PC端",
        recipientNames: ["前端", "移动端"],
      }),
    ).toEqual({
      kind: "draft",
      text: "你好 世界",
    });
  });

  it("falls back to reply summary when draft is empty", () => {
    expect(
      resolveCollapsedComposerSummary({
        content: "   ",
        replyToSenderName: "PC端",
        recipientNames: ["前端"],
      }),
    ).toEqual({
      kind: "reply",
      sender: "PC端",
    });
  });

  it("falls back to selected recipients when draft and reply are empty", () => {
    expect(
      resolveCollapsedComposerSummary({
        content: "",
        recipientNames: ["前端", "移动端"],
      }),
    ).toEqual({
      kind: "recipients",
      targets: "@前端 @移动端",
    });
  });

  it("returns empty summary when draft, reply, and recipients are all absent", () => {
    expect(
      resolveCollapsedComposerSummary({
        content: "",
        recipientNames: [],
      }),
    ).toEqual({ kind: "empty" });
  });

  it("handles mobile expand, manual collapse, send lifecycle, and explicit compose entries", () => {
    expect(reduceComposerExpanded(false, true, "expand")).toBe(true);
    expect(reduceComposerExpanded(true, true, "collapse")).toBe(false);

    // Submitting keeps expanded while in-flight or on error, and collapses on success
    expect(reduceComposerExpanded(true, true, "submit-start")).toBe(true);
    expect(reduceComposerExpanded(true, true, "submit-error")).toBe(true);
    expect(reduceComposerExpanded(true, true, "submit-success")).toBe(false);

    // Explicit compose entries auto-expand on mobile
    expect(reduceComposerExpanded(false, true, "quote")).toBe(true);
    expect(reduceComposerExpanded(false, true, "focus-member")).toBe(true);
    expect(reduceComposerExpanded(false, true, "focus-group")).toBe(true);
    expect(reduceComposerExpanded(false, true, "select-timeline-member")).toBe(true);
    expect(reduceComposerExpanded(false, false, "select-timeline-member")).toBe(false);

    // Switching channels or resizing to desktop resets expanded flag
    expect(reduceComposerExpanded(true, true, "channel-change")).toBe(false);
    expect(reduceComposerExpanded(true, false, "expand")).toBe(false);
    expect(reduceComposerExpanded(true, true, "viewport-desktop")).toBe(false);
  });
});
