import type { Member, MemberGroup } from "@/services/roomApi";

export type MessageSearchFilters = {
  senderIds?: string[];
  excludeSenderIds?: string[];
  recipientIds?: string[];
  excludeRecipientIds?: string[];
  groupIds?: string[];
  excludeGroupIds?: string[];
  groupNames?: string[];
  excludeGroupNames?: string[];
  terms?: string[];
  excludeTerms?: string[];
  after?: string;
  before?: string;
  seqMin?: number;
  seqMax?: number;
  hasReply?: boolean;
  hasCode?: boolean;
  hasImage?: boolean;
};

export type ParsedRoomSearchQuery = {
  rawQuery: string;
  senders: string[];
  excludeSenders: string[];
  recipients: string[];
  excludeRecipients: string[];
  terms: string[];
  excludeTerms: string[];
  after: string | null;
  before: string | null;
  seqMin: number | null;
  seqMax: number | null;
  hasReply: boolean | null;
  hasCode: boolean | null;
  hasImage: boolean | null;
  unsatisfiable: boolean;
};

export type RoomSearchResolveContext = {
  members?: readonly Member[];
  groups?: readonly MemberGroup[];
  humanDisplayNames?: readonly string[];
};

export type ResolvedRoomSearchQuery = {
  rawQuery: string;
  parsed: ParsedRoomSearchQuery;
  filters: MessageSearchFilters;
  highlightTerms: string[];
  hasStructuredFilters: boolean;
  unsatisfiable: boolean;
};

type RawSearchToken = {
  raw: string;
  negated: boolean;
  wholeQuoted: boolean;
  operator?: string;
  value: string;
};

const DEFAULT_HUMAN_ALIASES = ["用户", "you", "me", "我"];
const WHITELIST_OPERATORS = new Set([
  "sender",
  "from",
  "to",
  "mention",
  "after",
  "before",
  "on",
  "seq",
  "has",
]);

function pushUnique(target: string[], value: string, caseInsensitive = false): void {
  const key = caseInsensitive ? value.toLowerCase() : value;
  if (!target.some((item) => (caseInsensitive ? item.toLowerCase() : item) === key)) {
    target.push(value);
  }
}

function readQuotedSegment(
  input: string,
  openIndex: number,
): { text: string; nextIndex: number } | null {
  let text = "";
  let index = openIndex + 1;
  while (index < input.length) {
    const ch = input[index];
    if (ch === "\\" && index + 1 < input.length) {
      const next = input[index + 1];
      if (next === '"' || next === "\\") {
        text += next;
        index += 2;
        continue;
      }
    }
    if (ch === '"') {
      return { text, nextIndex: index + 1 };
    }
    text += ch;
    index += 1;
  }
  return null;
}

