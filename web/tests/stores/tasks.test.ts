import { beforeEach, describe, expect, it, vi } from "vitest";

import { fetchTasks, type Task } from "@/services/taskApi";
import { useChannelTasks } from "@/stores/tasks";
import { taskFixture } from "../fixtures/task";

vi.mock("@/services/taskApi", () => ({ fetchTasks: vi.fn() }));

describe("task panel state", () => {
  beforeEach(() => vi.resetAllMocks());

  it("keeps the latest refresh when an older response arrives after a mutation", async () => {
    let resolveFirst!: (tasks: Task[]) => void;
    const updated = taskFixture(1, { status: "done" });
    vi.mocked(fetchTasks)
      .mockReturnValueOnce(
        new Promise((resolve) => {
          resolveFirst = resolve;
        }),
      )
      .mockResolvedValueOnce([updated]);
    const state = useChannelTasks("channel");
    const first = state.refresh();
    const operation = vi.fn().mockResolvedValue(updated);
    await expect(state.mutate(operation)).resolves.toBe(true);
    expect(operation).toHaveBeenCalledWith("channel");
    resolveFirst([taskFixture()]);
    await first;
    expect(state.tasks.value).toEqual([updated]);
    expect(state.loading.value).toBe(false);
    expect(state.saving.value).toBe(false);
  });

  it("drops late reads and write completions after switching channel", async () => {
    let finishLoad!: (tasks: Task[]) => void;
    let finishWrite!: () => void;
    const next = taskFixture(3, { channelId: "next" });
    vi.mocked(fetchTasks)
      .mockReturnValueOnce(
        new Promise((resolve) => {
          finishLoad = resolve;
        }),
      )
      .mockResolvedValueOnce([next]);
    const previous = useChannelTasks("previous");
    const read = previous.refresh();
    const write = previous.mutate(
      () =>
        new Promise<void>((resolve) => {
          finishWrite = resolve;
        }),
    );
    previous.dispose();
    const current = useChannelTasks("next");
    await current.refresh();
    finishLoad([taskFixture()]);
    finishWrite();
    await read;
    await expect(write).resolves.toBe(false);
    expect(previous.tasks.value).toEqual([]);
    expect(current.tasks.value).toEqual([next]);
    expect(fetchTasks).toHaveBeenCalledTimes(2);
  });
});
