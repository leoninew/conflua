import type { Task } from "@/services/taskApi";

const units = [
  { unit: "day", seconds: 86400 },
  { unit: "hour", seconds: 3600 },
  { unit: "minute", seconds: 60 },
  { unit: "second", seconds: 1 },
] as const;

export function formatTaskElapsed(
  { status, startedAt, finishedAt }: Pick<Task, "status" | "startedAt" | "finishedAt">,
  locale: string,
): string {
  if ((status !== "done" && status !== "cancelled") || !startedAt || !finishedAt) {
    return "—";
  }
  const elapsed = Date.parse(finishedAt) - Date.parse(startedAt);
  if (!Number.isFinite(elapsed) || elapsed < 0) {
    return "—";
  }

  let remaining = Math.floor(elapsed / 1000);
  const firstUnit = units.findIndex(({ seconds }) => seconds <= remaining || seconds === 1);
  return units
    .slice(firstUnit, firstUnit + 2)
    .flatMap(({ unit, seconds }, index) => {
      const amount = Math.floor(remaining / seconds);
      remaining %= seconds;
      if (index > 0 && amount === 0) {
        return [];
      }
      return new Intl.NumberFormat(locale, { style: "unit", unit, unitDisplay: "narrow" }).format(
        amount,
      );
    })
    .join(" ");
}