function tokenizeSearchQuery(input: string): RawSearchToken[] {
  const tokens: RawSearchToken[] = [];
  let index = 0;
  const length = input.length;

  while (index < length) {
    while (index < length && /\s/.test(input[index])) {
      index += 1;
    }
    if (index >= length) {
      break;
    }

    const tokenStart = index;

    if (input[index] === '"') {
      const quoted = readQuotedSegment(input, index);
      if (quoted) {
        if (quoted.text) {
          tokens.push({
            raw: input.slice(tokenStart, quoted.nextIndex),
            negated: false,
            wholeQuoted: true,
            value: quoted.text,
          });
        }
        index = quoted.nextIndex;
      } else {
        const rest = input.slice(tokenStart).trim();
        if (rest) {
          tokens.push({
            raw: rest,
            negated: false,
            wholeQuoted: true,
            value: rest,
          });
        }
        index = length;
      }
      continue;
    }

    if (input[index] === "-" && input[index + 1] === '"') {
      const quoted = readQuotedSegment(input, index + 1);
      if (quoted) {
        if (quoted.text) {
          tokens.push({
            raw: input.slice(tokenStart, quoted.nextIndex),
            negated: true,
            wholeQuoted: true,
            value: quoted.text,
          });
        }
        index = quoted.nextIndex;
      } else {
        const rest = input.slice(tokenStart).trim();
        if (rest) {
          tokens.push({
            raw: rest,
            negated: false,
            wholeQuoted: true,
            value: rest,
          });
        }
        index = length;
      }
      continue;
    }

    let cursor = index;
    const negated = input[cursor] === "-" && cursor + 1 < length && !/\s/.test(input[cursor + 1]);
    if (negated) {
      cursor += 1;
    }

    const prefixStart = cursor;
    while (cursor < length && !/\s/.test(input[cursor]) && input[cursor] !== ":") {
      cursor += 1;
    }

    if (cursor < length && input[cursor] === ":") {
      const candidateOperator = input.slice(prefixStart, cursor).toLowerCase();
      if (WHITELIST_OPERATORS.has(candidateOperator)) {
        const valueStart = cursor + 1;
        if (valueStart < length && input[valueStart] === '"') {
          const quoted = readQuotedSegment(input, valueStart);
          if (quoted) {
            tokens.push({
              raw: input.slice(tokenStart, quoted.nextIndex),
              negated,
              wholeQuoted: false,
              operator: candidateOperator,
              value: quoted.text,
            });
            index = quoted.nextIndex;
            continue;
          }
          const rest = input.slice(tokenStart).trim();
          if (rest) {
            tokens.push({
              raw: rest,
              negated: false,
              wholeQuoted: true,
              value: rest,
            });
          }
          index = length;
          continue;
        }

        let valueEnd = valueStart;
        while (valueEnd < length && !/\s/.test(input[valueEnd])) {
          valueEnd += 1;
        }
        tokens.push({
          raw: input.slice(tokenStart, valueEnd),
          negated,
          wholeQuoted: false,
          operator: candidateOperator,
          value: input.slice(valueStart, valueEnd),
        });
        index = valueEnd;
        continue;
      }
    }

    let wordEnd = cursor;
    while (wordEnd < length && !/\s/.test(input[wordEnd])) {
      wordEnd += 1;
    }
    const raw = input.slice(tokenStart, wordEnd);
    const body = negated ? raw.slice(1) : raw;
    if (body) {
      tokens.push({
        raw,
        negated,
        wholeQuoted: false,
        value: body,
      });
    }
    index = wordEnd;
  }

  return tokens;
}

function parseLocalDateParts(raw: string): { year: number; month: number; day: number } | null {
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(raw);
  if (!match) {
    return null;
  }
  const year = Number(match[1]);
  const month = Number(match[2]);
  const day = Number(match[3]);
  const probe = new Date(year, month - 1, day, 0, 0, 0, 0);
  if (
    Number.isNaN(probe.getTime()) ||
    probe.getFullYear() !== year ||
    probe.getMonth() !== month - 1 ||
    probe.getDate() !== day
  ) {
    return null;
  }
  return { year, month, day };
}

function parseSeqRange(raw: string): { min: number; max: number } | null {
  const single = /^([1-9]\d*)$/.exec(raw);
  if (single) {
    const value = Number(single[1]);
    return Number.isSafeInteger(value) ? { min: value, max: value } : null;
  }
  const range = /^([1-9]\d*)\.\.([1-9]\d*)$/.exec(raw);
  if (range) {
    const min = Number(range[1]);
    const max = Number(range[2]);
    return Number.isSafeInteger(min) && Number.isSafeInteger(max) ? { min, max } : null;
  }
  return null;
}

