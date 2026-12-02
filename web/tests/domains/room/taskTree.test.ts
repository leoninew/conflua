import { expect, it } from "vitest";

import { blockedChoices, taskRows } from "@/domains/room/taskTree";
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
