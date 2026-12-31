import { i18n } from "@/i18n";

type FormatterKind = "minute" | "date" | "dateTime" | "compactSameYear" | "compactWithYear";

const FORMATTER_OPTIONS: Readonly<Record<FormatterKind, Intl.DateTimeFormatOptions>> = {
  minute: { hour: "2-digit", minute: "2-digit", hourCycle: "h23" },
  date: { month: "long", day: "numeric", weekday: "long" },
  dateTime: {
    year: "numeric",
    month: "numeric",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
    hourCycle: "h23",
  },
  compactSameYear: {
    month: "numeric",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
    hourCycle: "h23",
  },
  compactWithYear: {
    year: "numeric",
    month: "numeric",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
    hourCycle: "h23",
  },
};

const formatterCache = new Map<string, Intl.DateTimeFormat>();

function getFormatter(kind: FormatterKind): Intl.DateTimeFormat {
  const locale = i18n.global.locale.value;
  const cacheKey = `${locale}:${kind}`;
  let formatter = formatterCache.get(cacheKey);
  if (!formatter) {
    formatter = new Intl.DateTimeFormat(locale, FORMATTER_OPTIONS[kind]);
    formatterCache.set(cacheKey, formatter);
  }
  return formatter;
}

export function formatMinute(value: string): string {
  return getFormatter("minute").format(new Date(value));
}

export function formatDate(value: string): string {
  return getFormatter("date").format(new Date(value));
}

export function formatDateTime(value: string): string {
  return getFormatter("dateTime").format(new Date(value));
}

export function formatCompactDateTime(value: string, now: Date = new Date()): string {
  const date = new Date(value);
  const sameYear = date.getFullYear() === now.getFullYear();
  return getFormatter(sameYear ? "compactSameYear" : "compactWithYear").format(date);
}

export function sameLocalDay(first: string, second: string): boolean {
  const left = new Date(first);
  const right = new Date(second);
  return (
    left.getFullYear() === right.getFullYear() &&
    left.getMonth() === right.getMonth() &&
    left.getDate() === right.getDate()
  );
}