export function parseRoomSearchQuery(rawQuery: string): ParsedRoomSearchQuery {
  const trimmed = rawQuery.trim();
  const senders: string[] = [];
  const excludeSenders: string[] = [];
  const recipients: string[] = [];
  const excludeRecipients: string[] = [];
  const terms: string[] = [];
  const excludeTerms: string[] = [];

  let afterMs: number | null = null;
  let beforeMs: number | null = null;
  let seqMin: number | null = null;
  let seqMax: number | null = null;
  let hasReply: boolean | null = null;
  let hasCode: boolean | null = null;
  let hasImage: boolean | null = null;
  let unsatisfiable = false;

  const tightenAfter = (ms: number) => {
    afterMs = afterMs === null ? ms : Math.max(afterMs, ms);
  };
  const tightenBefore = (ms: number) => {
    beforeMs = beforeMs === null ? ms : Math.min(beforeMs, ms);
  };
  const applyFlag = (current: boolean | null, next: boolean): boolean => {
    if (current !== null && current !== next) {
      unsatisfiable = true;
    }
    return next;
  };

  for (const token of tokenizeSearchQuery(trimmed)) {
    if (token.wholeQuoted || !token.operator) {
      const value = token.value.trim();
      if (!value) {
        continue;
      }
      if (token.negated) {
        pushUnique(excludeTerms, value, true);
      } else {
        pushUnique(terms, value, true);
      }
      continue;
    }

    const op = token.operator;
    const value = token.value.trim();

    if (op === "sender" || op === "from") {
      if (!value) {
        pushUnique(terms, token.raw, true);
        continue;
      }
      if (token.negated) {
        pushUnique(excludeSenders, value, true);
      } else {
        pushUnique(senders, value, true);
      }
      continue;
    }

    if (op === "to" || op === "mention") {
      if (!value) {
        pushUnique(terms, token.raw, true);
        continue;
      }
      if (token.negated) {
        pushUnique(excludeRecipients, value, true);
      } else {
        pushUnique(recipients, value, true);
      }
      continue;
    }

    if (op === "after" || op === "before" || op === "on") {
      const parts = !token.negated ? parseLocalDateParts(value) : null;
      if (!parts) {
        pushUnique(terms, token.raw, true);
        continue;
      }
      const startMs = new Date(parts.year, parts.month - 1, parts.day, 0, 0, 0, 0).getTime();
      if (op === "after") {
        tightenAfter(startMs);
      } else if (op === "before") {
        tightenBefore(startMs);
      } else {
        const nextDayMs = new Date(
          parts.year,
          parts.month - 1,
          parts.day + 1,
          0,
          0,
          0,
          0,
        ).getTime();
        tightenAfter(startMs);
        tightenBefore(nextDayMs);
      }
      continue;
    }

    if (op === "seq") {
      const range = !token.negated ? parseSeqRange(value) : null;
      if (!range) {
        pushUnique(terms, token.raw, true);
        continue;
      }
      if (range.min > range.max) {
        unsatisfiable = true;
      }
      seqMin = seqMin === null ? range.min : Math.max(seqMin, range.min);
      seqMax = seqMax === null ? range.max : Math.min(seqMax, range.max);
      continue;
    }

    if (op === "has") {
      const flag = value.toLowerCase();
      if (flag === "reply") {
        hasReply = applyFlag(hasReply, !token.negated);
      } else if (flag === "code") {
        hasCode = applyFlag(hasCode, !token.negated);
      } else if (flag === "image") {
        hasImage = applyFlag(hasImage, !token.negated);
      } else {
        pushUnique(terms, token.raw, true);
      }
      continue;
    }

    pushUnique(terms, token.raw, true);
  }

  if (afterMs !== null && beforeMs !== null && afterMs >= beforeMs) {
    unsatisfiable = true;
  }
  if (seqMin !== null && seqMax !== null && seqMin > seqMax) {
    unsatisfiable = true;
  }

  return {
    rawQuery: trimmed,
    senders,
    excludeSenders,
    recipients,
    excludeRecipients,
    terms,
    excludeTerms,
    after: afterMs !== null ? new Date(afterMs).toISOString() : null,
    before: beforeMs !== null ? new Date(beforeMs).toISOString() : null,
    seqMin,
    seqMax,
    hasReply,
    hasCode,
    hasImage,
    unsatisfiable,
  };
}

function matchMemberIds(
  value: string,
  members: readonly Member[],
  humanAliases: ReadonlySet<string>,
): string[] {
  const trimmed = value.trim();
  if (!trimmed) {
    return [];
  }
  const lower = trimmed.toLowerCase();
  const isHumanAlias = humanAliases.has(lower);
  const matched: string[] = [];
  for (const member of members) {
    if (
      member.id === trimmed ||
      member.name.trim().toLowerCase() === lower ||
      (isHumanAlias && member.kind === "human")
    ) {
      pushUnique(matched, member.id);
    }
  }
  return matched;
}

function matchGroupIds(value: string, groups: readonly MemberGroup[]): string[] {
  const trimmed = value.trim();
  if (!trimmed) {
    return [];
  }
  const lower = trimmed.toLowerCase();
  const matched: string[] = [];
  for (const group of groups) {
    if (group.id === trimmed || group.name.trim().toLowerCase() === lower) {
      pushUnique(matched, group.id);
    }
  }
  return matched;
}

export function hasStructuredSearchOperators(parsed: ParsedRoomSearchQuery): boolean {
  return Boolean(
    parsed.senders.length ||
    parsed.excludeSenders.length ||
    parsed.recipients.length ||
    parsed.excludeRecipients.length ||
    parsed.after !== null ||
    parsed.before !== null ||
    parsed.seqMin !== null ||
    parsed.seqMax !== null ||
    parsed.hasReply !== null ||
    parsed.hasCode !== null ||
    parsed.hasImage !== null,
  );
}

