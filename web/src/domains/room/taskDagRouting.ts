import type { Point } from "@dagrejs/dagre";

import {
  CORNER_RADIUS,
  EDGE_CLEARANCE,
  RANK_SEP,
  round,
  type Box,
} from "@/domains/room/taskDagTypes";
import type { Task } from "@/services/taskApi";

export function hasPendingDependencies(
  task: Pick<Task, "dependsOnTaskIds">,
  tasksById: ReadonlyMap<string, Task>,
): boolean {
  return task.dependsOnTaskIds.some((id) => {
    const prerequisite = tasksById.get(id);
    return prerequisite !== undefined && prerequisite.status !== "done";
  });
}

function simplifyOrthogonalPoints(points: readonly Point[]): Point[] {
  const deduped: Point[] = [];
  for (const point of points) {
    const prev = deduped.at(-1);
    if (!prev || Math.abs(prev.x - point.x) > 0.25 || Math.abs(prev.y - point.y) > 0.25) {
      deduped.push({ x: round(point.x), y: round(point.y) });
    }
  }
  if (deduped.length <= 2) {
    return deduped;
  }

  const simplified: Point[] = [deduped[0]];
  for (let index = 1; index < deduped.length - 1; index++) {
    const prev = simplified[simplified.length - 1];
    const current = deduped[index];
    const next = deduped[index + 1];
    const sameX = Math.abs(prev.x - current.x) < 0.25 && Math.abs(current.x - next.x) < 0.25;
    const sameY = Math.abs(prev.y - current.y) < 0.25 && Math.abs(current.y - next.y) < 0.25;
    if (!sameX && !sameY) {
      simplified.push(current);
    }
  }
  simplified.push(deduped[deduped.length - 1]);
  return simplified;
}

export function buildEdgePath(points: readonly Point[], radius = CORNER_RADIUS): string {
  const clean = simplifyOrthogonalPoints(points);
  if (clean.length < 2) {
    return "";
  }
  const segments: string[] = [`M ${round(clean[0].x)} ${round(clean[0].y)}`];
  for (let index = 1; index < clean.length - 1; index++) {
    const prev = clean[index - 1];
    const current = clean[index];
    const next = clean[index + 1];
    const dxIn = current.x - prev.x;
    const dyIn = current.y - prev.y;
    const dxOut = next.x - current.x;
    const dyOut = next.y - current.y;
    const lenIn = Math.hypot(dxIn, dyIn);
    const lenOut = Math.hypot(dxOut, dyOut);
    const r = Math.min(radius, lenIn / 2, lenOut / 2);
    if (r < 0.5) {
      segments.push(`L ${round(current.x)} ${round(current.y)}`);
      continue;
    }
    const startX = current.x - (dxIn / lenIn) * r;
    const startY = current.y - (dyIn / lenIn) * r;
    const endX = current.x + (dxOut / lenOut) * r;
    const endY = current.y + (dyOut / lenOut) * r;
    segments.push(
      `L ${round(startX)} ${round(startY)} Q ${round(current.x)} ${round(current.y)}, ${round(endX)} ${round(endY)}`,
    );
  }
  const last = clean[clean.length - 1];
  segments.push(`L ${round(last.x)} ${round(last.y)}`);
  return segments.join(" ");
}

function isHorizontalSegmentClear(
  x1: number,
  x2: number,
  y: number,
  obstacles: readonly Box[],
  margin = EDGE_CLEARANCE,
): boolean {
  const minX = Math.min(x1, x2);
  const maxX = Math.max(x1, x2);
  return obstacles.every(
    (box) =>
      maxX <= box.x - margin ||
      minX >= box.x + box.width + margin ||
      y <= box.y - margin ||
      y >= box.y + box.height + margin,
  );
}

function isVerticalSegmentClear(
  x: number,
  y1: number,
  y2: number,
  obstacles: readonly Box[],
  margin = EDGE_CLEARANCE,
): boolean {
  const minY = Math.min(y1, y2);
  const maxY = Math.max(y1, y2);
  return obstacles.every(
    (box) =>
      x <= box.x - margin ||
      x >= box.x + box.width + margin ||
      maxY <= box.y - margin ||
      minY >= box.y + box.height + margin,
  );
}

function collectCandidateLaneYs(
  startY: number,
  endY: number,
  obstacles: readonly Box[],
  dagrePoints: readonly Point[],
): number[] {
  const candidates: number[] = [startY, endY];
  const interior = dagrePoints.slice(1, -1);
  if (interior.length) {
    candidates.push(round(interior.reduce((sum, point) => sum + point.y, 0) / interior.length));
  }
  if (obstacles.length) {
    const clearance = EDGE_CLEARANCE + 6;
    const sorted = [...obstacles].sort((left, right) => left.y - right.y);
    let maxBottom = Number.NEGATIVE_INFINITY;
    for (const box of sorted) {
      const bottom = box.y + box.height;
      candidates.push(round(box.y - clearance));
      candidates.push(round(bottom + clearance));
      if (bottom > maxBottom) {
        maxBottom = bottom;
      }
    }
    for (let index = 0; index < sorted.length - 1; index++) {
      const upperBottom = sorted[index].y + sorted[index].height;
      const lowerTop = sorted[index + 1].y;
      if (lowerTop - upperBottom >= EDGE_CLEARANCE * 2) {
        candidates.push(round((upperBottom + lowerTop) / 2));
      }
    }
    candidates.push(round(sorted[0].y - clearance), round(maxBottom + clearance));
  }
  const unique: number[] = [];
  const seenBuckets = new Set<number>();
  for (const y of candidates) {
    const bucket = Math.round(y * 2);
    if (!seenBuckets.has(bucket)) {
      seenBuckets.add(bucket);
      unique.push(y);
    }
  }
  return unique;
}

