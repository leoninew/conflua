import { describe, expect, it } from "vitest";

import { taskStatusTone } from "@/domains/room/taskStatusTone";

describe("taskStatusTone", () => {
  it("maps every task status to a semantic status-badge tone", () => {
    expect(taskStatusTone("todo")).toBe("neutral");
    expect(taskStatusTone("in_progress")).toBe("info");
    expect(taskStatusTone("blocked")).toBe("warning");
    expect(taskStatusTone("done")).toBe("success");
    expect(taskStatusTone("cancelled")).toBe("neutral");
  });
});
