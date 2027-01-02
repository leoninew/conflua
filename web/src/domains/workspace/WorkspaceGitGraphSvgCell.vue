<template>
  <svg
    class="ws-git-svg-cell"
    :width="svgWidth"
    :height="geometry.rowHeight"
    :viewBox="`0 0 ${svgWidth} ${geometry.rowHeight}`"
    aria-hidden="true"
    shape-rendering="geometricPrecision"
  >
    <path
      v-for="rail in row.passThroughRails"
      :key="`rail-${rail.lane}-${rail.colorIndex}`"
      :d="buildGitGraphPassThroughPath(rail, geometry)"
      :stroke="laneStroke(rail.colorIndex)"
      :stroke-width="geometry.strokeWidth"
      stroke-linecap="butt"
      fill="none"
    />

    <path
      v-for="curve in row.incomingCurves"
      :key="`in-${curve.fromLane}-${curve.toLane}-${curve.colorIndex}`"
      :d="buildGitGraphIncomingPath(curve, geometry)"
      :stroke="laneStroke(curve.colorIndex)"
      :stroke-width="geometry.strokeWidth"
      stroke-linecap="butt"
      fill="none"
    />

    <path
      v-for="edge in row.outgoingEdges"
      :key="`out-${edge.parentIndex}-${edge.fromLane}-${edge.toLane}`"
      :class="{ 'ws-git-edge-dashed': edge.dashed }"
      :d="buildGitGraphOutgoingPath(edge, geometry)"
      :stroke="laneStroke(edge.colorIndex)"
      :stroke-width="geometry.strokeWidth"
      :stroke-dasharray="edge.dashed ? '3 2' : undefined"
      stroke-linecap="butt"
      fill="none"
    />

    <g v-if="row.isStash" class="ws-git-node-stash">
      <rect
        :x="nodeX - 4.8"
        :y="nodeY - 4.8"
        width="9.6"
        height="9.6"
        rx="2"
        fill="var(--ws-git-node-bg, hsl(var(--card)))"
        :stroke="nodeColor"
        stroke-width="1.8"
      />
      <rect :x="nodeX - 2" :y="nodeY - 2" width="4" height="4" rx="0.8" :fill="nodeColor" />
    </g>

    <circle
      v-else-if="row.isUncommitted"
      class="ws-git-node-uncommitted"
      :cx="nodeX"
      :cy="nodeY"
      :r="geometry.headNodeRadius"
      fill="var(--ws-git-node-bg, hsl(var(--card)))"
      :stroke="nodeColor"
      stroke-width="1.8"
      stroke-dasharray="2.4 1.8"
    />

    <template v-else-if="row.isMerge && row.isHead">
      <circle
        class="ws-git-node-merge-head"
        :cx="nodeX"
        :cy="nodeY"
        :r="geometry.mergeNodeRadius + 1.5"
        fill="var(--ws-git-node-bg, hsl(var(--card)))"
        :stroke="nodeColor"
        stroke-width="1.8"
      />
      <circle
        :cx="nodeX"
        :cy="nodeY"
        :r="geometry.mergeNodeRadius - 1.5"
        fill="var(--ws-git-node-bg, hsl(var(--card)))"
        :stroke="nodeColor"
        stroke-width="1.8"
      />
    </template>

    <template v-else-if="row.isMerge">
      <circle
        class="ws-git-node-merge"
        :cx="nodeX"
        :cy="nodeY"
        :r="geometry.mergeNodeRadius"
        fill="var(--ws-git-node-bg, hsl(var(--card)))"
        :stroke="nodeColor"
        stroke-width="1.8"
      />
      <circle :cx="nodeX" :cy="nodeY" :r="2.1" :fill="nodeColor" />
    </template>

    <circle
      v-else-if="row.isHead"
      class="ws-git-node-head"
      :cx="nodeX"
      :cy="nodeY"
      :r="geometry.headNodeRadius"
      fill="var(--ws-git-node-bg, hsl(var(--card)))"
      :stroke="nodeColor"
      stroke-width="2.2"
    />

    <circle
      v-else-if="row.isRoot"
      class="ws-git-node-root"
      :cx="nodeX"
      :cy="nodeY"
      :r="geometry.nodeRadius"
      :fill="nodeColor"
      stroke="var(--ws-git-node-bg, hsl(var(--card)))"
      stroke-width="1"
    />

    <circle
      v-else
      class="ws-git-node"
      :cx="nodeX"
      :cy="nodeY"
      :r="geometry.nodeRadius"
      :fill="nodeColor"
    />
  </svg>
</template>

<script setup lang="ts">
  import { computed } from "vue";

  import {
    GIT_GRAPH_DEFAULT_GEOMETRY,
    GIT_GRAPH_PALETTE_SIZE,
    buildGitGraphIncomingPath,
    buildGitGraphOutgoingPath,
    buildGitGraphPassThroughPath,
    gitGraphLaneCenterX,
    gitGraphNodeCenterY,
    gitGraphRowSvgWidth,
    type GitGraphGeometry,
    type GitGraphRowLayout,
  } from "./gitGraphLayout";

  const FALLBACK_COLORS = [
    "#2563eb",
    "#0d9488",
    "#d97706",
    "#9333ea",
    "#e11d48",
    "#16a34a",
    "#ea580c",
    "#0284c7",
    "#c026d3",
    "#4f46e5",
  ] as const;

  const props = defineProps<{
    row: GitGraphRowLayout;
    maxLanes: number;
    geometry?: Readonly<GitGraphGeometry>;
  }>();

  const geometry = computed<Readonly<GitGraphGeometry>>(
    () => props.geometry ?? GIT_GRAPH_DEFAULT_GEOMETRY,
  );

  const svgWidth = computed(() =>
    gitGraphRowSvgWidth(Math.max(props.maxLanes, props.row.laneCount, 1), geometry.value),
  );

  const nodeX = computed(() => gitGraphLaneCenterX(props.row.lane, geometry.value));
  const nodeY = computed(() => gitGraphNodeCenterY(geometry.value));
  const nodeColor = computed(() => laneStroke(props.row.colorIndex));

  function laneStroke(colorIndex: number): string {
    const slot =
      ((colorIndex % GIT_GRAPH_PALETTE_SIZE) + GIT_GRAPH_PALETTE_SIZE) % GIT_GRAPH_PALETTE_SIZE;
    return `var(--ws-git-lane-${slot}, ${FALLBACK_COLORS[slot]})`;
  }
</script>

<style scoped>
  .ws-git-svg-cell {
    display: block;
    overflow: visible;
    flex-shrink: 0;
  }
</style>
