import {
  normalizeHighlightTerms,
  type HighlightKeywordInput,
} from "@/domains/room/roomSearchHighlight";

export const MESSAGE_COLLAPSE_LINE_THRESHOLD = 22;
export const MESSAGE_COLLAPSE_CHAR_THRESHOLD = 1600;

/** Count logical lines in message content, ignoring a single trailing newline. */
export function countMessageLines(content: string): number {
  if (!content) {
    return 0;
  }
  const normalized = content.replace(/\r\n?/g, "\n").replace(/\n$/, "");
  if (!normalized) {
    return 0;
  }
  return normalized.split("\n").length;
}

/** Determine whether a message body is long enough to support collapsing on the timeline. */
export function isMessageCollapsible(
  content: string,
  options?: { highlightKeyword?: HighlightKeywordInput; forceExpanded?: boolean },
): boolean {
  if (options?.forceExpanded || normalizeHighlightTerms(options?.highlightKeyword).length > 0) {
    return false;
  }
  if (!content) {
    return false;
  }
  return (
    countMessageLines(content) >= MESSAGE_COLLAPSE_LINE_THRESHOLD ||
    content.length >= MESSAGE_COLLAPSE_CHAR_THRESHOLD
  );
}
