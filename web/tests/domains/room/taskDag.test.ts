import { describe, expect, it } from "vitest";

import {
  buildEdgePath,
  buildTaskDagLayout,
  computeFitTransform,
  DAG_MIN_SCALE,
  hasPendingDependencies,
  loadTaskDagPositions,
  pruneTaskDagPositions,
  saveTaskDagPositions,
  taskDagLineage,
} from "@/domains/room/taskDag";
import type { JSONStorage } from "@/services/storage";
import { taskFixture } from "../../fixtures/task";

describe("taskDag", () => {
  it("returns an empty layout for an empty task list", () => {
    expect(buildTaskDagLayout([])).toEqual({
      nodes: [],
      edges: [],
      width: 0,
      height: 0,
      bounds: { minX: 0, minY: 0, width: 0, height: 0 },
      hasDependencies: false,
      isolatedSectionY: null,
    });
  });

  it("lays out connected dependencies left-to-right and records edge satisfaction", () => {
    const t1 = taskFixture(1, { status: "done" });
    const t2 = taskFixture(2, { status: "in_progress", dependsOnTaskIds: [t1.id] });
    const t3 = taskFixture(3, { status: "todo", dependsOnTaskIds: [t1.id] });
    const t4 = taskFixture(4, { status: "todo", dependsOnTaskIds: [t2.id, t3.id] });

    const result = buildTaskDagLayout([t1, t2, t3, t4]);
    const nodes = new Map(result.nodes.map((node) => [node.id, node]));

    expect(result.hasDependencies).toBe(true);
    expect(result.isolatedSectionY).toBeNull();
    expect(result.nodes).toHaveLength(4);
    expect(result.edges).toHaveLength(4);
    expect(nodes.get(t1.id)!.x).toBeLessThan(nodes.get(t2.id)!.x);
    expect(nodes.get(t2.id)!.x).toBeLessThan(nodes.get(t4.id)!.x);
    expect(nodes.get(t2.id)!.pendingDependencies).toBe(false);
    expect(nodes.get(t4.id)!.pendingDependencies).toBe(true);

    const edgeById = new Map(result.edges.map((edge) => [edge.id, edge]));
    expect(edgeById.get(`${t1.id}->${t2.id}`)?.satisfied).toBe(true);
    expect(edgeById.get(`${t1.id}->${t2.id}`)?.active).toBe(true);
    expect(edgeById.get(`${t2.id}->${t4.id}`)?.satisfied).toBe(false);
    expect(edgeById.get(`${t2.id}->${t4.id}`)?.active).toBe(false);
    expect(edgeById.get(`${t2.id}->${t4.id}`)?.path).toMatch(/^M /);
  });

  it("arranges isolated tasks in a compact grid below connected tasks", () => {
    const t1 = taskFixture(1, { status: "done" });
    const t2 = taskFixture(2, { dependsOnTaskIds: [t1.id] });
    const iso1 = taskFixture(3);
    const iso2 = taskFixture(4);
    const iso3 = taskFixture(5);
    const iso4 = taskFixture(6);
    const iso5 = taskFixture(7);

    const result = buildTaskDagLayout([t1, t2, iso1, iso2, iso3, iso4, iso5]);
    const nodes = new Map(result.nodes.map((node) => [node.id, node]));
    const connectedBottom = Math.max(
      nodes.get(t1.id)!.y + nodes.get(t1.id)!.height,
      nodes.get(t2.id)!.y + nodes.get(t2.id)!.height,
    );

    expect(result.hasDependencies).toBe(true);
    expect(result.isolatedSectionY).not.toBeNull();
    expect(result.isolatedSectionY!).toBeGreaterThan(connectedBottom);
    expect(nodes.get(iso1.id)!.isolated).toBe(true);
    expect(nodes.get(iso1.id)!.y).toBeGreaterThan(result.isolatedSectionY!);
    expect(nodes.get(iso1.id)!.y).toBe(nodes.get(iso4.id)!.y);
    expect(nodes.get(iso5.id)!.y).toBeGreaterThan(nodes.get(iso1.id)!.y);
    expect(nodes.get(iso5.id)!.x).toBe(nodes.get(iso1.id)!.x);
  });

  it("lays out tasks without dependencies cleanly from the top without a section divider", () => {
    const t1 = taskFixture(1);
    const t2 = taskFixture(2, { parentTaskId: t1.id });

    const result = buildTaskDagLayout([t1, t2]);
    expect(result.hasDependencies).toBe(false);
    expect(result.isolatedSectionY).toBeNull();
    expect(result.edges).toHaveLength(0);
    expect(result.nodes.every((node) => node.isolated)).toBe(true);
    expect(result.nodes[0].y).toBe(result.nodes[1].y);
    expect(result.nodes[1].x).toBeGreaterThan(result.nodes[0].x);
  });

  it("computes transitive upstream ancestors and downstream descendants", () => {
    const t1 = taskFixture(1);
    const t2 = taskFixture(2, { dependsOnTaskIds: [t1.id] });
    const t3 = taskFixture(3, { dependsOnTaskIds: [t2.id] });
    const t4 = taskFixture(4, { dependsOnTaskIds: [t3.id] });
    const side = taskFixture(5);

    const lineage = taskDagLineage([t1, t2, t3, t4, side], t3.id);
    expect(lineage.ancestors).toEqual(new Set([t1.id, t2.id]));
    expect(lineage.descendants).toEqual(new Set([t4.id]));
  });

  it("detects pending prerequisites and builds rounded orthogonal SVG paths", () => {
    const done = taskFixture(1, { status: "done" });
    const active = taskFixture(2, { status: "in_progress" });
    const ready = taskFixture(3, { dependsOnTaskIds: [done.id] });
    const waiting = taskFixture(4, { dependsOnTaskIds: [done.id, active.id] });
    const byId = new Map([done, active, ready, waiting].map((task) => [task.id, task]));

    expect(hasPendingDependencies(ready, byId)).toBe(false);
    expect(hasPendingDependencies(waiting, byId)).toBe(true);
    expect(
      buildEdgePath([
        { x: 0, y: 10 },
        { x: 100, y: 10 },
      ]),
    ).toBe("M 0 10 L 100 10");
    expect(
      buildEdgePath([
        { x: 0, y: 0 },
        { x: 50, y: 0 },
        { x: 50, y: 40 },
        { x: 100, y: 40 },
      ]),
    ).toBe("M 0 0 L 40 0 Q 50 0, 50 10 L 50 30 Q 50 40, 60 40 L 100 40");
  });

  it("anchors every edge horizontally from right-center to left-center and clears intermediate nodes", () => {
    const t2 = taskFixture(2, { status: "done" });
    const t3 = taskFixture(3, { status: "done" });
    const t4 = taskFixture(4, { status: "done", dependsOnTaskIds: [t2.id, t3.id] });
    const t5 = taskFixture(5, { status: "done", dependsOnTaskIds: [t2.id] });
    const t6 = taskFixture(6, { status: "done", dependsOnTaskIds: [t2.id, t4.id] });
    const t7 = taskFixture(7, { status: "done", dependsOnTaskIds: [t4.id, t6.id] });

    const result = buildTaskDagLayout([t2, t3, t4, t5, t6, t7]);
    const nodes = new Map(result.nodes.map((node) => [node.id, node]));

    for (const edge of result.edges) {
      const from = nodes.get(edge.from)!;
      const to = nodes.get(edge.to)!;
      const first = edge.points[0];
      const second = edge.points[1];
      const beforeLast = edge.points[edge.points.length - 2];
      const last = edge.points[edge.points.length - 1];

      expect(first).toEqual({ x: from.x + from.width, y: from.y + from.height / 2 });
      expect(last).toEqual({ x: to.x, y: to.y + to.height / 2 });
      expect(second.y).toBe(first.y);
      expect(beforeLast.y).toBe(last.y);
      expect(beforeLast.x).toBeLessThan(last.x);
    }
  });

  it("fits large graphs into the viewport and centers small graphs without upscaling", () => {
    expect(computeFitTransform({ width: 300, height: 150 }, 900, 600)).toEqual({
      x: 300,
      y: 225,
      scale: 1,
    });

    const shrunk = computeFitTransform({ width: 1600, height: 800 }, 800, 600);
    expect(shrunk.scale).toBe(0.5);
    expect(shrunk.x).toBe(0);
    expect(shrunk.y).toBe(100);

    const clamped = computeFitTransform({ width: 10000, height: 2000 }, 500, 500);
    expect(clamped.scale).toBe(DAG_MIN_SCALE);

    const shifted = computeFitTransform(
      { minX: -200, minY: -100, width: 400, height: 200 },
      800,
      600,
    );
    expect(shifted).toEqual({ x: 400, y: 300, scale: 1 });
  });

  it("applies custom dragged node coordinates, reroutes edges, and persists per channel", () => {
    const t1 = taskFixture(1, { status: "done" });
    const t2 = taskFixture(2, { dependsOnTaskIds: [t1.id] });

    const moved = buildTaskDagLayout([t1, t2], {
      [t2.id]: { x: -120, y: 260 },
    });
    const movedNodes = new Map(moved.nodes.map((node) => [node.id, node]));
    expect(movedNodes.get(t2.id)!.x).toBe(-120);
    expect(movedNodes.get(t2.id)!.y).toBe(260);
    expect(moved.bounds.minX).toBeLessThan(-120);
    expect(moved.edges[0].points.at(-1)).toEqual({
      x: -120,
      y: 260 + movedNodes.get(t2.id)!.height / 2,
    });

    const data = new Map<string, string>();
    const storage: JSONStorage = {
      getItem: (key) => data.get(key) ?? null,
      setItem: (key, value) => data.set(key, value),
      removeItem: (key) => data.delete(key),
    };
    saveTaskDagPositions(t1.roomId, t1.channelId, { [t2.id]: { x: -120, y: 260 } }, storage);
    expect(loadTaskDagPositions(t1.roomId, t1.channelId, storage)).toEqual({
      [t2.id]: { x: -120, y: 260 },
    });

    const pruned = pruneTaskDagPositions(
      { [t1.id]: { x: 10, y: 20 }, [t2.id]: { x: -120, y: 260 } },
      new Set([t2.id]),
    );
    expect(pruned).toEqual({ [t2.id]: { x: -120, y: 260 } });

    saveTaskDagPositions(t1.roomId, t1.channelId, {}, storage);
    expect(loadTaskDagPositions(t1.roomId, t1.channelId, storage)).toEqual({});
  });

  it("routes wrap-around and multi-blocker edges around third-party obstacles", () => {
    const from = taskFixture(1, { status: "done" });
    const to = taskFixture(2, { dependsOnTaskIds: [from.id] });
    const obstacle = taskFixture(3);
    const upperObstacle = taskFixture(4);
    const lowerObstacle = taskFixture(5);

    const wrapLayout = buildTaskDagLayout([from, to, obstacle], {
      [from.id]: { x: 420, y: 200 },
      [to.id]: { x: 40, y: 200 },
      [obstacle.id]: { x: 200, y: 80 },
    });
    const wrapEdge = wrapLayout.edges[0];
    const obstacleBox = wrapLayout.nodes.find((node) => node.id === obstacle.id)!;
    const wrapHorizontalY = wrapEdge.points[2].y;
    expect(
      wrapHorizontalY <= obstacleBox.y || wrapHorizontalY >= obstacleBox.y + obstacleBox.height,
    ).toBe(true);

    const corridorLayout = buildTaskDagLayout([from, to, upperObstacle, lowerObstacle], {
      [from.id]: { x: 40, y: 200 },
      [to.id]: { x: 640, y: 200 },
      [upperObstacle.id]: { x: 340, y: 80 },
      [lowerObstacle.id]: { x: 340, y: 240 },
    });
    const corridorEdge = corridorLayout.edges[0];
    const upperBox = corridorLayout.nodes.find((node) => node.id === upperObstacle.id)!;
    const lowerBox = corridorLayout.nodes.find((node) => node.id === lowerObstacle.id)!;
    const laneY = corridorEdge.points[2].y;
    expect(laneY).toBeGreaterThan(upperBox.y + upperBox.height);
    expect(laneY).toBeLessThan(lowerBox.y);
  });

  it("shifts vertical turn segments clear of obstacles and hides crossed section dividers", () => {
    const from = taskFixture(1, { status: "done" });
    const to = taskFixture(2, { dependsOnTaskIds: [from.id] });
    const turnObstacle = taskFixture(3);
    const isolated = taskFixture(4);

    // turnObstacle overlaps preferredEnterX (520 - 34 = 486) between from.y and to.y.
    const turnLayout = buildTaskDagLayout([from, to, turnObstacle], {
      [from.id]: { x: 40, y: 80 },
      [to.id]: { x: 520, y: 280 },
      [turnObstacle.id]: { x: 400, y: 180 },
    });
    const edge = turnLayout.edges[0];
    const obstacleBox = turnLayout.nodes.find((node) => node.id === turnObstacle.id)!;
    for (let index = 0; index < edge.points.length - 1; index++) {
      const a = edge.points[index];
      const b = edge.points[index + 1];
      if (Math.abs(a.x - b.x) < 0.5) {
        const minY = Math.min(a.y, b.y);
        const maxY = Math.max(a.y, b.y);
        const overlapsY = maxY > obstacleBox.y && minY < obstacleBox.y + obstacleBox.height;
        if (overlapsY) {
          expect(a.x <= obstacleBox.x || a.x >= obstacleBox.x + obstacleBox.width).toBe(true);
        }
      }
    }

    const baseline = buildTaskDagLayout([from, to, isolated]);
    expect(baseline.isolatedSectionY).not.toBeNull();
    const crossedDivider = buildTaskDagLayout([from, to, isolated], {
      [isolated.id]: { x: 40, y: baseline.isolatedSectionY! - 40 },
    });
    expect(crossedDivider.isolatedSectionY).toBeNull();
  });

  it("scopes saved node coordinates per channel without cross-channel leakage", () => {
    const data = new Map<string, string>();
    const storage: JSONStorage = {
      getItem: (key) => data.get(key) ?? null,
      setItem: (key, value) => data.set(key, value),
      removeItem: (key) => data.delete(key),
    };

    saveTaskDagPositions("room-1", "ch-a", { "task-1": { x: 10, y: 20 } }, storage);
    saveTaskDagPositions("room-1", "ch-b", { "task-1": { x: 300, y: 40 } }, storage);

    expect(loadTaskDagPositions("room-1", "ch-a", storage)).toEqual({
      "task-1": { x: 10, y: 20 },
    });
    expect(loadTaskDagPositions("room-1", "ch-b", storage)).toEqual({
      "task-1": { x: 300, y: 40 },
    });

    saveTaskDagPositions("room-1", "ch-a", {}, storage);
    expect(loadTaskDagPositions("room-1", "ch-a", storage)).toEqual({});
    expect(loadTaskDagPositions("room-1", "ch-b", storage)).toEqual({
      "task-1": { x: 300, y: 40 },
    });
  });
});
