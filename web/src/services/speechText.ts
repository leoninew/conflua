const CJK_CHAR_RE = /[\u3400-\u9fff\uf900-\ufaff]/;
const LATIN_CHAR_RE = /[A-Za-z]/;
const FENCED_CODE_RE = /```[\s\S]*?```|~~~[\s\S]*?~~~/g;
const MARKDOWN_IMAGE_RE = /!\[([^\]]*)\]\([^)]*\)/g;
const MARKDOWN_LINK_RE = /\[([^\]]+)\]\([^)]*\)/g;
const RAW_URL_RE = /\b(?:https?|file):\/\/[^\s<>()\u3000-\u303f\uff00-\uffef]+/gi;
const TABLE_DIVIDER_LINE_RE = /^\s*\|?(?:\s*:?-{3,}:?\s*\|)+\s*:?-{3,}:?\s*\|?\s*$/gm;
const HORIZONTAL_RULE_RE = /^\s*(?:[-*_]\s*){3,}$/gm;
const INLINE_CODE_RE = /`([^`]+)`/g;
const HTML_TAG_RE = /<\/?[a-z][^>]*>/gi;

export const DEFAULT_SPEECH_CHUNK_MAX_LENGTH = 160;

export function prepareSpeechText(markdown: string): string {
  if (!markdown) {
    return "";
  }
  let text = markdown.replace(/\r\n?/g, "\n");
  text = text.replace(FENCED_CODE_RE, "\n");
  text = text.replace(MARKDOWN_IMAGE_RE, (_match, alt: string) => alt.trim());
  text = text.replace(MARKDOWN_LINK_RE, (_match, label: string) =>
    RAW_URL_RE.test(label) ? "" : label,
  );
  text = text.replace(RAW_URL_RE, "");
  text = text.replace(TABLE_DIVIDER_LINE_RE, "\n");
  text = text.replace(HORIZONTAL_RULE_RE, "\n");
  text = text.replace(INLINE_CODE_RE, "$1");
  text = text.replace(HTML_TAG_RE, " ");
  text = text.replace(/^\s{0,3}#{1,6}\s+/gm, "");
  text = text.replace(/^\s*(?:[-*+]|\d+\.)\s+/gm, "");
  text = text.replace(/^\s*>\s?/gm, "");
  text = text.replace(/(\*\*|__|~~)/g, "");
  text = text.replace(/(^|\s)\*(?=\S)|(?<=\S)\*(?=\s|$)/g, "$1");
  text = text.replace(/\|/g, "，");

  const lines = text
    .split("\n")
    .map((line) => line.replace(/\s+/g, " ").trim())
    .filter((line) => line.length > 0 && !/^[，,。.；;：:、\-–—]+$/.test(line));

  return lines.join("\n").trim();
}

function splitLongSegment(segment: string, maxLength: number): string[] {
  const trimmed = segment.trim();
  if (!trimmed) {
    return [];
  }
  if (trimmed.length <= maxLength) {
    return [trimmed];
  }
  const pieces = trimmed.split(/(?<=[，,；;：:、])\s*/).filter(Boolean);
  const chunks: string[] = [];
  let buffer = "";

  const flush = () => {
    const next = buffer.trim();
    if (next) {
      chunks.push(next);
    }
    buffer = "";
  };

  for (const piece of pieces) {
    if (piece.length > maxLength) {
      flush();
      const words = piece.split(/\s+/).filter(Boolean);
      if (words.length > 1) {
        for (const word of words) {
          if (word.length > maxLength) {
            flush();
            for (let i = 0; i < word.length; i += maxLength) {
              chunks.push(word.slice(i, i + maxLength));
            }
          } else if (buffer && buffer.length + 1 + word.length > maxLength) {
            flush();
            buffer = word;
          } else {
            buffer = buffer ? `${buffer} ${word}` : word;
          }
        }
        flush();
      } else {
        for (let i = 0; i < piece.length; i += maxLength) {
          chunks.push(piece.slice(i, i + maxLength));
        }
      }
      continue;
    }
    if (buffer && buffer.length + piece.length > maxLength) {
      flush();
    }
    buffer += piece;
  }
  flush();
  return chunks;
}

export function splitSpeechChunks(
  text: string,
  maxLength = DEFAULT_SPEECH_CHUNK_MAX_LENGTH,
): string[] {
  const limit = Math.max(20, Math.floor(maxLength));
  const normalized = text.trim();
  if (!normalized) {
    return [];
  }
  const chunks: string[] = [];
  const lines = normalized
    .split(/\n+/)
    .map((line) => line.trim())
    .filter(Boolean);

  for (const line of lines) {
    const sentences = line
      .split(/(?<=[。！？!?])\s*/)
      .map((item) => item.trim())
      .filter(Boolean);
    let buffer = "";
    for (const sentence of sentences) {
      if (sentence.length > limit) {
        if (buffer) {
          chunks.push(buffer);
          buffer = "";
        }
        chunks.push(...splitLongSegment(sentence, limit));
        continue;
      }
      const separator = buffer && LATIN_CHAR_RE.test(buffer.at(-1) ?? "") ? " " : "";
      if (buffer && buffer.length + separator.length + sentence.length > limit) {
        chunks.push(buffer);
        buffer = sentence;
      } else {
        buffer = buffer ? `${buffer}${separator}${sentence}` : sentence;
      }
    }
    if (buffer) {
      chunks.push(buffer);
    }
  }
  return chunks;
}

export function detectSpeechLang(text: string, fallbackLocale?: string): string {
  if (CJK_CHAR_RE.test(text)) {
    return "zh-CN";
  }
  if (LATIN_CHAR_RE.test(text)) {
    return "en-US";
  }
  return fallbackLocale?.toLowerCase().startsWith("en") ? "en-US" : "zh-CN";
}
