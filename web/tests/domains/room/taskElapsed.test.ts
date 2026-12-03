import { expect, it } from "vitest";

import { formatTaskElapsed } from "@/domains/room/taskElapsed";
import type { Task } from "@/services/taskApi";

const closed = {
  status: "done",
  startedAt: "2026-12-03T08:00:00+08:00",
  finishedAt: "2026-12-03T01:12:47Z",
} satisfies Pick<Task, "status" | "startedAt" | "finishedAt">;

it("formats elapsed wall-clock time with localized units for closed tasks", () => {
  expect(formatTaskElapsed(closed, "zh-CN")).toBe("1小时 12分钟");
  expect(formatTaskElapsed({ ...closed, status: "cancelled" }, "en")).toBe("1h 12m");
});

it("shows a dash when the task is open or there is no reliable duration", () => {
  expect(formatTaskElapsed({ ...closed, status: "blocked" }, "en")).toBe("—");
  expect(formatTaskElapsed({ ...closed, startedAt: null }, "en")).toBe("—");
  expect(formatTaskElapsed({ ...closed, finishedAt: null }, "en")).toBe("—");
  expect(formatTaskElapsed({ ...closed, startedAt: "invalid" }, "en")).toBe("—");
  expect(formatTaskElapsed({ ...closed, startedAt: "2026-12-04T00:00:00Z" }, "en")).toBe("—");
});
