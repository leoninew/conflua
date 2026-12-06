import { expect, it } from "vitest";

import {
  blockedChoices,
  pickDefaultTask,
  resolveCollapsedTaskIds,
  taskRelations,
  taskRows,
} from "@/domains/room/taskTree";
import { taskFixture } from "../../fixtures/task";

it("groups rows by parent and excludes only the cycle-forming choices for each relation", () => {
  const root = taskFixture(1);
  const other = taskFixture(2, { dependsOnTaskIds: [root.id] });
  const child = taskFixture(3, { parentTaskId: root.id });
  const nested = taskFixture(4, { parentTaskId: child.id, dependsOnTaskIds: [other.id] });
  const tasks = [root, other, child, nested];
  expect(taskRows(tasks).map(({ task, depth }) => [task.seq, depth])).toEqual([
    [1, 0],
    [3, 1],
    [4, 2],
    [2, 0],
  ]);
  expect(blockedChoices(tasks, root.id, "parent")).toEqual(new Set([root.id, child.id, nested.id]));
  expect(blockedChoices(tasks, root.id, "dependency")).toEqual(
    new Set([root.id, other.id, nested.id]),
  );
});

it("promotes matching descendants when all ancestors are filtered out", () => {
  const root = taskFixture(1, { status: "done" });
  const parent = taskFixture(2, { parentTaskId: root.id, status: "done" });
  const child = taskFixture(3, { parentTaskId: parent.id });
  const sibling = taskFixture(4);

  expect(taskRows([root, parent, child, sibling], (task) => task.status === "todo")).toEqual([
    { task: child, depth: 0, hiddenParentId: parent.id, hasChildren: false, childCount: 0 },
    { task: sibling, depth: 0, hiddenParentId: null, hasChildren: false, childCount: 0 },
  ]);
});

it("indents by visible ancestors while retaining the immediate filtered parent", () => {
  const root = taskFixture(1);
  const parent = taskFixture(2, { parentTaskId: root.id, assigneeMemberId: "other" });
  const child = taskFixture(3, { parentTaskId: parent.id });
  const grandchild = taskFixture(4, { parentTaskId: child.id });

  expect(
    taskRows([root, parent, child, grandchild], (task) => task.assigneeMemberId === null),
  ).toEqual([
    { task: root, depth: 0, hiddenParentId: null, hasChildren: true, childCount: 1 },
    { task: child, depth: 1, hiddenParentId: parent.id, hasChildren: true, childCount: 1 },
    { task: grandchild, depth: 2, hiddenParentId: null, hasChildren: false, childCount: 0 },
  ]);
});

it("skips subtrees of collapsed visible tasks without hiding descendants of filtered parents", () => {
  const root = taskFixture(1);
  const child = taskFixture(2, { parentTaskId: root.id, status: "done" });
  const grandchild = taskFixture(3, { parentTaskId: child.id });
  const leafParent = taskFixture(4);
  const hiddenOnlyChild = taskFixture(5, { parentTaskId: leafParent.id, status: "done" });
  const tasks = [root, child, grandchild, leafParent, hiddenOnlyChild];

  const collapsedRoot = taskRows(tasks, () => true, new Set([root.id]));
  expect(
    collapsedRoot.map(({ task, hasChildren, childCount }) => [task.seq, hasChildren, childCount]),
  ).toEqual([
    [1, true, 1],
    [4, true, 1],
    [5, false, 0],
  ]);

  const filteredWithCollapsedHiddenParent = taskRows(
    tasks,
    (task) => task.status === "todo",
    new Set([child.id]),
  );
  expect(filteredWithCollapsedHiddenParent).toEqual([
    { task: root, depth: 0, hiddenParentId: null, hasChildren: true, childCount: 1 },
    { task: grandchild, depth: 1, hiddenParentId: child.id, hasChildren: false, childCount: 0 },
    { task: leafParent, depth: 0, hiddenParentId: null, hasChildren: false, childCount: 1 },
  ]);
});

it("picks the first open task in tree order or falls back to the first closed task", () => {
  expect(pickDefaultTask([])).toBeUndefined();

  const root = taskFixture(1, { status: "done" });
  const sibling = taskFixture(2, { status: "in_progress" });
  const child = taskFixture(3, { parentTaskId: root.id, status: "todo" });
  expect(pickDefaultTask([root, sibling, child])?.id).toBe(child.id);

  const cancelled = taskFixture(4, { status: "cancelled" });
  expect(pickDefaultTask([root, cancelled])?.id).toBe(root.id);
});

it("resolves parent, ordered prerequisites, children, and dependents", () => {
  const parent = taskFixture(1);
  const depSecond = taskFixture(2);
  const depFirst = taskFixture(3);
  const target = taskFixture(4, {
    parentTaskId: parent.id,
    dependsOnTaskIds: [depFirst.id, depSecond.id],
  });
  const childA = taskFixture(5, { parentTaskId: target.id });
  const childB = taskFixture(6, { parentTaskId: target.id, dependsOnTaskIds: [target.id] });
  const downstream = taskFixture(7, { dependsOnTaskIds: [target.id] });
  const tasks = [parent, depSecond, depFirst, target, childA, childB, downstream];

  expect(taskRelations(tasks, target.id)).toEqual({
    parent,
    prerequisites: [depFirst, depSecond],
    children: [childA, childB],
    dependents: [childB, downstream],
  });
  expect(taskRelations(tasks, "missing")).toEqual({
    parent: undefined,
    prerequisites: [],
    children: [],
    dependents: [],
  });
});

it("collapses parent tasks by default only when defaultCollapsed is enabled and honors overrides", () => {
  const root = taskFixture(1);
  const child = taskFixture(2, { parentTaskId: root.id });
  const nested = taskFixture(3, { parentTaskId: child.id });
  const standalone = taskFixture(4);
  const tasks = [root, child, nested, standalone];

  expect(resolveCollapsedTaskIds(tasks, false, new Map())).toEqual(new Set());
  expect(resolveCollapsedTaskIds(tasks, false, new Map([[root.id, true]]))).toEqual(
    new Set([root.id]),
  );

  expect(resolveCollapsedTaskIds(tasks, true, new Map())).toEqual(new Set([root.id, child.id]));
  expect(
    resolveCollapsedTaskIds(
      tasks,
      true,
      new Map([
        [root.id, false],
        [child.id, true],
      ]),
    ),
  ).toEqual(new Set([child.id]));

  const collapsedDefaultRows = taskRows(
    tasks,
    () => true,
    resolveCollapsedTaskIds(tasks, true, new Map()),
  );
  expect(collapsedDefaultRows.map(({ task, hasChildren }) => [task.seq, hasChildren])).toEqual([
    [1, true],
    [4, false],
  ]);

  const expandedRootRows = taskRows(
    tasks,
    () => true,
    resolveCollapsedTaskIds(tasks, true, new Map([[root.id, false]])),
  );
  expect(expandedRootRows.map(({ task, hasChildren }) => [task.seq, hasChildren])).toEqual([
    [1, true],
    [2, true],
    [4, false],
  ]);
});
