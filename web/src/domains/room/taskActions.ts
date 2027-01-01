import type { AppIconName } from "@/components/AppIcon.vue";
import type { ContextMenuItem } from "@/services/contextMenu";
import { taskStatuses, type Task, type TaskStatus } from "@/services/taskApi";
import { copyText } from "@/utils/clipboard";

export type TaskTranslateFn = (key: string, params?: Record<string, unknown>) => string;

export type TaskActionKey =
  "viewDetails" | "addSubtask" | "edit" | "openSourceMessage" | "copyId" | "delete";

export interface TaskActionEntry {
  kind: "action";
  key: TaskActionKey;
  label: string;
  icon: AppIconName;
  tone?: "default" | "destructive";
  disabled?: boolean;
}

export interface TaskActionSeparator {
  kind: "separator";
}

export type TaskMenuEntry = TaskActionEntry | TaskActionSeparator;

const TASK_ACTION_FALLBACK_MESSAGES = {
  "tasks.viewDetails": "View details",
  "tasks.changeStatusAction": "Change status",
  "tasks.copyId": "Copy task ID",
  "tasks.idCopied": "Copied T{seq}",
  "tasks.openSourceMessage": "Locate source message #{seq}",
  "tasks.dagCanvasActions": "Canvas actions",
} as const satisfies Record<string, string>;

export type TaskActionFallbackKey = keyof typeof TASK_ACTION_FALLBACK_MESSAGES;

function interpolate(template: string, params?: Record<string, unknown>): string {
  if (!params) {
    return template;
  }
  return template.replace(/\{(\w+)\}/g, (match, name: string) => {
    const value = params[name];
    return value === undefined || value === null ? match : String(value);
  });
}

export function resolveTaskActionText(
  translate: TaskTranslateFn,
  key: string,
  params?: Record<string, unknown>,
): string {
  const translated = translate(key, params);
  if (translated && translated !== key) {
    return translated;
  }
  if (key in TASK_ACTION_FALLBACK_MESSAGES) {
    return interpolate(TASK_ACTION_FALLBACK_MESSAGES[key as TaskActionFallbackKey], params);
  }
  return key;
}

export function hasTaskSourceMessage(task: Pick<Task, "sourceMessageSeq">): boolean {
  return (
    typeof task.sourceMessageSeq === "number" &&
    Number.isFinite(task.sourceMessageSeq) &&
    task.sourceMessageSeq > 0
  );
}

/** Copies `T<seq>` without surfacing rejected clipboard promises as unhandled rejections. */
export function copyTaskId(
  task: Pick<Task, "seq">,
  onCopied?: (seq: number) => void,
): Promise<void> {
  return copyText(`T${task.seq}`)
    .then(() => {
      onCopied?.(task.seq);
    })
    .catch(() => undefined);
}

export interface BuildTaskActionsParams {
  task: Pick<Task, "id" | "seq" | "status" | "sourceMessageSeq">;
  readonly: boolean;
  saving?: boolean;
  translate: TaskTranslateFn;
}

export function buildTaskDropdownActions(params: BuildTaskActionsParams): TaskMenuEntry[] {
  const { task, readonly, translate } = params;
  const saving = Boolean(params.saving);
  const entries: TaskMenuEntry[] = [
    {
      kind: "action",
      key: "viewDetails",
      label: resolveTaskActionText(translate, "tasks.viewDetails"),
      icon: "info",
    },
  ];

  if (!readonly) {
    entries.push(
      {
        kind: "action",
        key: "addSubtask",
        label: resolveTaskActionText(translate, "tasks.newSubtask"),
        icon: "plus",
        disabled: saving,
      },
      {
        kind: "action",
        key: "edit",
        label: resolveTaskActionText(translate, "common.edit"),
        icon: "edit",
        disabled: saving,
      },
    );
  }

  entries.push({ kind: "separator" });

  if (hasTaskSourceMessage(task)) {
    entries.push({
      kind: "action",
      key: "openSourceMessage",
      label: resolveTaskActionText(translate, "tasks.openSourceMessage", {
        seq: task.sourceMessageSeq,
      }),
      icon: "chat",
    });
  }

  entries.push({
    kind: "action",
    key: "copyId",
    label: resolveTaskActionText(translate, "tasks.copyId"),
    icon: "copy",
  });

  if (!readonly) {
    entries.push(
      { kind: "separator" },
      {
        kind: "action",
        key: "delete",
        label: resolveTaskActionText(translate, "common.delete"),
        icon: "trash",
        tone: "destructive",
        disabled: saving,
      },
    );
  }

  return entries;
}

