import { describe, expect, it } from "vitest";

import {
  MESSAGE_COLLAPSE_CHAR_THRESHOLD,
  MESSAGE_COLLAPSE_LINE_THRESHOLD,
  countMessageLines,
  isMessageCollapsible,
} from "@/domains/room/messageCollapse";

describe("messageCollapse", () => {
  it("counts logical lines accurately", () => {
    expect(countMessageLines("")).toBe(0);
    expect(countMessageLines("hello")).toBe(1);
    expect(countMessageLines("a\nb")).toBe(2);
    expect(countMessageLines("a\r\nb\r\n")).toBe(2);
    expect(countMessageLines("line\n".repeat(22))).toBe(22);
  });

  it("collapses messages meeting line or char thresholds unless search or forceExpanded is active", () => {
    const belowLines = Array.from({ length: MESSAGE_COLLAPSE_LINE_THRESHOLD - 1 }, () => "x").join(
      "\n",
    );
    const atLines = Array.from({ length: MESSAGE_COLLAPSE_LINE_THRESHOLD }, () => "x").join("\n");
    const belowChars = "a".repeat(MESSAGE_COLLAPSE_CHAR_THRESHOLD - 1);
    const atChars = "a".repeat(MESSAGE_COLLAPSE_CHAR_THRESHOLD);

    expect(isMessageCollapsible(belowLines)).toBe(false);
    expect(isMessageCollapsible(atLines)).toBe(true);
    expect(isMessageCollapsible(belowChars)).toBe(false);
    expect(isMessageCollapsible(atChars)).toBe(true);

    expect(isMessageCollapsible(atLines, { highlightKeyword: "x" })).toBe(false);
    expect(isMessageCollapsible(atLines, { highlightKeyword: "   " })).toBe(true);
    expect(isMessageCollapsible(atLines, { highlightKeyword: [] })).toBe(true);
    expect(isMessageCollapsible(atLines, { highlightKeyword: ["  "] })).toBe(true);
    expect(isMessageCollapsible(atLines, { highlightKeyword: ["hit"] })).toBe(false);
    expect(isMessageCollapsible(atChars, { forceExpanded: true })).toBe(false);
  });
});
