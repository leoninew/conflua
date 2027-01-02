import { describe, expect, it } from "vitest";

import {
  GIT_GRAPH_DEFAULT_GEOMETRY,
  GIT_GRAPH_PALETTE_SIZE,
  GIT_GRAPH_STASH_PREFIX,
  GIT_GRAPH_UNCOMMITTED_SHA,
  appendGitGraphLayout,
  buildGitGraphIncomingPath,
  buildGitGraphOutgoingPath,
  buildGitGraphPassThroughPath,
  buildStashGraphRowLayout,
  buildUncommittedGraphRowLayout,
  collectIncomingRailsForRow,
  computeGitGraphLayout,
  createGitGraphLayoutState,
  gitGraphLaneCenterX,
  gitGraphNodeCenterY,
  gitGraphRowSvgWidth,
} from "@/domains/workspace/gitGraphLayout";
import type {
  GitGraphLayoutCommitInput,
  GitGraphRowLayout,
} from "@/domains/workspace/gitGraphLayout";

function assertRowSeamContinuity(rows: readonly GitGraphRowLayout[]): void {
  for (let index = 0; index < rows.length - 1; index += 1) {
    const row = rows[index]!;
    const nextRow = rows[index + 1]!;

    const exitLanes = new Set<number>();
    for (const rail of row.passThroughRails) {
      exitLanes.add(rail.lane);
    }
    for (const edge of row.outgoingEdges) {
      exitLanes.add(edge.toLane);
    }

    const enterLanes = new Set<number>();
    for (const rail of nextRow.passThroughRails) {
      enterLanes.add(rail.lane);
    }
    for (const curve of nextRow.incomingCurves) {
      enterLanes.add(curve.fromLane);
    }

    expect(enterLanes).toEqual(exitLanes);
  }
}

