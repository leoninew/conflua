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

  it("coalesces rapid node drag pointermove events via requestAnimationFrame and flushes on drag end", () => {
    const rafQueue: FrameRequestCallback[] = [];
    const origRaf = globalThis.requestAnimationFrame;
    const origCancelRaf = globalThis.cancelAnimationFrame;
    vi.stubGlobal(
      "requestAnimationFrame",
      vi.fn((cb: FrameRequestCallback) => {
        rafQueue.push(cb);
        return rafQueue.length;
      }),
    );
    vi.stubGlobal("cancelAnimationFrame", vi.fn());

    const t1 = taskFixture(1, { status: "done" });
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
      const node = dag.dagLayout.value.nodes[0]!;
      const startX = node.x;
      const startY = node.y;
      const fakeTarget = {
        setPointerCapture: vi.fn(),
        hasPointerCapture: vi.fn(() => true),
        releasePointerCapture: vi.fn(),
      } as unknown as HTMLElement;
      vi.stubGlobal("HTMLElement", fakeTarget.constructor);

      dag.onNodePointerDown(node, {
        pointerId: 1,
        button: 0,
        clientX: 100,
        clientY: 100,
        currentTarget: fakeTarget,
      } as unknown as PointerEvent);

      // Multiple pointermoves in the same frame only schedule a single rAF callback
      dag.onNodePointerMove({ pointerId: 1, clientX: 130, clientY: 120 } as PointerEvent);
      dag.onNodePointerMove({ pointerId: 1, clientX: 160, clientY: 150 } as PointerEvent);
      expect(rafQueue).toHaveLength(1);
      expect(dag.dagLayout.value.nodes[0]!.x).toBe(startX);

      // Executing the frame commits the latest coalesced coordinates
      rafQueue.shift()!(16);
      expect(dag.dagLayout.value.nodes[0]!.x).toBe(startX + 60);
      expect(dag.dagLayout.value.nodes[0]!.y).toBe(startY + 50);

      // Pending move before pointerup is flushed immediately on endNodeDrag
      dag.onNodePointerMove({ pointerId: 1, clientX: 200, clientY: 180 } as PointerEvent);
      dag.endNodeDrag({
        pointerId: 1,
        currentTarget: fakeTarget,
      } as unknown as PointerEvent);
      expect(dag.dagLayout.value.nodes[0]!.x).toBe(startX + 100);
      expect(dag.dagLayout.value.nodes[0]!.y).toBe(startY + 80);
    } finally {
      scope.stop();
      vi.stubGlobal("requestAnimationFrame", origRaf);
      vi.stubGlobal("cancelAnimationFrame", origCancelRaf);
      vi.unstubAllGlobals();
    }
  });

  it("ignores non-primary mouse buttons across capture, canvas pan, and node drag paths", () => {
    const t1 = taskFixture(1, { status: "done" });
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
      const setCapture = vi.fn();
      const viewport = {
        clientWidth: 900,
        clientHeight: 700,
        setPointerCapture: setCapture,
        hasPointerCapture: vi.fn(() => false),
        releasePointerCapture: vi.fn(),
      } as unknown as HTMLElement;
      dag.viewportRef.value = viewport;
      dag.syncViewportSize();

      const initialTransform = { ...dag.transform.value };
      const node = dag.dagLayout.value.nodes[0]!;
      const initialNodePos = { x: node.x, y: node.y };
      const captureStop = vi.fn();

      // Right-click & middle-click on capture, viewport pan, and node drag all do nothing
      for (const button of [1, 2]) {
        dag.onViewportPointerDownCapture({
          pointerType: "mouse",
          pointerId: 10 + button,
          button,
          clientX: 200,
          clientY: 200,
          target: viewport,
          stopPropagation: captureStop,
        } as unknown as PointerEvent);
        dag.onPointerDown({
          pointerId: 10 + button,
          button,
          clientX: 200,
          clientY: 200,
          target: viewport,
        } as unknown as PointerEvent);
        dag.onPointerMove({
          pointerId: 10 + button,
          clientX: 350,
          clientY: 320,
        } as unknown as PointerEvent);
        dag.onNodePointerDown(node, {
          pointerId: 20 + button,
          button,
          clientX: 100,
          clientY: 100,
          currentTarget: viewport,
        } as unknown as PointerEvent);
        dag.onNodePointerMove({
          pointerId: 20 + button,
          clientX: 260,
          clientY: 260,
        } as unknown as PointerEvent);
        dag.endNodeDrag({
          pointerId: 20 + button,
          currentTarget: viewport,
        } as unknown as PointerEvent);
      }

      // Synthetic touch event with button: 2 is also ignored on capture
      dag.onViewportPointerDownCapture({
        pointerType: "touch",
        pointerId: 99,
        button: 2,
        clientX: 100,
        clientY: 100,
        target: viewport,
        stopPropagation: captureStop,
      } as unknown as PointerEvent);

      expect(dag.panning.value).toBe(false);
      expect(dag.draggingNodeId.value).toBeNull();
      expect(dag.transform.value).toEqual(initialTransform);
      expect(dag.dagLayout.value.nodes[0]!.x).toBe(initialNodePos.x);
      expect(dag.dagLayout.value.nodes[0]!.y).toBe(initialNodePos.y);
      expect(setCapture).not.toHaveBeenCalled();
      expect(captureStop).not.toHaveBeenCalled();
    } finally {
      scope.stop();
    }
  });
});