export interface BuildTaskContextMenuParams extends BuildTaskActionsParams {
  onViewDetails: () => void;
  onUpdateStatus: (status: TaskStatus) => void;
  onAddSubtask: () => void;
  onEdit: () => void;
  onOpenSourceMessage: (seq: number) => void;
  onCopyId: () => void | Promise<void>;
  onDelete: () => void;
}

export function buildTaskContextMenuItems(params: BuildTaskContextMenuParams): ContextMenuItem[] {
  const { task, readonly, translate } = params;
  const saving = Boolean(params.saving);
  const items: ContextMenuItem[] = [
    {
      id: "task-view-details",
      label: resolveTaskActionText(translate, "tasks.viewDetails"),
      icon: "info",
      onSelect: params.onViewDetails,
    },
  ];

  if (!readonly) {
    items.push(
      {
        kind: "submenu",
        id: "task-change-status",
        label: resolveTaskActionText(translate, "tasks.changeStatusAction"),
        icon: "check-circle",
        disabled: saving,
        items: taskStatuses.map((status) => ({
          id: `task-status-${status}`,
          label: resolveTaskActionText(translate, `tasks.states.${status}`),
          checked: task.status === status,
          disabled: saving,
          onSelect: () => {
            if (status !== task.status) {
              params.onUpdateStatus(status);
            }
          },
        })),
      },
      {
        id: "task-add-subtask",
        label: resolveTaskActionText(translate, "tasks.newSubtask"),
        icon: "plus",
        disabled: saving,
        onSelect: params.onAddSubtask,
      },
      {
        id: "task-edit",
        label: resolveTaskActionText(translate, "common.edit"),
        icon: "edit",
        disabled: saving,
        onSelect: params.onEdit,
      },
    );
  }

  items.push({ kind: "separator" });

  if (hasTaskSourceMessage(task)) {
    const seq = task.sourceMessageSeq!;
    items.push({
      id: "task-open-source-message",
      label: resolveTaskActionText(translate, "tasks.openSourceMessage", { seq }),
      icon: "chat",
      onSelect: () => params.onOpenSourceMessage(seq),
    });
  }

  items.push({
    id: "task-copy-id",
    label: resolveTaskActionText(translate, "tasks.copyId"),
    icon: "copy",
    onSelect: params.onCopyId,
  });

  if (!readonly) {
    items.push(
      { kind: "separator" },
      {
        id: "task-delete",
        label: resolveTaskActionText(translate, "common.delete"),
        icon: "trash",
        tone: "destructive",
        disabled: saving,
        onSelect: params.onDelete,
      },
    );
  }

  return items;
}

export interface BuildTaskDagCanvasContextMenuParams {
  readonly: boolean;
  saving?: boolean;
  hasRenderableDag: boolean;
  hasCustomPositions: boolean;
  canZoomIn: boolean;
  canZoomOut: boolean;
  translate: TaskTranslateFn;
  onCreate: () => void;
  onFitView: () => void;
  onResetLayout: () => void;
  onZoomIn: () => void;
  onZoomOut: () => void;
}

export function buildTaskDagCanvasContextMenuItems(
  params: BuildTaskDagCanvasContextMenuParams,
): ContextMenuItem[] {
  const { readonly, translate } = params;
  const saving = Boolean(params.saving);
  const items: ContextMenuItem[] = [];

  if (!readonly) {
    items.push(
      {
        id: "dag-create-task",
        label: resolveTaskActionText(translate, "tasks.create"),
        icon: "plus",
        disabled: saving,
        onSelect: params.onCreate,
      },
      { kind: "separator" },
    );
  }

  items.push({
    id: "dag-fit-view",
    label: resolveTaskActionText(translate, "tasks.dagFitView"),
    icon: "fit-view",
    disabled: !params.hasRenderableDag,
    onSelect: params.onFitView,
  });

  if (!readonly) {
    items.push({
      id: "dag-reset-layout",
      label: resolveTaskActionText(translate, "tasks.dagResetLayout"),
      icon: "refresh",
      disabled: !params.hasCustomPositions,
      onSelect: params.onResetLayout,
    });
  }

  items.push(
    { kind: "separator" },
    {
      id: "dag-zoom-in",
      label: resolveTaskActionText(translate, "tasks.dagZoomIn"),
      icon: "zoom-in",
      disabled: !params.hasRenderableDag || !params.canZoomIn,
      onSelect: params.onZoomIn,
    },
    {
      id: "dag-zoom-out",
      label: resolveTaskActionText(translate, "tasks.dagZoomOut"),
      icon: "zoom-out",
      disabled: !params.hasRenderableDag || !params.canZoomOut,
      onSelect: params.onZoomOut,
    },
  );

  return items;
}
