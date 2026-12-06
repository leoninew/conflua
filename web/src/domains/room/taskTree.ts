import type { Task } from "@/services/taskApi";

export type TaskRow = {
  task: Task;
  depth: number;
  hiddenParentId: string | null;
  hasChildren: boolean;
  childCount: number;
};

export function taskRows(
  tasks: Task[],
  matches: (task: Task) => boolean = () => true,
  collapsedIds?: ReadonlySet<string>,
): TaskRow[] {
  const ids = new Set(tasks.map((task) => task.id));
  const children = new Map<string | null, Task[]>();
  const visibleMap = new Map<string, boolean>();
  for (const task of tasks) {
    visibleMap.set(task.id, matches(task));
    const parentId = task.parentTaskId && ids.has(task.parentTaskId) ? task.parentTaskId : null;
    const siblings = children.get(parentId) ?? [];
    siblings.push(task);
    children.set(parentId, siblings);
  }

  const visibleDescendantMemo = new Map<string, boolean>();
  const hasVisibleDescendant = (taskId: string, visiting = new Set<string>()): boolean => {
    const cached = visibleDescendantMemo.get(taskId);
    if (cached !== undefined) {
      return cached;
    }
    if (visiting.has(taskId)) {
      return false;
    }
    visiting.add(taskId);
    let found = false;
    for (const child of children.get(taskId) ?? []) {
      if (visibleMap.get(child.id) || hasVisibleDescendant(child.id, visiting)) {
        found = true;
        break;
      }
    }
    visiting.delete(taskId);
    visibleDescendantMemo.set(taskId, found);
    return found;
  };

  const buildRow = (task: Task, depth: number, hiddenParentId: string | null): TaskRow => {
    const nested = children.get(task.id) ?? [];
    return {
      task,
      depth,
      hiddenParentId,
      hasChildren: hasVisibleDescendant(task.id),
      childCount: nested.length,
    };
  };

  const rows: TaskRow[] = [];
  const stack: TaskRow[] = (children.get(null) ?? [])
    .map((task) => buildRow(task, 0, task.parentTaskId))
    .reverse();
  while (stack.length) {
    const row = stack.pop()!;
    const visible = visibleMap.get(row.task.id) ?? false;
    if (visible) {
      rows.push(row);
      if (collapsedIds?.has(row.task.id)) {
        continue;
      }
    }
    const nested = children.get(row.task.id) ?? [];
    for (let index = nested.length - 1; index >= 0; index--) {
      stack.push(
        buildRow(nested[index], visible ? row.depth + 1 : row.depth, visible ? null : row.task.id),
      );
    }
  }
  return rows;
}

export function resolveCollapsedTaskIds(
  tasks: readonly Task[],
  defaultCollapsed: boolean,
  overrides: ReadonlyMap<string, boolean>,
): Set<string> {
  const collapsed = new Set<string>();
  if (defaultCollapsed) {
    const parentIds = new Set<string>();
    for (const task of tasks) {
      if (task.parentTaskId) {
        parentIds.add(task.parentTaskId);
      }
    }
    for (const id of parentIds) {
      if (overrides.get(id) !== false) {
        collapsed.add(id);
      }
    }
  }
  for (const [id, isCollapsed] of overrides) {
    if (isCollapsed) {
      collapsed.add(id);
    }
  }
  return collapsed;
}

export function pickDefaultTask(tasks: Task[]): Task | undefined {
  const rows = taskRows(tasks);
  if (!rows.length) {
    return undefined;
  }
  const open = rows.find(({ task }) => task.status !== "done" && task.status !== "cancelled");
  return (open ?? rows[0]).task;
}

export function taskRelations(
  tasks: Task[],
  taskId: string,
): { parent: Task | undefined; prerequisites: Task[]; children: Task[]; dependents: Task[] } {
  const byId = new Map(tasks.map((task) => [task.id, task]));
  const target = byId.get(taskId);
  if (!target) {
    return { parent: undefined, prerequisites: [], children: [], dependents: [] };
  }
  const parent = target.parentTaskId ? byId.get(target.parentTaskId) : undefined;
  const prerequisites = target.dependsOnTaskIds
    .map((id) => byId.get(id))
    .filter((task): task is Task => task !== undefined);
  const children = tasks.filter((task) => task.parentTaskId === taskId);
  const dependents = tasks.filter((task) => task.dependsOnTaskIds.includes(taskId));
  return { parent, prerequisites, children, dependents };
}

export function blockedChoices(
  tasks: Task[],
  id: string | undefined,
  relation: "parent" | "dependency",
): Set<string> {
  if (!id) {
    return new Set();
  }
  const reverse = new Map<string, string[]>();
  for (const task of tasks) {
    const links =
      relation === "dependency"
        ? task.dependsOnTaskIds
        : task.parentTaskId
          ? [task.parentTaskId]
          : [];
    for (const link of links) {
      const dependents = reverse.get(link) ?? [];
      dependents.push(task.id);
      reverse.set(link, dependents);
    }
  }
  const blocked = new Set<string>();
  const pending = [id];
  while (pending.length) {
    const next = pending.pop()!;
    if (blocked.has(next)) {
      continue;
    }
    blocked.add(next);
    for (const linked of reverse.get(next) ?? []) {
      pending.push(linked);
    }
  }
  return blocked;
}
