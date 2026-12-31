import { computed, onBeforeUnmount, ref, watch, type ComputedRef, type Ref } from "vue";

import { pickDefaultTask } from "@/domains/room/taskTree";
import type { RoomMainTab, useRoomPanel } from "@/domains/room/useRoomPanel";
import {
  createTask,
  deleteTask,
  updateTask,
  type CreateTask,
  type Task,
  type TaskStatus,
  type UpdateTask,
} from "@/services/taskApi";
import { useChannelTasks } from "@/stores/tasks";
import type { useToastsStore } from "@/stores/toasts";

export type TaskDialog =
  { kind: "edit" | "delete"; task: Task } | { kind: "create"; parentTaskId?: string };

export type RoomTasksOptions = {
  taskChannelId: ComputedRef<string | undefined>;
  active: Ref<boolean>;
  isArchivedChannel: ComputedRef<boolean>;
  activeMainTab: Ref<RoomMainTab>;
  roomPanel: ReturnType<typeof useRoomPanel>;
  toasts: ReturnType<typeof useToastsStore>;
  openDetails?: () => void;
};

export function useRoomTasks(options: RoomTasksOptions) {
  const {
    tasks,
    loading: taskLoading,
    saving: taskSaving,
    loadError: taskLoadError,
    writeError: taskWriteError,
    refresh: refreshTasks,
    markStale: markTasksStale,
    mutate: mutateTasks,
    dispose: disposeTasks,
  } = useChannelTasks(() => options.taskChannelId.value, {
    enabled: () => options.activeMainTab.value === "tasks",
  });

  watch(taskLoadError, (error) => {
    if (error && options.active.value) {
      options.toasts.error(error);
    }
  });

  const taskDialog = ref<TaskDialog>();
  const tasksById = computed(() => new Map(tasks.value.map((task) => [task.id, task])));
  const selectedTask = computed(() => {
    const target = options.roomPanel.target.value;
    return target?.kind === "task" ? tasksById.value.get(target.id) : undefined;
  });

  watch(options.taskChannelId, () => {
    taskDialog.value = undefined;
  });

  watch([tasks, options.activeMainTab, options.roomPanel.target], () => {
    options.roomPanel.syncTasks(tasks.value, pickDefaultTask(tasks.value)?.id);
  });

  watch(tasksById, (index) => {
    const dialog = taskDialog.value;
    const taskId = dialog && "task" in dialog ? dialog.task.id : undefined;
    const parentId = dialog?.kind === "create" ? dialog.parentTaskId : undefined;
    if ((taskId && !index.has(taskId)) || (parentId && !index.has(parentId))) {
      closeTaskDialog();
    }
  });

  onBeforeUnmount(disposeTasks);

  function selectTask(taskId: string): void {
    options.roomPanel.selectTask(taskId);
    if (options.openDetails) {
      options.openDetails();
    } else {
      options.roomPanel.openDrawer();
    }
  }

  function openTaskDialog(dialog: TaskDialog): void {
    if (!options.isArchivedChannel.value && options.taskChannelId.value && !taskSaving.value) {
      taskWriteError.value = undefined;
      taskDialog.value = dialog;
    }
  }

  function closeTaskDialog(): void {
    if (!taskSaving.value) {
      taskDialog.value = undefined;
      taskWriteError.value = undefined;
    }
  }

  function clearTaskDialog(): void {
    taskDialog.value = undefined;
  }

  function addSubtask(parentTaskId: string): void {
    openTaskDialog({ kind: "create", parentTaskId });
  }

  function editTask(task: Task): void {
    openTaskDialog({ kind: "edit", task });
  }

  function confirmTaskDelete(task: Task): void {
    openTaskDialog({ kind: "delete", task });
  }

  async function changeTaskStatus(taskId: string, status: TaskStatus): Promise<void> {
    if (options.isArchivedChannel.value) {
      return;
    }
    if (
      !(await mutateTasks((channelId) => updateTask(channelId, taskId, { status }))) &&
      taskWriteError.value
    ) {
      options.toasts.error(taskWriteError.value);
    }
  }

  async function saveTask(operation: (channelId: string) => Promise<unknown>): Promise<void> {
    if (options.isArchivedChannel.value) {
      return;
    }
    if (await mutateTasks(operation)) {
      closeTaskDialog();
    }
  }

  async function submitCreateTask(request: CreateTask): Promise<void> {
    await saveTask((channelId) => createTask(channelId, request));
  }

  async function submitUpdateTask(id: string, request: UpdateTask): Promise<void> {
    await saveTask((channelId) => updateTask(channelId, id, request));
  }

  async function confirmTaskRemoval(): Promise<void> {
    const dialog = taskDialog.value;
    if (dialog?.kind === "delete") {
      await saveTask((channelId) => deleteTask(channelId, dialog.task.id));
    }
  }

  return {
    tasks,
    taskLoading,
    taskSaving,
    taskLoadError,
    taskWriteError,
    taskDialog,
    selectedTask,
    refreshTasks,
    markTasksStale,
    selectTask,
    openTaskDialog,
    closeTaskDialog,
    clearTaskDialog,
    addSubtask,
    editTask,
    confirmTaskDelete,
    changeTaskStatus,
    submitCreateTask,
    submitUpdateTask,
    confirmTaskRemoval,
  };
}
