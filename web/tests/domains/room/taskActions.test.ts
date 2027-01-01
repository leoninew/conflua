import { describe, expect, it, vi } from "vitest";

import type {
  ContextMenuActionItem,
  ContextMenuItem,
  ContextMenuSubmenuItem,
} from "@/services/contextMenu";
import {
  buildTaskContextMenuItems,
  buildTaskDagCanvasContextMenuItems,
  buildTaskDropdownActions,
  copyTaskId,
  hasTaskSourceMessage,
  resolveTaskActionText,
} from "@/domains/room/taskActions";
import { taskStatuses } from "@/services/taskApi";
import * as clipboardModule from "@/utils/clipboard";
import { taskFixture } from "../../fixtures/task";

const passthrough = (key: string) => key;

function actionItems(items: readonly ContextMenuItem[]): ContextMenuActionItem[] {
  return items.filter(
    (item): item is ContextMenuActionItem => item.kind !== "separator" && item.kind !== "submenu",
  );
}

function findItem<T extends ContextMenuItem = ContextMenuActionItem>(
  items: readonly ContextMenuItem[],
  id: string,
): T {
  const found = items.find((item) => item.kind !== "separator" && item.id === id);
  expect(found, `missing menu item ${id}`).toBeDefined();
  return found as T;
}

