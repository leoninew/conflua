import { beforeEach, describe, expect, it, vi } from "vitest";
import { ref } from "vue";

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

  it("loads the active channel and clears the list when no channel is active", async () => {
    const channelId = ref<string>();
    const task = taskFixture(1);
    vi.mocked(fetchTasks).mockResolvedValue([task]);
    const state = useChannelTasks(() => channelId.value);

    expect(fetchTasks).not.toHaveBeenCalled();
    channelId.value = "channel";
    await vi.waitFor(() => expect(state.tasks.value).toEqual([task]));

    channelId.value = undefined;
    expect(state.tasks.value).toEqual([]);
    expect(state.loading.value).toBe(false);
    expect(fetchTasks).toHaveBeenCalledOnce();
    state.dispose();
  });

  it("aborts the previous channel read and refreshes the new channel", async () => {
    const channelId = ref("previous");
    const next = taskFixture(2, { channelId: "next" });
    let finishLoad!: (tasks: Task[]) => void;
    vi.mocked(fetchTasks)
      .mockReturnValueOnce(
        new Promise((resolve) => {
          finishLoad = resolve;
        }),
      )
      .mockResolvedValueOnce([next]);
    const state = useChannelTasks(() => channelId.value);

    channelId.value = "next";
    expect(vi.mocked(fetchTasks).mock.calls[0][2]?.aborted).toBe(true);
    expect(fetchTasks).toHaveBeenLastCalledWith("next", {}, expect.any(AbortSignal));
    finishLoad([taskFixture()]);
    await vi.waitFor(() => expect(state.tasks.value).toEqual([next]));
    state.dispose();
  });

  it("defers loading until enabled, avoids redundant tab switches, and respects markStale", async () => {
    const channelId = ref("channel-1");
    const enabled = ref(false);
    const first = taskFixture(1, { channelId: "channel-1" });
    const updated = taskFixture(2, { channelId: "channel-1", status: "done" });
    const secondChannel = taskFixture(3, { channelId: "channel-2" });
    vi.mocked(fetchTasks)
      .mockResolvedValueOnce([first])
      .mockResolvedValueOnce([updated])
      .mockResolvedValueOnce([secondChannel]);

    const state = useChannelTasks(() => channelId.value, { enabled: () => enabled.value });
    expect(fetchTasks).not.toHaveBeenCalled();

    state.markStale();
    expect(fetchTasks).not.toHaveBeenCalled();

    enabled.value = true;
    await vi.waitFor(() => expect(state.tasks.value).toEqual([first]));
    expect(fetchTasks).toHaveBeenCalledTimes(1);

    // Toggling off and back on without markStale does not refetch
    enabled.value = false;
    enabled.value = true;
    expect(fetchTasks).toHaveBeenCalledTimes(1);

    // Marking stale while disabled defers refresh until re-enabled
    enabled.value = false;
    state.markStale();
    expect(fetchTasks).toHaveBeenCalledTimes(1);
    enabled.value = true;
    await vi.waitFor(() => expect(state.tasks.value).toEqual([updated]));
    expect(fetchTasks).toHaveBeenCalledTimes(2);

    // Switching channel while disabled clears tasks and waits until enabled
    enabled.value = false;
    channelId.value = "channel-2";
    expect(state.tasks.value).toEqual([]);
    expect(fetchTasks).toHaveBeenCalledTimes(2);
    enabled.value = true;
    await vi.waitFor(() => expect(state.tasks.value).toEqual([secondChannel]));
    expect(fetchTasks).toHaveBeenCalledTimes(3);
    state.dispose();
  });
});
