import {
  DAG_MAX_SCALE,
  DAG_MIN_SCALE,
  round,
  roundScale,
  type TaskDagBounds,
  type TaskDagLineage,
  type TaskDagPosition,
  type TaskDagTransform,
} from "@/domains/room/taskDagTypes";
import type { Task } from "@/services/taskApi";

export function taskDagLineage(tasks: readonly Task[], taskId: string): TaskDagLineage {
  const byId = new Map(tasks.map((task) => [task.id, task]));
  if (!byId.has(taskId)) {
    return { ancestors: new Set(), descendants: new Set() };
  }

  const reverse = new Map<string, string[]>();
  for (const task of tasks) {
    for (const depId of task.dependsOnTaskIds) {
      if (depId === task.id || !byId.has(depId)) {
        continue;
      }
      const list = reverse.get(depId) ?? [];
      list.push(task.id);
      reverse.set(depId, list);
    }
  }

  const ancestors = new Set<string>();
  const pendingUp = [...(byId.get(taskId)?.dependsOnTaskIds ?? [])];
  while (pendingUp.length) {
    const current = pendingUp.pop()!;
    if (current === taskId || ancestors.has(current) || !byId.has(current)) {
      continue;
    }
    ancestors.add(current);
    for (const depId of byId.get(current)!.dependsOnTaskIds) {
      pendingUp.push(depId);
    }
  }

  const descendants = new Set<string>();
  const pendingDown = [...(reverse.get(taskId) ?? [])];
  while (pendingDown.length) {
    const current = pendingDown.pop()!;
    if (current === taskId || descendants.has(current) || !byId.has(current)) {
      continue;
    }
    descendants.add(current);
    for (const nextId of reverse.get(current) ?? []) {
      pendingDown.push(nextId);
    }
  }

  return { ancestors, descendants };
}

export function clampDagScale(scale: number): number {
  return Math.min(DAG_MAX_SCALE, Math.max(DAG_MIN_SCALE, scale));
}

export function computeFitTransform(
  dagLayout: Pick<TaskDagBounds, "width" | "height"> &
    Partial<Pick<TaskDagBounds, "minX" | "minY">>,
  viewportWidth: number,
  viewportHeight: number,
): TaskDagTransform {
  if (dagLayout.width <= 0 || dagLayout.height <= 0 || viewportWidth <= 0 || viewportHeight <= 0) {
    return { x: 0, y: 0, scale: 1 };
  }
  const minX = dagLayout.minX ?? 0;
  const minY = dagLayout.minY ?? 0;
  const scale = clampDagScale(
    Math.min(1, viewportWidth / dagLayout.width, viewportHeight / dagLayout.height),
  );
  return {
    x: round((viewportWidth - dagLayout.width * scale) / 2 - minX * scale),
    y: round((viewportHeight - dagLayout.height * scale) / 2 - minY * scale),
    scale: roundScale(scale),
  };
}

export function computePinchTransform(
  startTransform: TaskDagTransform,
  startMidpoint: TaskDagPosition,
  startDistance: number,
  currentMidpoint: TaskDagPosition,
  currentDistance: number,
): TaskDagTransform {
  if (
    !Number.isFinite(startDistance) ||
    !Number.isFinite(currentDistance) ||
    startDistance <= 0 ||
    currentDistance <= 0 ||
    !Number.isFinite(startTransform.scale) ||
    startTransform.scale <= 0
  ) {
    return { ...startTransform };
  }
  const nextScale = clampDagScale(startTransform.scale * (currentDistance / startDistance));
  const worldX = (startMidpoint.x - startTransform.x) / startTransform.scale;
  const worldY = (startMidpoint.y - startTransform.y) / startTransform.scale;
  return {
    x: round(currentMidpoint.x - worldX * nextScale),
    y: round(currentMidpoint.y - worldY * nextScale),
    scale: roundScale(nextScale),
  };
}
