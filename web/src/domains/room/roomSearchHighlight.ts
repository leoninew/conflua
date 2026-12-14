import { messageText } from "@/domains/room/inlineSkills";
import type { CapabilityReference } from "@/services/roomApi";

export type HighlightSegment = {
  text: string;
  match: boolean;
};

export type SearchSnippetOptions = {
  maxLength?: number;
  contextBefore?: number;
  imagePlaceholder?: string;
};

function escapeRegExp(value: string): string {
  return value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

export function splitHighlightSegments(text: string, keyword: string): HighlightSegment[] {
  if (!text) {
    return [];
  }
  const needle = keyword.trim();
  if (!needle) {
    return [{ text, match: false }];
  }
  const pattern = new RegExp(escapeRegExp(needle), "gi");
  const segments: HighlightSegment[] = [];
  let cursor = 0;
  for (const matched of text.matchAll(pattern)) {
    const index = matched.index ?? -1;
    const value = matched[0];
    if (index < 0 || !value) {
      continue;
    }
    if (index > cursor) {
      segments.push({ text: text.slice(cursor, index), match: false });
    }
    segments.push({ text: value, match: true });
    cursor = index + value.length;
  }
  if (cursor < text.length) {
    segments.push({ text: text.slice(cursor), match: false });
  }
  return segments.length ? segments : [{ text, match: false }];
}

export function normalizeSearchPreviewText(
  content: string,
  capabilities: readonly CapabilityReference[] = [],
  imagePlaceholder = "[Image]",
): string {
  return messageText(content, capabilities)
    .replace(/!\[([^\]]*)\]\([^)]+\)/g, (_, alt: string) =>
      alt.trim() ? `[${alt.trim()}]` : imagePlaceholder,
    )
    .replace(/\[([^\]]+)\]\([^)]+\)/g, "$1")
    .replace(/```[^\n]*\n?([\s\S]*?)```/g, "$1")
    .replace(/`([^`]+)`/g, "$1")
    .replace(/\s+/g, " ")
    .trim();
}

export function buildSearchSnippet(
  content: string,
  capabilities: readonly CapabilityReference[] = [],
  keyword: string,
  options: SearchSnippetOptions = {},
): HighlightSegment[] {
  const maxLength = options.maxLength ?? 120;
  const contextBefore = options.contextBefore ?? 36;
  const text = normalizeSearchPreviewText(content, capabilities, options.imagePlaceholder);
  if (!text) {
    return [];
  }
  const needle = keyword.trim();
  if (!needle) {
    const excerpt = text.length > maxLength ? `${text.slice(0, maxLength)}…` : text;
    return [{ text: excerpt, match: false }];
  }
  if (text.length <= maxLength) {
    return splitHighlightSegments(text, needle);
  }
  const match = new RegExp(escapeRegExp(needle), "i").exec(text);
  if (!match || match.index === undefined) {
    return [{ text: `${text.slice(0, maxLength)}…`, match: false }];
  }
  let start = Math.max(0, match.index - contextBefore);
  const end = Math.min(
    text.length,
    Math.max(start + maxLength, match.index + match[0].length + 16),
  );
  if (end === text.length) {
    start = Math.max(0, end - maxLength);
  }
  const prefix = start > 0 ? "…" : "";
  const suffix = end < text.length ? "…" : "";
  const excerpt = `${prefix}${text.slice(start, end)}${suffix}`;
  return splitHighlightSegments(excerpt, needle);
}

export function highlightEscapedText(
  text: string,
  keyword: string,
  escapeHtml: (raw: string) => string,
): string {
  const needle = keyword.trim();
  if (!needle) {
    return escapeHtml(text);
  }
  return splitHighlightSegments(text, needle)
    .map((segment) =>
      segment.match
        ? `<mark class="search-highlight">${escapeHtml(segment.text)}</mark>`
        : escapeHtml(segment.text),
    )
    .join("");
}