describe("gitGraphLayout", () => {
  it("exposes at least 8 palette slots and handles empty input", () => {
    expect(GIT_GRAPH_PALETTE_SIZE).toBeGreaterThanOrEqual(8);

    const full = computeGitGraphLayout([]);
    expect(full).toEqual({ rows: [], maxLanes: 0 });

    const state = createGitGraphLayoutState();
    expect(appendGitGraphLayout(state, [])).toEqual({ rows: [], maxLanes: 0 });
  });

  it("lays out linear history with HEAD marker and root commit in lane 0", () => {
    const commits: GitGraphLayoutCommitInput[] = [
      { sha: "c3", parents: ["c2"], isHead: true },
      { sha: "c2", parents: ["c1"] },
      { sha: "c1", parents: [] },
    ];

    const result = computeGitGraphLayout(commits);
    expect(result.maxLanes).toBe(1);
    expect(result.rows.map((r) => [r.sha, r.rowIndex, r.lane, r.colorIndex])).toEqual([
      ["c3", 0, 0, 0],
      ["c2", 1, 0, 0],
      ["c1", 2, 0, 0],
    ]);
    expect(result.rows[0]!.isHead).toBe(true);
    expect(result.rows[0]!.isMerge).toBe(false);
    expect(result.rows[0]!.isRoot).toBe(false);
    expect(result.rows[0]!.incomingCurves).toEqual([]);
    expect(result.rows[0]!.outgoingEdges).toEqual([
      {
        parentSha: "c2",
        parentIndex: 0,
        fromLane: 0,
        toLane: 0,
        colorIndex: 0,
        kind: "first-parent",
      },
    ]);
    expect(result.rows[2]!.isRoot).toBe(true);
    expect(result.rows[2]!.outgoingEdges).toEqual([]);
    assertRowSeamContinuity(result.rows);
  });

  it("computes branch fork and merge curves with continuous seams and distinct colors", () => {
    const commits: GitGraphLayoutCommitInput[] = [
      { sha: "m1", parents: ["a2", "b1"], isHead: true },
      { sha: "a2", parents: ["a1"] },
      { sha: "b1", parents: ["a1"] },
      { sha: "a1", parents: [] },
    ];

    const result = computeGitGraphLayout(commits);
    expect(result.maxLanes).toBe(2);

    const [m1, a2, b1, a1] = result.rows;
    expect(m1!.isMerge).toBe(true);
    expect(m1!.isHead).toBe(true);
    expect(m1!.lane).toBe(0);
    expect(m1!.outgoingEdges).toHaveLength(2);
    expect(m1!.outgoingEdges[0]).toMatchObject({
      parentSha: "a2",
      fromLane: 0,
      toLane: 0,
      kind: "first-parent",
      colorIndex: m1!.colorIndex,
    });
    expect(m1!.outgoingEdges[1]).toMatchObject({
      parentSha: "b1",
      fromLane: 0,
      toLane: 1,
      kind: "merge-parent",
    });
    expect(m1!.outgoingEdges[1]!.colorIndex).not.toBe(m1!.colorIndex);

    expect(a2!.lane).toBe(0);
    expect(a2!.passThroughRails).toEqual([
      { lane: 1, colorIndex: m1!.outgoingEdges[1]!.colorIndex },
    ]);
    expect(a2!.outgoingEdges[0]).toMatchObject({ parentSha: "a1", fromLane: 0, toLane: 0 });

    expect(b1!.lane).toBe(1);
    expect(b1!.passThroughRails).toEqual([{ lane: 0, colorIndex: m1!.colorIndex }]);
    expect(b1!.outgoingEdges).toEqual([
      {
        parentSha: "a1",
        parentIndex: 0,
        fromLane: 1,
        toLane: 0,
        colorIndex: b1!.colorIndex,
        kind: "first-parent",
      },
    ]);

    expect(a1!.isRoot).toBe(true);
    expect(a1!.lane).toBe(0);
    assertRowSeamContinuity(result.rows);

    // Streaming order where the merged side branch appears before the first parent also stays continuous
    const reverseOrder = computeGitGraphLayout([
      { sha: "m1", parents: ["a2", "b1"], isHead: true },
      { sha: "b1", parents: ["a1"] },
      { sha: "a2", parents: ["a1"] },
      { sha: "a1", parents: [] },
    ]);
    expect(reverseOrder.rows[1]!.outgoingEdges[0]).toMatchObject({
      parentSha: "a1",
      fromLane: 1,
      toLane: 1,
    });
    expect(reverseOrder.rows[2]!.outgoingEdges[0]).toMatchObject({
      parentSha: "a1",
      fromLane: 0,
      toLane: 1,
    });
    assertRowSeamContinuity(reverseOrder.rows);
  });

  it("handles octopus merges (3+ parents) and deduplicates repeated parent SHAs", () => {
    const commits: GitGraphLayoutCommitInput[] = [
      { sha: "oct", parents: ["p1", "p2", "p3", "p2"] },
      { sha: "p3", parents: ["base"] },
      { sha: "p2", parents: ["base"] },
      { sha: "p1", parents: ["base"] },
      { sha: "base", parents: [] },
    ];

    const result = computeGitGraphLayout(commits);
    const oct = result.rows[0]!;
    expect(oct.isMerge).toBe(true);
    expect(oct.laneCount).toBe(3);
    expect(oct.outgoingEdges.map((e) => [e.parentSha, e.toLane, e.kind])).toEqual([
      ["p1", 0, "first-parent"],
      ["p2", 1, "merge-parent"],
      ["p3", 2, "merge-parent"],
    ]);
    const colorSet = new Set(oct.outgoingEdges.map((e) => e.colorIndex));
    expect(colorSet.size).toBe(3);
    expect(result.maxLanes).toBe(3);
    assertRowSeamContinuity(result.rows);
  });

  it("handles disjoint orphan root histories and wraps palette cleanly under high lane count", () => {
    const orphanCommits: GitGraphLayoutCommitInput[] = [
      { sha: "main-2", parents: ["main-1"] },
      { sha: "gh-2", parents: ["gh-1"] },
      { sha: "main-1", parents: [] },
      { sha: "gh-1", parents: [] },
    ];
    const orphanResult = computeGitGraphLayout(orphanCommits);
    expect(orphanResult.rows.map((r) => [r.sha, r.lane, r.isRoot])).toEqual([
      ["main-2", 0, false],
      ["gh-2", 1, false],
      ["main-1", 0, true],
      ["gh-1", 1, true],
    ]);
    expect(orphanResult.rows[0]!.colorIndex).not.toBe(orphanResult.rows[1]!.colorIndex);
    assertRowSeamContinuity(orphanResult.rows);

    const manyTips: GitGraphLayoutCommitInput[] = Array.from(
      { length: GIT_GRAPH_PALETTE_SIZE + 3 },
      (_, idx) => ({ sha: `tip-${idx}`, parents: [`root-${idx}`] }),
    );
    const wide = computeGitGraphLayout(manyTips);
    expect(wide.maxLanes).toBe(GIT_GRAPH_PALETTE_SIZE + 3);
    for (const row of wide.rows) {
      expect(row.colorIndex).toBeGreaterThanOrEqual(0);
      expect(row.colorIndex).toBeLessThan(GIT_GRAPH_PALETTE_SIZE);
    }
  });

  it("produces identical layout across multi-page incremental appends without mutating prior rows", () => {
    const dag: GitGraphLayoutCommitInput[] = [
      { sha: "head", parents: ["feat-2", "main-3"], isHead: true },
      { sha: "side-tip", parents: ["main-2"] },
      { sha: "feat-2", parents: ["feat-1", "extra-1"] },
      { sha: "extra-1", parents: ["main-1"] },
      { sha: "feat-1", parents: ["main-2"] },
      { sha: "orphan-2", parents: ["orphan-1"] },
      { sha: "main-3", parents: ["main-2"] },
      { sha: "main-2", parents: ["main-1"] },
      { sha: "main-1", parents: [] },
      { sha: "orphan-1", parents: [] },
    ];

    const full = computeGitGraphLayout(dag);
    assertRowSeamContinuity(full.rows);

    for (const chunkSizes of [
      [3, 3, 4],
      [2, 5, 3],
      [1, 1, 1, 1, 1, 1, 1, 1, 1, 1],
    ]) {
      const state = createGitGraphLayoutState();
      const incrementalRows: GitGraphRowLayout[] = [];
      const snapshots: string[] = [];
      let cursor = 0;

      for (const size of chunkSizes) {
        const chunk = dag.slice(cursor, cursor + size);
        cursor += size;
        const page = appendGitGraphLayout(state, chunk);
        for (const row of page.rows) {
          incrementalRows.push(row);
          snapshots.push(JSON.stringify(row));
        }
        // Previously rendered rows remain byte-for-byte unchanged after each append
        for (let i = 0; i < snapshots.length; i += 1) {
          expect(JSON.stringify(incrementalRows[i])).toBe(snapshots[i]);
        }
      }

      expect(incrementalRows).toEqual(full.rows);
      expect(state.maxLanes).toBe(full.maxLanes);
    }
  });

  it("generates accurate SVG coordinates, straight rails, and cubic Bezier paths", () => {
    expect(gitGraphLaneCenterX(0)).toBe(GIT_GRAPH_DEFAULT_GEOMETRY.paddingX);
    expect(gitGraphLaneCenterX(2)).toBe(
      GIT_GRAPH_DEFAULT_GEOMETRY.paddingX + 2 * GIT_GRAPH_DEFAULT_GEOMETRY.laneWidth,
    );
    expect(gitGraphNodeCenterY()).toBe(GIT_GRAPH_DEFAULT_GEOMETRY.rowHeight / 2);
    expect(gitGraphRowSvgWidth(1)).toBe(GIT_GRAPH_DEFAULT_GEOMETRY.paddingX * 2);
    expect(gitGraphRowSvgWidth(3)).toBe(
      GIT_GRAPH_DEFAULT_GEOMETRY.paddingX * 2 + 2 * GIT_GRAPH_DEFAULT_GEOMETRY.laneWidth,
    );

    const railPath = buildGitGraphPassThroughPath({ lane: 1, colorIndex: 0 });
    expect(railPath).toBe(`M 28 0 L 28 ${GIT_GRAPH_DEFAULT_GEOMETRY.rowHeight}`);

    expect(buildGitGraphIncomingPath({ fromLane: 0, toLane: 0, colorIndex: 0 })).toBe(
      "M 12 0 L 12 14",
    );
    expect(buildGitGraphIncomingPath({ fromLane: 2, toLane: 0, colorIndex: 1 })).toBe(
      "M 44 0 C 44 7, 12 7, 12 14",
    );

    expect(buildGitGraphOutgoingPath({ fromLane: 0, toLane: 0 })).toBe("M 12 14 L 12 28");
    expect(buildGitGraphOutgoingPath({ fromLane: 0, toLane: 2 })).toBe(
      "M 12 14 C 12 21, 44 21, 44 28",
    );
  });

  it("builds top uncommitted changes virtual row with dashed edge aligned to HEAD lane", () => {
    const graph = computeGitGraphLayout([
      { sha: "head-sha", parents: ["parent-sha"], isHead: true },
      { sha: "parent-sha", parents: [] },
    ]);
    const headRow = graph.rows[0]!;

    const uncommitted = buildUncommittedGraphRowLayout(
      headRow.lane,
      headRow.colorIndex,
      graph.maxLanes,
    );
    expect(uncommitted).toEqual({
      sha: GIT_GRAPH_UNCOMMITTED_SHA,
      rowIndex: -1,
      lane: 0,
      colorIndex: 0,
      isHead: false,
      isMerge: false,
      isRoot: false,
      isUncommitted: true,
      laneCount: 1,
      maxLanes: 1,
      passThroughRails: [],
      incomingCurves: [],
      outgoingEdges: [
        {
          parentSha: "HEAD",
          parentIndex: 0,
          fromLane: 0,
          toLane: 0,
          colorIndex: 0,
          kind: "first-parent",
          dashed: true,
        },
      ],
    });
    expect(buildGitGraphOutgoingPath(uncommitted.outgoingEdges[0]!)).toBe("M 12 14 L 12 28");
    expect(headRow.isUncommitted).toBeUndefined();
    expect(headRow.outgoingEdges[0]?.dashed).toBeUndefined();

    // Multi-branch view where HEAD sits on a non-zero lane with custom headSha
    const sideHeadRow = buildUncommittedGraphRowLayout(2, 4, 5, { headSha: "abc12345" });
    expect(sideHeadRow.lane).toBe(2);
    expect(sideHeadRow.colorIndex).toBe(4);
    expect(sideHeadRow.laneCount).toBe(3);
    expect(sideHeadRow.maxLanes).toBe(5);
    expect(sideHeadRow.outgoingEdges).toEqual([
      {
        parentSha: "abc12345",
        parentIndex: 0,
        fromLane: 2,
        toLane: 2,
        colorIndex: 4,
        kind: "first-parent",
        dashed: true,
      },
    ]);

    // Unborn repository (no HEAD commit yet) renders uncommitted node as root without outgoing edge
    const unborn = buildUncommittedGraphRowLayout(0, 0, 1, { hasHead: false });
    expect(unborn.isUncommitted).toBe(true);
    expect(unborn.isRoot).toBe(true);
    expect(unborn.outgoingEdges).toEqual([]);

    // Sanitizes invalid negative lane / color / maxLanes inputs safely
    const sanitized = buildUncommittedGraphRowLayout(-3, -1, 0);
    expect(sanitized.lane).toBe(0);
    expect(sanitized.colorIndex).toBe(GIT_GRAPH_PALETTE_SIZE - 1);
    expect(sanitized.laneCount).toBe(1);
    expect(sanitized.maxLanes).toBe(1);
  });

  it("builds stash virtual rows preserving pass-through rails and curving dashed edges into parent lanes", () => {
    const graph = computeGitGraphLayout([
      { sha: "m1", parents: ["a2", "b1"], isHead: true },
      { sha: "a2", parents: ["a1"] },
      { sha: "b1", parents: ["a1"] },
      { sha: "a1", parents: [] },
    ]);
    const [m1, a2, b1] = graph.rows;
    expect(m1!.isStash).toBeUndefined();
    expect(a2!.isStash).toBeUndefined();

    // Case 1: Stash placed directly above a top commit (no passing rails occupy parentLane)
    const topStash = buildStashGraphRowLayout(m1!.lane, m1!.colorIndex, graph.maxLanes, {
      sha: `${GIT_GRAPH_STASH_PREFIX}0`,
      parentSha: m1!.sha,
      passThroughRails: collectIncomingRailsForRow(m1!),
    });
    expect(topStash).toEqual({
      sha: "__stash__0",
      rowIndex: -1,
      lane: 0,
      colorIndex: m1!.colorIndex,
      isHead: false,
      isMerge: false,
      isRoot: false,
      isStash: true,
      laneCount: 1,
      maxLanes: 2,
      passThroughRails: [],
      incomingCurves: [],
      outgoingEdges: [
        {
          parentSha: "m1",
          parentIndex: 0,
          fromLane: 0,
          toLane: 0,
          colorIndex: m1!.colorIndex,
          kind: "first-parent",
          dashed: true,
        },
      ],
    });

    // Case 2: Stash placed directly above b1 where lane 0 passes through and lane 1 enters b1
    const incomingToB1 = collectIncomingRailsForRow(b1!);
    expect(incomingToB1).toEqual([
      { lane: 0, colorIndex: m1!.colorIndex },
      { lane: 1, colorIndex: b1!.colorIndex },
    ]);
    const midStash = buildStashGraphRowLayout(b1!.lane, b1!.colorIndex, graph.maxLanes, {
      sha: `${GIT_GRAPH_STASH_PREFIX}1`,
      parentSha: b1!.sha,
      passThroughRails: incomingToB1,
    });
    // Both lane 0 and lane 1 are occupied by incoming rails to b1, so stash takes lane 2 and curves to lane 1
    expect(midStash.isStash).toBe(true);
    expect(midStash.lane).toBe(2);
    expect(midStash.laneCount).toBe(3);
    expect(midStash.maxLanes).toBe(3);
    expect(midStash.passThroughRails).toEqual(incomingToB1);
    expect(midStash.outgoingEdges).toEqual([
      {
        parentSha: "b1",
        parentIndex: 0,
        fromLane: 2,
        toLane: 1,
        colorIndex: b1!.colorIndex,
        kind: "first-parent",
        dashed: true,
      },
    ]);
    expect(buildGitGraphOutgoingPath(midStash.outgoingEdges[0]!)).toBe(
      "M 44 14 C 44 21, 28 21, 28 28",
    );

    // Case 3: Passing rail only on lane 0 while parent sits on lane 1 -> stash takes parentLane=1 without breaking lane 0
    const sideStash = buildStashGraphRowLayout(1, 3, 2, {
      parentSha: "b1",
      passThroughRails: [{ lane: 0, colorIndex: 0 }],
    });
    expect(sideStash.lane).toBe(1);
    expect(sideStash.passThroughRails).toEqual([{ lane: 0, colorIndex: 0 }]);
    expect(sideStash.outgoingEdges[0]).toMatchObject({
      fromLane: 1,
      toLane: 1,
      dashed: true,
    });
    assertRowSeamContinuity([
      {
        ...sideStash,
        incomingCurves: [],
      },
      {
        ...b1!,
        passThroughRails: [{ lane: 0, colorIndex: 0 }],
        incomingCurves: [{ fromLane: 1, toLane: 1, colorIndex: 3 }],
      },
    ]);
  });
});
