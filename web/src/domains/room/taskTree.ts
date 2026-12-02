import type { Task } from "@/services/taskApi";

export function taskRows(tasks: Task[]): { task: Task; depth: number }[] {
  const children = new Map<string | null, Task[]>();
  for (const task of tasks) {
    const siblings = children.get(task.parentTaskId) ?? [];
    siblings.push(task);
    children.set(task.parentTaskId, siblings);
  }
  const rows: { task: Task; depth: number }[] = [];
  const stack = (children.get(null) ?? []).map((task) => ({ task, depth: 0 })).reverse();
  while (stack.length) {
    const row = stack.pop()!;
    rows.push(row);
    const nested = children.get(row.task.id) ?? [];
    for (let index = nested.length - 1; index >= 0; index--) {
      stack.push({ task: nested[index], depth: row.depth + 1 });
    }
  }
  return rows;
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
