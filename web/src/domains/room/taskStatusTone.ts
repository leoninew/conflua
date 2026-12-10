import type { TaskStatus } from "@/services/taskApi";

export type StatusBadgeTone = "neutral" | "info" | "success" | "warning" | "danger";

const TASK_STATUS_TONES: Record<TaskStatus, StatusBadgeTone> = {
  todo: "neutral",
  in_progress: "info",
  blocked: "warning",
  done: "success",
  cancelled: "neutral",
};

export function taskStatusTone(status: TaskStatus): StatusBadgeTone {
  return TASK_STATUS_TONES[status];
}
