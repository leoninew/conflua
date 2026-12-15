import { describe, expect, it, vi } from "vitest";
import { computed, effectScope, ref } from "vue";

import { computeFitTransform } from "@/domains/room/taskDag";
import { useTaskDagViewport } from "@/domains/room/useTaskDagViewport";
import type { Task } from "@/services/taskApi";

import { taskFixture } from "../../fixtures/task";

function createFakeViewport(width: number, height: number) {
  return {
    clientWidth: width,
    clientHeight: height,
  } as HTMLElement;
}

describe("useTaskDagViewport", () => {
  it("re-fits when viewport expands from a transient narrow width on room remount", () => {
    const t1 = taskFixture(1, { status: "done" });
    const t2 = taskFixture(2, { dependsOnTaskIds: [t1.id] });
    const t3 = taskFixture(3, { dependsOnTaskIds: [t2.id] });
    const tasks = ref<Task[]>([t1, t2, t3]);

    const scope = effectScope();
    const dag = scope.run(() =>
      useTaskDagViewport({
        tasks: computed(() => tasks.value),
        byId: computed(() => new Map(tasks.value.map((task) => [task.id, task]))),
        readonly: computed(() => false),
        onSelect: vi.fn(),
      }),
    )!;

    try {
      // Simulate SplitterPanel initial narrow width before layout settles.
      const viewport = createFakeViewport(36, 760);
      dag.viewportRef.value = viewport;
      dag.syncViewportSize();

      const transientExpected = computeFitTransform(dag.dagLayout.value.bounds, 36, 760);
      expect(dag.transform.value).toEqual(transientExpected);
      expect(dag.transform.value.x).toBeLessThan(0);

      // SplitterGroup settles to full desktop width; ResizeObserver fires syncViewportSize.
      Object.assign(viewport, { clientWidth: 920, clientHeight: 760 });
      dag.syncViewportSize();

      const settledExpected = computeFitTransform(dag.dagLayout.value.bounds, 920, 760);
      expect(dag.transform.value).toEqual(settledExpected);
      expect(dag.transform.value.scale).toBeGreaterThan(transientExpected.scale);
      expect(dag.transform.value.x).toBeGreaterThanOrEqual(0);
    } finally {
      scope.stop();
    }
  });

  it("preserves user zoom on resize and resumes auto-fit after clicking fitView", () => {
    const t1 = taskFixture(1);
    const t2 = taskFixture(2, { dependsOnTaskIds: [t1.id] });
    const tasks = ref<Task[]>([t1, t2]);

    const scope = effectScope();
    const dag = scope.run(() =>
      useTaskDagViewport({
        tasks: computed(() => tasks.value),
        byId: computed(() => new Map(tasks.value.map((task) => [task.id, task]))),
        readonly: computed(() => false),
        onSelect: vi.fn(),
      }),
    )!;

    try {
      const viewport = createFakeViewport(900, 700);
      dag.viewportRef.value = viewport;
      dag.syncViewportSize();

      // User manually zooms in.
      dag.zoomBy(1.25);
      const userTransform = { ...dag.transform.value };

      // Resizing the sidebar should not overwrite the user's manual zoom/pan.
      Object.assign(viewport, { clientWidth: 760, clientHeight: 700 });
      dag.syncViewportSize();
      expect(dag.transform.value).toEqual(userTransform);

      // Clicking fitView re-enables auto-fit tracking.
      dag.fitView();
      expect(dag.transform.value).toEqual(
        computeFitTransform(dag.dagLayout.value.bounds, 760, 700),
      );

      Object.assign(viewport, { clientWidth: 1000, clientHeight: 700 });
      dag.syncViewportSize();
      expect(dag.transform.value).toEqual(
        computeFitTransform(dag.dagLayout.value.bounds, 1000, 700),
      );
    } finally {
      scope.stop();
    }
  });
});
