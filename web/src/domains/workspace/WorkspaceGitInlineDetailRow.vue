<template>
  <tr class="ws-gg-inline-detail-row" :data-testid="rowTestId">
    <td
      class="ws-gg-inline-graph-cell"
      :style="{ width: `${graphColumnWidth}px`, minWidth: `${graphColumnWidth}px` }"
    >
      <svg
        v-if="continuationRails.length > 0"
        class="ws-gg-inline-graph-svg"
        :width="svgWidth"
        height="100%"
        aria-hidden="true"
        shape-rendering="geometricPrecision"
        :data-testid="railTestId"
      >
        <line
          v-for="rail in continuationRails"
          :key="`rail-${rail.lane}-${rail.colorIndex}`"
          :x1="rail.x"
          y1="0"
          :x2="rail.x"
          y2="100%"
          :stroke="rail.stroke"
          :stroke-width="GIT_GRAPH_DEFAULT_GEOMETRY.strokeWidth"
          :stroke-dasharray="rail.dashed ? '3 2' : undefined"
          stroke-linecap="butt"
        />
      </svg>
    </td>
    <td colspan="4" class="ws-gg-inline-detail-cell">
      <div
        class="ws-gg-inline-shell"
        :class="{ 'is-narrow': narrow }"
        :style="{ height: `${heightPx}px` }"
      >
        <slot />
        <div
          class="ws-gg-inline-resizer"
          role="separator"
          aria-orientation="horizontal"
          :aria-label="resizerAriaLabel"
          :data-testid="resizerTestId"
          @mousedown.prevent="emit('resize-start', $event)"
          @dblclick="emit('resize-reset')"
        />
      </div>
    </td>
  </tr>
</template>

<script setup lang="ts">
  import { computed } from "vue";

  import {
    GIT_GRAPH_DEFAULT_GEOMETRY,
    GIT_GRAPH_PALETTE_SIZE,
    gitGraphLaneCenterX,
    gitGraphRowSvgWidth,
    type GitGraphRowLayout,
  } from "./gitGraphLayout";

  const LANE_FALLBACK_COLORS = [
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

  function laneStroke(colorIndex: number): string {
    const slot =
      ((colorIndex % GIT_GRAPH_PALETTE_SIZE) + GIT_GRAPH_PALETTE_SIZE) % GIT_GRAPH_PALETTE_SIZE;
    return `var(--ws-git-lane-${slot}, ${LANE_FALLBACK_COLORS[slot]})`;
  }

  const props = withDefaults(
    defineProps<{
      rowLayout?: GitGraphRowLayout | null;
      maxLanes: number;
      graphColumnWidth: number;
      heightPx: number;
      narrow?: boolean;
      rowTestId?: string;
      railTestId?: string;
      resizerTestId?: string;
      resizerAriaLabel?: string;
    }>(),
    {
      rowLayout: null,
      narrow: false,
      rowTestId: undefined,
      railTestId: "ws-gg-inline-rail",
      resizerTestId: "ws-gg-inline-resizer",
      resizerAriaLabel: "",
    },
  );

  const emit = defineEmits<{
    (e: "resize-start", event: MouseEvent): void;
    (e: "resize-reset"): void;
  }>();

  const svgWidth = computed(() =>
    gitGraphRowSvgWidth(
      Math.max(props.maxLanes, props.rowLayout?.laneCount ?? 1, 1),
      GIT_GRAPH_DEFAULT_GEOMETRY,
    ),
  );

  const continuationRails = computed(() => {
    const row = props.rowLayout;
    if (!row) {
      return [];
    }
    const byLane = new Map<
      number,
      { lane: number; colorIndex: number; x: number; stroke: string; dashed: boolean }
    >();
    for (const rail of row.passThroughRails) {
      byLane.set(rail.lane, {
        lane: rail.lane,
        colorIndex: rail.colorIndex,
        x: gitGraphLaneCenterX(rail.lane, GIT_GRAPH_DEFAULT_GEOMETRY),
        stroke: laneStroke(rail.colorIndex),
        dashed: false,
      });
    }
    for (const edge of row.outgoingEdges) {
      if (!byLane.has(edge.toLane)) {
        byLane.set(edge.toLane, {
          lane: edge.toLane,
          colorIndex: edge.colorIndex,
          x: gitGraphLaneCenterX(edge.toLane, GIT_GRAPH_DEFAULT_GEOMETRY),
          stroke: laneStroke(edge.colorIndex),
          dashed: Boolean(edge.dashed),
        });
      }
    }
    return Array.from(byLane.values()).sort((a, b) => a.lane - b.lane);
  });
</script>

<style scoped>
  .ws-gg-inline-detail-row {
    background: hsl(var(--muted) / 0.22);
  }

  .ws-gg-inline-graph-cell {
    position: relative;
    padding: 0 4px;
    vertical-align: top;
    overflow: visible;
    background: hsl(var(--muted) / 0.22);
    box-shadow:
      inset 0 1px 0 hsl(var(--border) / 0.75),
      inset 0 -1px 0 hsl(var(--border));
  }

  .ws-gg-inline-graph-svg {
    position: absolute;
    top: 0;
    left: 4px;
    height: 100%;
    display: block;
    overflow: visible;
    pointer-events: none;
  }

  .ws-gg-inline-detail-cell {
    padding: 0;
    vertical-align: top;
    white-space: normal;
  }

  .ws-gg-inline-shell {
    position: relative;
    display: flex;
    flex-direction: column;
    min-height: 140px;
    border-top: 1px solid hsl(var(--border) / 0.75);
    border-bottom: 1px solid hsl(var(--border));
    background: transparent;
    overflow: hidden;
  }

  .ws-gg-inline-resizer {
    flex-shrink: 0;
    height: 4px;
    cursor: ns-resize;
    background: transparent;
    transition: background-color 120ms ease;
  }

  .ws-gg-inline-resizer:hover {
    background: hsl(var(--primary) / 0.45);
  }
</style>
