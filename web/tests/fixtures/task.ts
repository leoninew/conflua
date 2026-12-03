import type { Task } from "@/services/taskApi";

export function taskFixture(seq = 1, overrides: Partial<Task> = {}): Task {
  return {
    seq,
    id: `task-${seq}`,
    roomId: "room",
    channelId: "channel",
    title: `Task ${seq}`,
    description: "",
    status: "todo",
    parentTaskId: null,
    dependsOnTaskIds: [],
    assigneeMemberId: null,
    createdByMemberId: null,
    note: "",
    sourceMessageSeq: null,
    createdAt: "2026-12-02T00:00:00Z",
    updatedAt: "2026-12-02T00:00:00Z",
    startedAt: null,
    finishedAt: null,
    ...overrides,
  };
}
