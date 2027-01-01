<template>
  <div class="task-dag-shell">
    <div
      ref="viewportRef"
      class="task-dag-viewport"
      :class="{ 'is-panning': panning }"
      role="region"
      :aria-label="t('tasks.dagAria')"
      @pointerdown.capture="onViewportPointerDownCapture"
      @pointermove.capture="onViewportPointerMoveCapture"
      @pointerup.capture="onViewportPointerEndCapture"
      @pointercancel.capture="onViewportPointerEndCapture"
      @pointerdown="onPointerDown"
      @pointermove="onPointerMove"
      @pointerup="endPan"
      @pointercancel="endPan"
      @wheel.prevent="onWheel"
      @contextmenu="handleCanvasContextMenu($event)"
    >
      <div
        v-if="hasRenderableDag"
        class="task-dag-stage"
        :style="{
          width: `${dagLayout.width}px`,
          height: `${dagLayout.height}px`,
          transform: stageTransform,
        }"
      >
        <section
          v-for="group in dagLayout.groups"
          :key="group.id"
          class="task-dag-group"
          :data-group-id="group.id"
          :data-status="group.task.status"
          :class="groupClasses(group)"
          :style="{
            left: `${group.x}px`,
            top: `${group.y}px`,
            width: `${group.width}px`,
            height: `${group.height}px`,
          }"
          :aria-label="groupAriaLabel(group)"
        >
          <button
            type="button"
            class="task-dag-group-header"
            :class="groupHeaderClasses(group)"
            :style="{ height: `${group.headerHeight}px` }"
            :aria-current="group.id === selectedTaskId ? 'true' : undefined"
            :title="group.task.title"
            @click="onGroupClick(group.id)"
            @pointerdown="onGroupPointerDown($event)"
            @contextmenu.stop="handleTaskContextMenu(group.task, $event)"
            @keydown="handleTaskContextMenuKeydown(group.task, $event)"
            @pointerenter="focusedNodeId = group.id"
            @pointerleave="clearFocus(group.id)"
            @focus="focusedNodeId = group.id"
            @blur="clearFocus(group.id)"
          >
            <span class="task-dag-seq">T{{ group.task.seq }}</span>
            <span class="task-dag-group-title">{{ group.task.title }}</span>
            <span class="task-dag-status" :data-status="group.task.status">
              {{ t(`tasks.states.${group.task.status}`) }}
            </span>
            <span class="task-dag-group-owner">
              {{
                group.task.assigneeMemberId
                  ? memberName(group.task.assigneeMemberId)
                  : t("tasks.unassigned")
              }}
            </span>
          </button>
        </section>

        <div
          v-if="dagLayout.isolatedSectionY !== null"
          class="task-dag-section-divider"
          :style="{
            left: `${dagLayout.bounds.minX + 32}px`,
            top: `${dagLayout.isolatedSectionY}px`,
            width: `${Math.max(0, dagLayout.bounds.width - 64)}px`,
          }"
        >
          <span>{{ t("tasks.dagIndependent") }}</span>
        </div>

        <svg
          class="task-dag-edges"
          :width="dagLayout.width"
          :height="dagLayout.height"
          :viewBox="`0 0 ${dagLayout.width} ${dagLayout.height}`"
          aria-hidden="true"
        >
          <defs>
            <marker
              v-for="kind in DAG_MARKER_KINDS"
              :id="markerId(kind)"
              :key="kind"
              viewBox="0 0 10 10"
              refX="9"
              refY="5"
              markerWidth="7"
              markerHeight="7"
              orient="auto-start-reverse"
            >
              <path d="M 1 1.5 L 9 5 L 1 8.5 z" :class="`dag-marker dag-marker-${kind}`" />
            </marker>
          </defs>
          <path
            v-for="edge in dagLayout.edges"
            :key="edge.id"
            :d="edge.path"
            class="task-dag-edge"
            :class="edgeClasses(edge)"
            :marker-end="`url(#${edgeMarkerId(edge)})`"
          />
        </svg>

        <button
          v-for="node in dagLayout.nodes"
          :key="node.id"
          type="button"
          class="task-dag-node"
          :data-task-id="node.id"
          :data-status="node.task.status"
          :class="nodeClasses(node)"
          :style="{
            left: `${node.x}px`,
            top: `${node.y}px`,
            width: `${node.width}px`,
            height: `${node.height}px`,
          }"
          :aria-current="node.id === selectedTaskId ? 'true' : undefined"
          :aria-label="nodeAriaLabel(node)"
          :title="node.task.title"
          @click="onNodeClick(node.id)"
          @pointerdown="onNodePointerDownWithIsolation(node, $event)"
          @contextmenu.stop="handleTaskContextMenu(node.task, $event)"
          @keydown="handleTaskContextMenuKeydown(node.task, $event)"
          @pointermove.stop="onNodePointerMove"
          @pointerup.stop="endNodeDrag"
          @pointercancel.stop="endNodeDrag"
          @pointerenter="focusedNodeId = node.id"
          @pointerleave="clearFocus(node.id)"
          @focus="focusedNodeId = node.id"
          @blur="clearFocus(node.id)"
        >
          <div class="task-dag-node-header">
            <span class="task-dag-seq">T{{ node.task.seq }}</span>
            <span
              v-if="showParentBadge(node)"
              class="task-dag-parent"
              :title="parentLabel(node.task.parentTaskId!)"
            >
              {{ parentLabel(node.task.parentTaskId!) }}
            </span>
            <span class="task-dag-status" :data-status="node.task.status">
              {{ t(`tasks.states.${node.task.status}`) }}
            </span>
          </div>
          <div class="task-dag-title">{{ node.task.title }}</div>
          <div class="task-dag-footer">
            <span class="task-dag-owner">
              {{
                node.task.assigneeMemberId
                  ? memberName(node.task.assigneeMemberId)
                  : t("tasks.unassigned")
              }}
            </span>
          </div>
        </button>
      </div>

      <div v-if="statusNotice" class="task-dag-banner" role="status">
        {{ statusNotice }}
      </div>

      <div v-if="hasRenderableDag" class="task-dag-controls">
        <button
          type="button"
          class="icon-button task-dag-control-button"
          :aria-label="t('tasks.dagZoomOut')"
          :title="t('tasks.dagZoomOut')"
          :disabled="transform.scale <= DAG_MIN_SCALE + 0.001"
          @click="zoomBy(1 / 1.2)"
        >
          <AppIcon name="minus" />
        </button>
        <span class="task-dag-zoom-label">{{ zoomPercent }}%</span>
        <button
          type="button"
          class="icon-button task-dag-control-button"
          :aria-label="t('tasks.dagZoomIn')"
          :title="t('tasks.dagZoomIn')"
          :disabled="transform.scale >= DAG_MAX_SCALE - 0.001"
          @click="zoomBy(1.2)"
        >
          <AppIcon name="plus" />
        </button>
        <span class="task-dag-control-divider" aria-hidden="true" />
        <button
          type="button"
          class="icon-button task-dag-control-button"
          :aria-label="t('tasks.dagFitView')"
          :title="t('tasks.dagFitView')"
          @click="fitView"
        >
          <AppIcon name="fit-view" />
        </button>
        <button
          v-if="!readonly"
          type="button"
          class="icon-button task-dag-control-button"
          :aria-label="t('tasks.dagResetLayout')"
          :title="t('tasks.dagResetLayout')"
          :disabled="!hasCustomPositions"
          @click="resetLayout"
        >
          <AppIcon name="refresh" />
        </button>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
  import { computed, ref, useId } from "vue";
  import { useI18n } from "vue-i18n";

  import AppIcon from "@/components/AppIcon.vue";
  import { useMemberDisplayName } from "@/domains/room/memberDisplayName";
  import {
    buildTaskContextMenuItems,
    buildTaskDagCanvasContextMenuItems,
    copyTaskId,
    resolveTaskActionText,
  } from "@/domains/room/taskActions";
  import {
    DAG_MAX_SCALE,
    DAG_MIN_SCALE,
    type TaskDagEdge,
    type TaskDagGroup,
    type TaskDagNode,
  } from "@/domains/room/taskDag";
  import { useTaskDagViewport } from "@/domains/room/useTaskDagViewport";
  import { openContextMenuFromEvent, openContextMenuFromKeyboard } from "@/services/contextMenu";
  import type { Member } from "@/services/roomApi";
  import type { Task, TaskStatus } from "@/services/taskApi";
  import { useToastsStore } from "@/stores/toasts";

  const DAG_MARKER_KINDS = [
    "satisfied",
    "pending",
    "highlight-satisfied",
    "highlight-pending",
    "active",
    "highlight-active",
    "dim",
  ] as const;

  const props = defineProps<{
    readonly?: boolean;
    saving?: boolean;
    tasks: Task[];
    selectedTaskId?: string;
    members: Member[];
    statusFilter: TaskStatus | "all";
  }>();

  const emit = defineEmits<{
    select: [taskId: string];
    create: [];
    addSubtask: [parentId: string];
    edit: [task: Task];
    delete: [task: Task];
    updateStatus: [taskId: string, status: TaskStatus];
    openSourceMessage: [seq: number];
  }>();

  const { t } = useI18n();
  const toasts = useToastsStore();
  const displayMemberName = useMemberDisplayName();
  const markerScope = useId();
  const focusedNodeId = ref<string | null>(null);

  const byId = computed(() => new Map(props.tasks.map((task) => [task.id, task])));
  const {
    viewportRef,
    transform,
    panning,
    draggingNodeId,
    dagLayout,
    hasRenderableDag,
    hasCustomPositions,
    stageTransform,
    zoomPercent,
    fitView,
    resetLayout,
    zoomBy,
    onWheel,
    onPointerDown,
    onPointerMove,
    endPan,
    onViewportPointerDownCapture,
    onViewportPointerMoveCapture,
    onViewportPointerEndCapture,
    onNodePointerDown,
    onNodePointerMove,
    endNodeDrag,
    onNodeClick,
    onGroupClick,
  } = useTaskDagViewport({
    tasks: computed(() => props.tasks),
    byId,
    readonly: computed(() => Boolean(props.readonly)),
    onSelect: (taskId) => emit("select", taskId),
  });

  const memberNames = computed(
    () => new Map(props.members.map((member) => [member.id, displayMemberName(member, member.id)])),
  );
  const nodeGroupId = computed(() => {
    const map = new Map<string, string>();
    for (const group of dagLayout.value.groups) {
      for (const nodeId of group.nodeIds) {
        map.set(nodeId, group.id);
      }
    }
    return map;
  });

  const filterActive = computed(() => props.statusFilter !== "all");
  const matchedIds = computed(
    () =>
      new Set(
        props.tasks
          .filter((task) => props.statusFilter === "all" || task.status === props.statusFilter)
          .map((task) => task.id),
      ),
  );

  const reverseDeps = computed(() => {
    const reverse = new Map<string, string[]>();
    const index = byId.value;
    for (const task of props.tasks) {
      for (const depId of task.dependsOnTaskIds) {
        if (depId === task.id || !index.has(depId)) {
          continue;
        }
        const list = reverse.get(depId);
        if (list) {
          list.push(task.id);
        } else {
          reverse.set(depId, [task.id]);
        }
      }
    }
    return reverse;
  });

  const activeFocus = computed(() => {
    const id = focusedNodeId.value;
    const index = byId.value;
    if (!id || !index.has(id)) {
      return null;
    }
    const ancestors = new Set<string>();
    const pendingUp = [...(index.get(id)?.dependsOnTaskIds ?? [])];
    while (pendingUp.length) {
      const current = pendingUp.pop()!;
      if (current === id || ancestors.has(current) || !index.has(current)) {
        continue;
      }
      ancestors.add(current);
      for (const depId of index.get(current)!.dependsOnTaskIds) {
        pendingUp.push(depId);
      }
    }
    const descendants = new Set<string>();
    const reverse = reverseDeps.value;
    const pendingDown = [...(reverse.get(id) ?? [])];
    while (pendingDown.length) {
      const current = pendingDown.pop()!;
      if (current === id || descendants.has(current) || !index.has(current)) {
        continue;
      }
      descendants.add(current);
      for (const nextId of reverse.get(current) ?? []) {
        pendingDown.push(nextId);
      }
    }
    const upSet = new Set<string>([id, ...ancestors]);
    const downSet = new Set<string>([id, ...descendants]);
    return { id, ancestors, descendants, upSet, downSet };
  });

  const statusNotice = computed(() => {
    if (!props.tasks.length) {
      return "";
    }
    if (filterActive.value && matchedIds.value.size === 0) {
      return t("tasks.noMatches");
    }
    if (!dagLayout.value.hasDependencies) {
      return t("tasks.dagNoDependencies");
    }
    return "";
  });

  function markerId(kind: string): string {
    return `${markerScope}-dag-arrow-${kind}`;
  }

  function memberName(id: string): string {
    return memberNames.value.get(id) ?? id;
  }

  function parentLabel(id: string): string {
    return t("tasks.belongsTo", { seq: byId.value.get(id)?.seq ?? id });
  }

  function showParentBadge(node: TaskDagNode): boolean {
    const parentId = node.task.parentTaskId;
    if (!parentId || !byId.value.has(parentId)) {
      return false;
    }
    return nodeGroupId.value.get(node.id) !== parentId;
  }

  function taskAriaSummary(task: Task): string {
    return `T${task.seq} · ${task.title} · ${t(`tasks.states.${task.status}`)}`;
  }

  function groupAriaLabel(group: TaskDagGroup): string {
    return taskAriaSummary(group.task);
  }

  function nodeAriaLabel(node: TaskDagNode): string {
    const base = taskAriaSummary(node.task);
    if (
      node.pendingDependencies &&
      node.task.status !== "done" &&
      node.task.status !== "cancelled"
    ) {
      return `${base} · ${t("tasks.pendingDependencies")}`;
    }
    return base;
  }

  function isEdgeHighlighted(edge: TaskDagEdge): boolean {
    const focus = activeFocus.value;
    if (!focus) {
      return false;
    }
    return (
      (focus.upSet.has(edge.from) && focus.upSet.has(edge.to)) ||
      (focus.downSet.has(edge.from) && focus.downSet.has(edge.to))
    );
  }

  function isEdgeDimmed(edge: TaskDagEdge): boolean {
    if (activeFocus.value) {
      return !isEdgeHighlighted(edge);
    }
    if (filterActive.value) {
      return !matchedIds.value.has(edge.from) && !matchedIds.value.has(edge.to);
    }
    return false;
  }

  function edgeClasses(edge: TaskDagEdge): Record<string, boolean> {
    const highlighted = isEdgeHighlighted(edge);
    const dimmed = isEdgeDimmed(edge);
    return {
      "is-satisfied": edge.satisfied,
      "is-pending": !edge.satisfied,
      "is-active": edge.active,
      "is-highlighted": highlighted,
      "is-dimmed": dimmed,
    };
  }

  function edgeMarkerId(edge: TaskDagEdge): string {
    if (isEdgeHighlighted(edge)) {
      if (edge.active) {
        return markerId("highlight-active");
      }
      return markerId(edge.satisfied ? "highlight-satisfied" : "highlight-pending");
    }
    if (isEdgeDimmed(edge)) {
      return markerId("dim");
    }
    if (edge.active) {
      return markerId("active");
    }
    return markerId(edge.satisfied ? "satisfied" : "pending");
  }

  function isIdInFocusChain(id: string): boolean {
    const focus = activeFocus.value;
    if (!focus) {
      return false;
    }
    return id === focus.id || focus.ancestors.has(id) || focus.descendants.has(id);
  }

  function groupClasses(group: TaskDagGroup): Record<string, boolean> {
    const focus = activeFocus.value;
    const anyMemberInChain = focus
      ? isIdInFocusChain(group.id) || group.nodeIds.some((id) => isIdInFocusChain(id))
      : false;
    const anyMemberMatches =
      matchedIds.value.has(group.id) || group.nodeIds.some((id) => matchedIds.value.has(id));
    const filterDimmed = filterActive.value && !anyMemberMatches;
    const dimmed = focus ? !anyMemberInChain : filterDimmed;
    return {
      "is-selected": group.id === props.selectedTaskId,
      "is-dimmed": dimmed,
      "is-filter-miss": filterActive.value && !matchedIds.value.has(group.id),
    };
  }

  function groupHeaderClasses(group: TaskDagGroup): Record<string, boolean> {
    const focus = activeFocus.value;
    const inChain = focus ? isIdInFocusChain(group.id) : false;
    const filterDimmed = filterActive.value && !matchedIds.value.has(group.id);
    const dimmed = focus
      ? !inChain && !group.nodeIds.some((id) => isIdInFocusChain(id))
      : filterDimmed;
    return {
      "is-dimmed": dimmed,
      "is-filter-miss": filterDimmed,
    };
  }

  function nodeClasses(node: TaskDagNode): Record<string, boolean> {
    const focus = activeFocus.value;
    const inChain = isIdInFocusChain(node.id);
    const filterDimmed = filterActive.value && !matchedIds.value.has(node.id);
    const dimmed = focus ? !inChain : filterDimmed;
    return {
      "is-active": node.id === props.selectedTaskId,
      "is-dragging": node.id === draggingNodeId.value,
      "is-lineage": Boolean(focus && inChain && node.id !== focus.id),
      "is-dimmed": dimmed,
      "is-filter-miss": filterDimmed,
    };
  }

  function clearFocus(id: string): void {
    if (focusedNodeId.value === id) {
      focusedNodeId.value = null;
    }
  }

  function normalizeEventTargetElement(target: EventTarget | null): Element | null {
    if (typeof Element !== "undefined" && target instanceof Element) {
      return target;
    }
    if (typeof Node !== "undefined" && target instanceof Node) {
      return target.parentElement;
    }
    return null;
  }

  function onGroupPointerDown(event: PointerEvent): void {
    if (event.button === 0) {
      event.stopPropagation();
    }
  }

  function onNodePointerDownWithIsolation(node: TaskDagNode, event: PointerEvent): void {
    if (event.button === 0) {
      event.stopPropagation();
    }
    onNodePointerDown(node, event);
  }

  function buildDagTaskContextMenuOptions(task: Task) {
    return {
      ariaLabel: t("tasks.manage", { seq: task.seq }),
      items: buildTaskContextMenuItems({
        task,
        readonly: Boolean(props.readonly),
        saving: Boolean(props.saving),
        translate: t,
        onViewDetails: () => emit("select", task.id),
        onUpdateStatus: (status) => emit("updateStatus", task.id, status),
        onAddSubtask: () => emit("addSubtask", task.id),
        onEdit: () => emit("edit", task),
        onOpenSourceMessage: (seq) => emit("openSourceMessage", seq),
        onCopyId: () =>
          copyTaskId(task, (seq) => {
            toasts.success({ key: "tasks.idCopied", params: { seq } });
          }),
        onDelete: () => emit("delete", task),
      }),
    };
  }

  function handleTaskContextMenu(task: Task, event: MouseEvent): void {
    // Do not select the node or group on right-click; only "View details" changes selection.
    openContextMenuFromEvent(event, buildDagTaskContextMenuOptions(task));
  }

  function handleTaskContextMenuKeydown(task: Task, event: KeyboardEvent): void {
    openContextMenuFromKeyboard(event, buildDagTaskContextMenuOptions(task));
  }

  function handleCanvasContextMenu(event: MouseEvent): void {
    const target = normalizeEventTargetElement(event.target);
    if (target?.closest(".task-dag-node, .task-dag-group-header, .task-dag-controls")) {
      return;
    }
    openContextMenuFromEvent(event, {
      ariaLabel: resolveTaskActionText(t, "tasks.dagCanvasActions"),
      targetEl: null,
      items: buildTaskDagCanvasContextMenuItems({
        readonly: Boolean(props.readonly),
        saving: Boolean(props.saving),
        hasRenderableDag: hasRenderableDag.value,
        hasCustomPositions: hasCustomPositions.value,
        canZoomIn: transform.value.scale < DAG_MAX_SCALE - 0.001,
        canZoomOut: transform.value.scale > DAG_MIN_SCALE + 0.001,
        translate: t,
        onCreate: () => emit("create"),
        onFitView: () => fitView(),
        onResetLayout: () => resetLayout(),
        onZoomIn: () => zoomBy(1.2),
        onZoomOut: () => zoomBy(1 / 1.2),
      }),
    });
  }