function pickClearVerticalX(
  preferredX: number,
  minX: number,
  maxX: number,
  y1: number,
  y2: number,
  obstacles: readonly Box[],
): number {
  const candidates: number[] = [preferredX];
  const clampedMin = Math.min(minX, maxX);
  const clampedMax = Math.max(minX, maxX);
  for (const box of obstacles) {
    const leftX = round(box.x - EDGE_CLEARANCE - 4);
    const rightX = round(box.x + box.width + EDGE_CLEARANCE + 4);
    if (leftX >= clampedMin && leftX <= clampedMax) {
      candidates.push(leftX);
    }
    if (rightX >= clampedMin && rightX <= clampedMax) {
      candidates.push(rightX);
    }
  }
  candidates.push(round(clampedMin), round(clampedMax));
  const seenX = new Set<number>();
  for (const x of candidates) {
    const bucket = Math.round(x * 2);
    if (seenX.has(bucket)) {
      continue;
    }
    seenX.add(bucket);
    if (isVerticalSegmentClear(x, y1, y2, obstacles)) {
      return x;
    }
  }
  return preferredX;
}

export function routeOrthogonalEdge(
  fromBox: Box,
  toBox: Box,
  allBoxes: readonly Box[],
  dagrePoints: readonly Point[],
): Point[] {
  const start: Point = {
    x: round(fromBox.x + fromBox.width),
    y: round(fromBox.y + fromBox.height / 2),
  };
  const end: Point = {
    x: round(toBox.x),
    y: round(toBox.y + toBox.height / 2),
  };
  const thirdParty = allBoxes.filter((box) => box.id !== fromBox.id && box.id !== toBox.id);

  if (end.x <= start.x + 2) {
    const stub = 22;
    const exitX = round(start.x + stub);
    const enterX = round(end.x - stub);
    const candidates = collectCandidateLaneYs(
      round((start.y + end.y) / 2),
      round(Math.min(fromBox.y, toBox.y) - EDGE_CLEARANCE - 8),
      allBoxes,
      [],
    );
    let bestY = candidates[0];
    let bestScore = Number.POSITIVE_INFINITY;
    for (const y of candidates) {
      const horizClear = isHorizontalSegmentClear(enterX, exitX, y, allBoxes);
      const exitClear = isVerticalSegmentClear(exitX, start.y, y, thirdParty);
      const enterClear = isVerticalSegmentClear(enterX, end.y, y, thirdParty);
      const penalty = (horizClear ? 0 : 10000) + (exitClear ? 0 : 2000) + (enterClear ? 0 : 2000);
      const score = penalty + Math.abs(y - start.y) + Math.abs(y - end.y);
      if (score < bestScore) {
        bestScore = score;
        bestY = y;
      }
    }
    return simplifyOrthogonalPoints([
      start,
      { x: exitX, y: start.y },
      { x: exitX, y: bestY },
      { x: enterX, y: bestY },
      { x: enterX, y: end.y },
      end,
    ]);
  }

  const blockers = thirdParty.filter((box) => box.x + box.width > start.x + 2 && box.x < end.x - 2);

  if (!blockers.length) {
    if (Math.abs(start.y - end.y) < 1) {
      return [start, end];
    }
    const midX = round((start.x + end.x) / 2);
    return simplifyOrthogonalPoints([start, { x: midX, y: start.y }, { x: midX, y: end.y }, end]);
  }

  const stub = Math.min(RANK_SEP / 2, (end.x - start.x) / 4);
  const preferredExitX = round(start.x + stub);
  const preferredEnterX = round(end.x - stub);
  const candidates = collectCandidateLaneYs(start.y, end.y, blockers, dagrePoints);

  let bestPath: Point[] | undefined;
  let bestScore = Number.POSITIVE_INFINITY;

  for (const laneY of candidates) {
    const exitX =
      Math.abs(laneY - start.y) < 0.5
        ? preferredExitX
        : pickClearVerticalX(
            preferredExitX,
            start.x + 12,
            Math.max(start.x + 12, preferredEnterX - 12),
            start.y,
            laneY,
            thirdParty,
          );
    const enterX =
      Math.abs(laneY - end.y) < 0.5
        ? preferredEnterX
        : pickClearVerticalX(
            preferredEnterX,
            Math.min(end.x - 12, exitX + 12),
            end.x - 12,
            laneY,
            end.y,
            thirdParty,
          );
    const horizClear = isHorizontalSegmentClear(exitX, enterX, laneY, blockers);
    const exitClear =
      Math.abs(laneY - start.y) < 0.5 || isVerticalSegmentClear(exitX, start.y, laneY, thirdParty);
    const enterClear =
      Math.abs(laneY - end.y) < 0.5 || isVerticalSegmentClear(enterX, laneY, end.y, thirdParty);
    const penalty = (horizClear ? 0 : 10000) + (exitClear ? 0 : 3000) + (enterClear ? 0 : 3000);
    const jogCount =
      (Math.abs(laneY - start.y) >= 0.5 ? 1 : 0) + (Math.abs(laneY - end.y) >= 0.5 ? 1 : 0);
    const score = penalty + Math.abs(laneY - start.y) + Math.abs(laneY - end.y) + jogCount * 8;
    if (score < bestScore) {
      bestScore = score;
      bestPath = simplifyOrthogonalPoints([
        start,
        { x: exitX, y: start.y },
        { x: exitX, y: laneY },
        { x: enterX, y: laneY },
        { x: enterX, y: end.y },
        end,
      ]);
    }
  }

  return bestPath ?? simplifyOrthogonalPoints([start, end]);
}