export function buildSenderSearchQuery(name: string): string {
  const trimmed = name.trim();
  if (!trimmed) {
    return "";
  }
  if (/[\s"\\:]/.test(trimmed)) {
    const escaped = trimmed.replace(/\\/g, "\\\\").replace(/"/g, '\\"');
    return `sender:"${escaped}"`;
  }
  return `sender:${trimmed}`;
}

export function resolveRoomSearchQuery(
  rawQuery: string,
  context: RoomSearchResolveContext = {},
): ResolvedRoomSearchQuery {
  const parsed = parseRoomSearchQuery(rawQuery);
  const members = context.members ?? [];
  const groups = context.groups ?? [];
  const humanAliases = new Set<string>(
    [...DEFAULT_HUMAN_ALIASES, ...(context.humanDisplayNames ?? [])]
      .map((name) => name.trim().toLowerCase())
      .filter(Boolean),
  );

  const senderIds: string[] = [];
  for (const value of parsed.senders) {
    for (const id of matchMemberIds(value, members, humanAliases)) {
      pushUnique(senderIds, id);
    }
  }

  const excludeSenderIds: string[] = [];
  for (const value of parsed.excludeSenders) {
    for (const id of matchMemberIds(value, members, humanAliases)) {
      pushUnique(excludeSenderIds, id);
    }
  }

  const recipientIds: string[] = [];
  const groupIds: string[] = [];
  const groupNames: string[] = [];
  for (const value of parsed.recipients) {
    for (const id of matchMemberIds(value, members, humanAliases)) {
      pushUnique(recipientIds, id);
    }
    for (const id of matchGroupIds(value, groups)) {
      pushUnique(groupIds, id);
    }
    pushUnique(groupNames, value, true);
  }

  const excludeRecipientIds: string[] = [];
  const excludeGroupIds: string[] = [];
  const excludeGroupNames: string[] = [];
  for (const value of parsed.excludeRecipients) {
    for (const id of matchMemberIds(value, members, humanAliases)) {
      pushUnique(excludeRecipientIds, id);
    }
    for (const id of matchGroupIds(value, groups)) {
      pushUnique(excludeGroupIds, id);
    }
    pushUnique(excludeGroupNames, value, true);
  }

  let unsatisfiable = parsed.unsatisfiable;
  if (parsed.senders.length > 0 && senderIds.length === 0) {
    unsatisfiable = true;
  }
  if (senderIds.length > 0 && excludeSenderIds.length > 0) {
    const excluded = new Set(excludeSenderIds);
    if (senderIds.every((id) => excluded.has(id))) {
      unsatisfiable = true;
    }
  }

  const filters: MessageSearchFilters = {};
  if (senderIds.length > 0) {
    filters.senderIds = senderIds;
  }
  if (excludeSenderIds.length > 0) {
    filters.excludeSenderIds = excludeSenderIds;
  }
  if (recipientIds.length > 0) {
    filters.recipientIds = recipientIds;
  }
  if (excludeRecipientIds.length > 0) {
    filters.excludeRecipientIds = excludeRecipientIds;
  }
  if (groupIds.length > 0) {
    filters.groupIds = groupIds;
  }
  if (excludeGroupIds.length > 0) {
    filters.excludeGroupIds = excludeGroupIds;
  }
  if (groupNames.length > 0) {
    filters.groupNames = groupNames;
  }
  if (excludeGroupNames.length > 0) {
    filters.excludeGroupNames = excludeGroupNames;
  }
  if (parsed.terms.length > 0) {
    filters.terms = [...parsed.terms];
  }
  if (parsed.excludeTerms.length > 0) {
    filters.excludeTerms = [...parsed.excludeTerms];
  }
  if (parsed.after !== null) {
    filters.after = parsed.after;
  }
  if (parsed.before !== null) {
    filters.before = parsed.before;
  }
  if (parsed.seqMin !== null) {
    filters.seqMin = parsed.seqMin;
  }
  if (parsed.seqMax !== null) {
    filters.seqMax = parsed.seqMax;
  }
  if (parsed.hasReply !== null) {
    filters.hasReply = parsed.hasReply;
  }
  if (parsed.hasCode !== null) {
    filters.hasCode = parsed.hasCode;
  }
  if (parsed.hasImage !== null) {
    filters.hasImage = parsed.hasImage;
  }

  return {
    rawQuery: parsed.rawQuery,
    parsed,
    filters,
    highlightTerms: [...parsed.terms],
    hasStructuredFilters: hasStructuredSearchOperators(parsed),
    unsatisfiable,
  };
}