</script>

<style scoped>
  .task-dag-shell {
    position: relative;
    display: flex;
    flex: 1 1 0;
    min-height: 0;
    min-width: 0;
  }

  .task-dag-viewport {
    position: relative;
    flex: 1 1 0;
    min-height: 0;
    min-width: 0;
    overflow: hidden;
    user-select: none;
    touch-action: none;
    cursor: grab;
    background-color: hsl(var(--background) / 0.55);
    background-image: radial-gradient(hsl(var(--border) / 0.85) 1px, transparent 1px);
    background-size: 20px 20px;
  }

  .task-dag-viewport.is-panning {
    cursor: grabbing;
  }

  .task-dag-stage {
    position: absolute;
    top: 0;
    left: 0;
    transform-origin: 0 0;
    will-change: transform;
  }

  .task-dag-edges {
    position: absolute;
    inset: 0;
    overflow: visible;
    pointer-events: none;
  }

  .task-dag-edge {
    fill: none;
    stroke-width: 1.5;
    stroke-linecap: round;
    stroke-linejoin: round;
    transition:
      opacity 140ms ease,
      stroke 140ms ease,
      stroke-width 140ms ease;
  }

  .task-dag-edge.is-satisfied {
    stroke: hsl(var(--success) / 0.62);
  }

  .task-dag-edge.is-pending {
    stroke: hsl(var(--warning) / 0.72);
  }

  .task-dag-edge.is-active {
    stroke: hsl(var(--primary) / 0.82);
    stroke-width: 1.75;
    stroke-dasharray: 6 5;
    animation: task-dag-flow 0.9s linear infinite;
  }

  .task-dag-edge.is-highlighted {
    stroke-width: 2.25;
    opacity: 1;
  }

  .task-dag-edge.is-highlighted.is-satisfied {
    stroke: hsl(var(--success));
  }

  .task-dag-edge.is-highlighted.is-pending {
    stroke: hsl(var(--warning));
  }

  .task-dag-edge.is-highlighted.is-active {
    stroke: hsl(var(--primary));
  }

  .task-dag-edge.is-dimmed {
    stroke: hsl(var(--muted-foreground) / 0.35);
    opacity: 0.3;
  }

  .dag-marker-satisfied {
    fill: hsl(var(--success) / 0.72);
  }

  .dag-marker-pending {
    fill: hsl(var(--warning) / 0.8);
  }

  .dag-marker-active {
    fill: hsl(var(--primary) / 0.85);
  }

  .dag-marker-highlight-satisfied {
    fill: hsl(var(--success));
  }

  .dag-marker-highlight-pending {
    fill: hsl(var(--warning));
  }

  .dag-marker-highlight-active {
    fill: hsl(var(--primary));
  }

  .dag-marker-dim {
    fill: hsl(var(--muted-foreground) / 0.35);
  }

  @keyframes task-dag-flow {
    from {
      stroke-dashoffset: 11;
    }
    to {
      stroke-dashoffset: 0;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .task-dag-edge.is-active {
      animation: none;
    }
  }

  .task-dag-group {
    --dag-group-border: hsl(var(--muted-foreground) / 0.4);
    --dag-group-border-strong: hsl(var(--muted-foreground) / 0.72);
    position: absolute;
    border: 1px solid var(--dag-group-border);
    border-radius: var(--radius-lg);
    overflow: hidden;
    background: color-mix(in srgb, hsl(var(--muted)) 58%, hsl(var(--card) / 0.6));
    pointer-events: none;
    transition:
      opacity 140ms ease,
      border-color 140ms ease,
      box-shadow 140ms ease,
      background-color 140ms ease;
  }

  .task-dag-group[data-status="in_progress"] {
    --dag-group-border: hsl(var(--primary) / 0.55);
    --dag-group-border-strong: hsl(var(--primary) / 0.88);
  }

  .task-dag-group[data-status="blocked"] {
    --dag-group-border: hsl(var(--warning) / 0.6);
    --dag-group-border-strong: hsl(var(--warning) / 0.9);
  }

  .task-dag-group[data-status="done"] {
    --dag-group-border: hsl(var(--success) / 0.52);
    --dag-group-border-strong: hsl(var(--success) / 0.85);
  }

  .task-dag-group[data-status="cancelled"] {
    --dag-group-border: hsl(var(--muted-foreground) / 0.26);
    --dag-group-border-strong: hsl(var(--muted-foreground) / 0.5);
  }

  .task-dag-group:has(> .task-dag-group-header:hover) {
    border-color: var(--dag-group-border-strong);
  }

  .task-dag-group.is-selected {
    border-color: var(--dag-group-border-strong);
    box-shadow: 0 0 0 1px var(--dag-group-border-strong);
    background: color-mix(in srgb, hsl(var(--primary)) 7%, hsl(var(--muted) / 0.55));
  }

  .task-dag-group.is-dimmed {
    opacity: 0.35;
  }

  .task-dag-group.is-filter-miss {
    border-style: dashed;
  }

  .task-dag-group-header {
    pointer-events: auto;
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    padding: 0 14px;
    border: 0;
    border-bottom: 1px solid color-mix(in srgb, var(--dag-group-border) 75%, transparent);
    border-radius: var(--radius-lg) var(--radius-lg) 0 0;
    background: hsl(var(--card) / 0.78);
    color: hsl(var(--foreground));
    text-align: start;
    cursor: pointer;
    overflow: hidden;
    transition:
      opacity 140ms ease,
      border-color 140ms ease,
      background-color 140ms ease;
  }

  .task-dag-group-header:hover {
    background: hsl(var(--card) / 0.96);
  }

  .task-dag-group-header:focus-visible {
    outline: 1.5px solid hsl(var(--primary));
    outline-offset: -1.5px;
  }

  .task-dag-group.is-selected .task-dag-group-header {
    background: var(--selection-background);
    border-bottom-color: var(--dag-group-border);
  }

  .task-dag-group-header.is-dimmed {
    opacity: 0.45;
  }

  .task-dag-group-title {
    flex: 1 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: 600;
    font-size: var(--font-size-body);
    color: hsl(var(--foreground));
  }

  .task-dag-group[data-status="cancelled"] .task-dag-group-title {
    color: hsl(var(--muted-foreground));
    text-decoration: line-through;
  }

  .task-dag-group-header .task-dag-status {
    margin-inline-start: 0;
    font-size: var(--font-size-caption);
  }

  .task-dag-group-owner {
    flex: 0 1 auto;
    max-width: 110px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-caption);
    color: hsl(var(--muted-foreground));
  }

  .task-dag-section-divider {
    position: absolute;
    display: flex;
    align-items: center;
    gap: 10px;
    transform: translateY(-50%);
    pointer-events: none;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }

  .task-dag-section-divider::after {
    content: "";
    flex: 1;
    border-top: 1px dashed hsl(var(--border));
  }

  .task-dag-node {
    --dag-node-border: hsl(var(--muted-foreground) / 0.45);
    --dag-node-border-strong: hsl(var(--muted-foreground) / 0.78);
    position: absolute;
    display: flex;
    flex-direction: column;
    align-items: stretch;
    gap: 6px;
    padding: 9px 11px;
    border: 1px solid var(--dag-node-border);
    border-radius: 8px;
    background: hsl(var(--card));
    color: hsl(var(--card-foreground));
    text-align: start;
    cursor: grab;
    overflow: hidden;
    transition:
      opacity 140ms ease,
      border-color 140ms ease,
      box-shadow 140ms ease,
      background-color 140ms ease;
  }

  .task-dag-node[data-status="in_progress"] {
    --dag-node-border: hsl(var(--primary) / 0.62);
    --dag-node-border-strong: hsl(var(--primary));
  }

  .task-dag-node[data-status="blocked"] {
    --dag-node-border: hsl(var(--warning) / 0.68);
    --dag-node-border-strong: hsl(var(--warning));
  }

  .task-dag-node[data-status="done"] {
    --dag-node-border: hsl(var(--success) / 0.58);
    --dag-node-border-strong: hsl(var(--success));
  }

  .task-dag-node[data-status="cancelled"] {
    --dag-node-border: hsl(var(--muted-foreground) / 0.28);
    --dag-node-border-strong: hsl(var(--muted-foreground) / 0.55);
  }

  .task-dag-node.is-dragging {
    z-index: 3;
    cursor: grabbing;
  }

  .task-dag-node:hover {
    border-color: var(--dag-node-border-strong);
  }

  .task-dag-node:focus-visible {
    border-color: var(--dag-node-border-strong);
    outline: 1.5px solid hsl(var(--primary));
    outline-offset: -1.5px;
  }

  .task-dag-node.is-active {
    border-color: var(--dag-node-border-strong);
    box-shadow: 0 0 0 1px var(--dag-node-border-strong);
    background: var(--selection-background);
  }

  .task-dag-node.is-lineage {
    border-color: var(--dag-node-border-strong);
  }

  .task-dag-node.is-filter-miss {
    border-style: dashed;
  }

  .task-dag-node.is-dimmed {
    opacity: 0.3;
  }

  .task-dag-node-header,
  .task-dag-footer {
    display: flex;
    flex: none;
    align-items: center;
    gap: 6px;
    min-width: 0;
    height: 18px;
    font-size: var(--font-size-caption);
    line-height: 18px;
  }

  .task-dag-footer {
    margin-top: auto;
  }

  .task-dag-seq {
    flex: none;
    color: hsl(var(--muted-foreground));
    font-family: ui-monospace, monospace;
    font-weight: 400;
  }

  .task-dag-parent {
    flex: 0 1 auto;
    min-width: 0;
    padding: 0 5px;
    border-radius: 4px;
    background: hsl(var(--muted));
    color: hsl(var(--muted-foreground));
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .task-dag-status {
    flex: none;
    margin-inline-start: auto;
    font-weight: 500;
    color: hsl(var(--muted-foreground));
    white-space: nowrap;
  }

  .task-dag-status[data-status="in_progress"] {
    color: hsl(var(--primary));
  }

  .task-dag-status[data-status="blocked"] {
    color: hsl(var(--warning));
  }

  .task-dag-status[data-status="done"] {
    color: hsl(var(--success));
  }

  .task-dag-status[data-status="cancelled"] {
    color: hsl(var(--muted-foreground) / 0.75);
  }

  .task-dag-title {
    flex: 0 0 auto;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    text-overflow: ellipsis;
    max-height: 40px;
    font-size: var(--font-size-body);
    line-height: 20px;
    color: hsl(var(--foreground));
    overflow-wrap: anywhere;
  }

  .task-dag-node[data-status="cancelled"] .task-dag-title {
    color: hsl(var(--muted-foreground));
    text-decoration: line-through;
  }

  .task-dag-owner {
    flex: 1;
    min-width: 0;
    color: hsl(var(--muted-foreground));
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .task-dag-banner {
    position: absolute;
    top: 10px;
    inset-inline-start: 12px;
    z-index: 2;
    padding: 4px 10px;
    border: 1px solid hsl(var(--border));
    border-radius: 6px;
    background: hsl(var(--card) / 0.92);
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    pointer-events: none;
  }

  .task-dag-controls {
    position: absolute;
    right: 12px;
    bottom: 12px;
    z-index: 2;
    display: inline-flex;
    align-items: center;
    gap: 2px;
    padding: 3px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-md);
    background: hsl(var(--card) / 0.92);
    backdrop-filter: blur(6px);
    box-shadow: var(--shadow-sm);
  }

  .task-dag-control-button {
    width: 26px;
    height: 26px;
    border-radius: var(--radius-sm);
  }

  .task-dag-control-button svg {
    width: 14px;
    height: 14px;
  }

  .task-dag-zoom-label {
    min-width: 40px;
    text-align: center;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-variant-numeric: tabular-nums;
  }

  .task-dag-control-divider {
    width: 1px;
    height: 16px;
    margin-inline: 2px;
    background: hsl(var(--border));
  }
</style>
