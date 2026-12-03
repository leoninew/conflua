import { apiClient } from "@/services/api";

export const taskStatuses = ["todo", "in_progress", "blocked", "done", "cancelled"] as const;
export type TaskStatus = (typeof taskStatuses)[number];

export type Task = {
  id: string;
  roomId: string;
  channelId: string;
  seq: number;
  title: string;
  description: string | null;
  parentTaskId: string | null;
  dependsOnTaskIds: string[];
  status: TaskStatus;
  assigneeMemberId: string | null;
  createdByMemberId: string | null;
  note: string | null;
  sourceMessageSeq: number | null;
  createdAt: string;
  updatedAt: string;
  startedAt: string | null;
  finishedAt: string | null;
};

export type CreateTask = Pick<Task, "title"> &
  Partial<
    Pick<
      Task,
      | "description"
      | "parentTaskId"
      | "dependsOnTaskIds"
      | "status"
      | "assigneeMemberId"
      | "note"
      | "sourceMessageSeq"
    >
  >;
export type UpdateTask = Partial<CreateTask> & { clearAssignee?: boolean; clearParent?: boolean };

type TaskFilters = {
  status?: TaskStatus;
  assigneeMemberId?: string;
  parentTaskId?: string;
  includeClosed?: boolean;
};

function path(channelId: string): string {
  return `/api/channel/${encodeURIComponent(channelId)}/task`;
}

export async function fetchTasks(
  channelId: string,
  filters: TaskFilters = {},
  signal?: AbortSignal,
): Promise<Task[]> {
  const { data } = await apiClient.get<{ tasks: Task[] }>(path(channelId), {
    signal,
    params: {
      status: filters.status,
      assignee_member_id: filters.assigneeMemberId,
      parent_task_id: filters.parentTaskId,
      include_closed: filters.includeClosed,
    },
  });
  return data.tasks;
}

export async function fetchTask(
  channelId: string,
  locator: { id: string } | { seq: number },
): Promise<Task> {
  const suffix = "id" in locator ? encodeURIComponent(locator.id) : `by-seq/${locator.seq}`;
  return (await apiClient.get<Task>(`${path(channelId)}/${suffix}`)).data;
}

export async function createTask(channelId: string, request: CreateTask): Promise<Task> {
  return (await apiClient.post<Task>(path(channelId), request)).data;
}

export async function updateTask(
  channelId: string,
  id: string,
  request: UpdateTask,
): Promise<Task> {
  return (await apiClient.patch<Task>(`${path(channelId)}/${encodeURIComponent(id)}`, request))
    .data;
}

export async function deleteTask(channelId: string, id: string): Promise<void> {
  await apiClient.delete(`${path(channelId)}/${encodeURIComponent(id)}`);
}

export async function clearTasks(channelId: string, statuses?: TaskStatus[]): Promise<number> {
  const { data } = await apiClient.post<{ clearedCount: number }>(`${path(channelId)}/clear`, {
    statuses,
  });
  return data.clearedCount;
}