describe("taskActions", () => {
  it("resolves translated labels and falls back to default English strings when keys are absent", () => {
    expect(resolveTaskActionText(passthrough, "tasks.viewDetails")).toBe("View details");
    expect(resolveTaskActionText(passthrough, "tasks.openSourceMessage", { seq: 12 })).toBe(
      "Locate source message #12",
    );
    expect(
      resolveTaskActionText(
        (key) => (key === "tasks.viewDetails" ? "查看详情" : key),
        "tasks.viewDetails",
      ),
    ).toBe("查看详情");
  });

  it("detects positive finite sourceMessageSeq values", () => {
    expect(hasTaskSourceMessage({ sourceMessageSeq: 5 })).toBe(true);
    expect(hasTaskSourceMessage({ sourceMessageSeq: 0 })).toBe(false);
    expect(hasTaskSourceMessage({ sourceMessageSeq: -1 })).toBe(false);
    expect(hasTaskSourceMessage({ sourceMessageSeq: null })).toBe(false);
  });

  it("copies T<seq> safely and swallows clipboard rejections", async () => {
    const spy = vi.spyOn(clipboardModule, "copyText").mockResolvedValueOnce(undefined);
    const onCopied = vi.fn();
    try {
      await copyTaskId({ seq: 7 }, onCopied);
      expect(spy).toHaveBeenCalledWith("T7");
      expect(onCopied).toHaveBeenCalledWith(7);

      spy.mockRejectedValueOnce(new Error("denied"));
      const onCopiedAfterFail = vi.fn();
      await expect(copyTaskId({ seq: 8 }, onCopiedAfterFail)).resolves.toBeUndefined();
      expect(onCopiedAfterFail).not.toHaveBeenCalled();
    } finally {
      spy.mockRestore();
    }
  });

  it("builds consistent dropdown actions for active, saving, and readonly tasks", () => {
    const withSource = taskFixture(3, { sourceMessageSeq: 12 });
    const active = buildTaskDropdownActions({
      task: withSource,
      readonly: false,
      saving: false,
      translate: passthrough,
    });
    expect(active.flatMap((entry) => (entry.kind === "action" ? [entry.key] : []))).toEqual([
      "viewDetails",
      "addSubtask",
      "edit",
      "openSourceMessage",
      "copyId",
      "delete",
    ]);

    const saving = buildTaskDropdownActions({
      task: withSource,
      readonly: false,
      saving: true,
      translate: passthrough,
    });
    for (const entry of saving) {
      if (entry.kind === "action" && ["addSubtask", "edit", "delete"].includes(entry.key)) {
        expect(entry.disabled).toBe(true);
      }
    }

    const readonlyNoSource = buildTaskDropdownActions({
      task: taskFixture(4, { sourceMessageSeq: null }),
      readonly: true,
      translate: passthrough,
    });
    expect(
      readonlyNoSource.flatMap((entry) => (entry.kind === "action" ? [entry.key] : [])),
    ).toEqual(["viewDetails", "copyId"]);
  });

  it("builds task context menu with 5-state radio submenu and strict readonly hiding", () => {
    const onUpdateStatus = vi.fn();
    const task = taskFixture(9, { status: "in_progress", sourceMessageSeq: 22 });
    const items = buildTaskContextMenuItems({
      task,
      readonly: false,
      saving: false,
      translate: passthrough,
      onViewDetails: vi.fn(),
      onUpdateStatus,
      onAddSubtask: vi.fn(),
      onEdit: vi.fn(),
      onOpenSourceMessage: vi.fn(),
      onCopyId: vi.fn(),
      onDelete: vi.fn(),
    });

    const statusSubmenu = findItem<ContextMenuSubmenuItem>(items, "task-change-status");
    expect(statusSubmenu.kind).toBe("submenu");
    const stateItems = actionItems(statusSubmenu.items);
    expect(stateItems.map((item) => item.id)).toEqual(
      taskStatuses.map((status) => `task-status-${status}`),
    );
    expect(stateItems.filter((item) => item.checked).map((item) => item.id)).toEqual([
      "task-status-in_progress",
    ]);

    // Selecting the current status is a no-op; selecting another emits updateStatus
    findItem(statusSubmenu.items, "task-status-in_progress").onSelect();
    expect(onUpdateStatus).not.toHaveBeenCalled();
    findItem(statusSubmenu.items, "task-status-done").onSelect();
    expect(onUpdateStatus).toHaveBeenCalledWith("done");

    const readonlyItems = buildTaskContextMenuItems({
      task,
      readonly: true,
      translate: passthrough,
      onViewDetails: vi.fn(),
      onUpdateStatus,
      onAddSubtask: vi.fn(),
      onEdit: vi.fn(),
      onOpenSourceMessage: vi.fn(),
      onCopyId: vi.fn(),
      onDelete: vi.fn(),
    });
    expect(
      readonlyItems.filter((item) => item.kind !== "separator").map((item) => item.id),
    ).toEqual(["task-view-details", "task-open-source-message", "task-copy-id"]);
  });

  it("builds DAG blank canvas menu respecting readonly, custom positions, and zoom bounds", () => {
    const active = buildTaskDagCanvasContextMenuItems({
      readonly: false,
      saving: false,
      hasRenderableDag: true,
      hasCustomPositions: true,
      canZoomIn: true,
      canZoomOut: false,
      translate: passthrough,
      onCreate: vi.fn(),
      onFitView: vi.fn(),
      onResetLayout: vi.fn(),
      onZoomIn: vi.fn(),
      onZoomOut: vi.fn(),
    });
    expect(actionItems(active).map((item) => item.id)).toEqual([
      "dag-create-task",
      "dag-fit-view",
      "dag-reset-layout",
      "dag-zoom-in",
      "dag-zoom-out",
    ]);
    expect(findItem(active, "dag-reset-layout").disabled).toBe(false);
    expect(findItem(active, "dag-zoom-in").disabled).toBe(false);
    expect(findItem(active, "dag-zoom-out").disabled).toBe(true);

    const readonly = buildTaskDagCanvasContextMenuItems({
      readonly: true,
      hasRenderableDag: true,
      hasCustomPositions: true,
      canZoomIn: true,
      canZoomOut: true,
      translate: passthrough,
      onCreate: vi.fn(),
      onFitView: vi.fn(),
      onResetLayout: vi.fn(),
      onZoomIn: vi.fn(),
      onZoomOut: vi.fn(),
    });
    expect(actionItems(readonly).map((item) => item.id)).toEqual([
      "dag-fit-view",
      "dag-zoom-in",
      "dag-zoom-out",
    ]);
  });
});
