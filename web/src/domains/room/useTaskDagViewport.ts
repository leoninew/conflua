import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch, type ComputedRef } from "vue";

import {
  buildTaskDagLayout,
  clampDagScale,
  computeFitTransform,
  computePinchTransform,
  loadTaskDagPositions,
  pruneTaskDagPositions,
  saveTaskDagPositions,
  type TaskDagNode,
  type TaskDagPosition,
  type TaskDagPositions,
  type TaskDagTransform,
} from "@/domains/room/taskDag";
import type { Task } from "@/services/taskApi";

export type TaskDagViewportOptions = {
  tasks: ComputedRef<Task[]>;
  byId: ComputedRef<Map<string, Task>>;
  readonly: ComputedRef<boolean>;
  onSelect: (taskId: string) => void;
};

const DRAG_THRESHOLD = 4;
const MIN_PINCH_DISTANCE = 8;

export function useTaskDagViewport(options: TaskDagViewportOptions) {
  const viewportRef = ref<HTMLElement>();
  const viewportSize = ref({ width: 0, height: 0 });
  const transform = ref<TaskDagTransform>({ x: 0, y: 0, scale: 1 });
  const hasFitted = ref(false);
  const panning = ref(false);
  const draggingNodeId = ref<string | null>(null);
  const customPositions = ref<TaskDagPositions>({});

  let activePointerId: number | null = null;
  let panStartX = 0;
  let panStartY = 0;
  let originX = 0;
  let originY = 0;
  let dragPointerId: number | null = null;
  let dragCandidateId: string | null = null;
  let dragStartClientX = 0;
  let dragStartClientY = 0;
  let dragStartNodeX = 0;
  let dragStartNodeY = 0;
  let dragStartPositionsSnapshot: TaskDagPositions | null = null;
  let dragMoved = false;
  let suppressClickId: string | null = null;
  let suppressPinchClick = false;
  let suppressPinchClickTimer: number | undefined;
  const touchPointers = new Map<number, TaskDagPosition>();
  let pinchState: {
    startTransform: TaskDagTransform;
    startMidpoint: TaskDagPosition;
    startDistance: number;
  } | null = null;
  let resizeObserver: ResizeObserver | undefined;

  const storageScope = computed(() => {
    const first = options.tasks.value[0];
    return first ? { roomId: first.roomId, channelId: first.channelId } : null;
  });
  const dagLayout = computed(() => buildTaskDagLayout(options.tasks.value, customPositions.value));
  const hasRenderableDag = computed(
    () => dagLayout.value.groups.length > 0 || dagLayout.value.nodes.length > 0,
  );
  const hasCustomPositions = computed(() =>
    options.tasks.value.some((task) => customPositions.value[task.id] !== undefined),
  );
  const stageTransform = computed(
    () =>
      `translate3d(${transform.value.x}px, ${transform.value.y}px, 0) scale(${transform.value.scale})`,
  );
  const zoomPercent = computed(() => Math.round(transform.value.scale * 100));

  function fitView(): void {
    const { width, height } = viewportSize.value;
    if (!hasRenderableDag.value || width <= 0 || height <= 0) {
      return;
    }
    transform.value = computeFitTransform(dagLayout.value.bounds, width, height);
    hasFitted.value = true;
  }

  function persistPositions(next: TaskDagPositions): void {
    const scope = storageScope.value;
    if (!scope) {
      return;
    }
    const validIds = new Set(options.tasks.value.map((task) => task.id));
    saveTaskDagPositions(scope.roomId, scope.channelId, pruneTaskDagPositions(next, validIds));
  }

  function resetLayout(): void {
    customPositions.value = {};
    const scope = storageScope.value;
    if (scope) {
      saveTaskDagPositions(scope.roomId, scope.channelId, {});
    }
    fitView();
  }

  function markSuppressPinchClick(): void {
    suppressPinchClick = true;
    if (suppressPinchClickTimer !== undefined) {
      window.clearTimeout(suppressPinchClickTimer);
    }
    suppressPinchClickTimer = window.setTimeout(() => {
      suppressPinchClick = false;
      suppressPinchClickTimer = undefined;
    }, 300);
  }

  function onGroupClick(groupId: string): void {
    if (suppressPinchClick) {
      return;
    }
    options.onSelect(groupId);
  }

  function onNodeClick(taskId: string): void {
    if (suppressPinchClick) {
      return;
    }
    if (suppressClickId === taskId) {
      suppressClickId = null;
      return;
    }
    options.onSelect(taskId);
  }

  function onNodePointerDown(node: TaskDagNode, event: PointerEvent): void {
    if (pinchState || touchPointers.size >= 2) {
      return;
    }
    if (options.readonly.value || event.button !== 0) {
      return;
    }
    const target = event.currentTarget;
    if (!(target instanceof HTMLElement)) {
      return;
    }
    dragPointerId = event.pointerId;
    dragCandidateId = node.id;
    dragStartClientX = event.clientX;
    dragStartClientY = event.clientY;
    dragStartNodeX = node.x;
    dragStartNodeY = node.y;
    dragStartPositionsSnapshot = { ...customPositions.value };
    dragMoved = false;
    target.setPointerCapture(event.pointerId);
  }

  function onNodePointerMove(event: PointerEvent): void {
    if (dragPointerId !== event.pointerId || !dragCandidateId) {
      return;
    }
    const dx = event.clientX - dragStartClientX;
    const dy = event.clientY - dragStartClientY;
    if (!dragMoved) {
      if (Math.hypot(dx, dy) <= DRAG_THRESHOLD) {
        return;
      }
      dragMoved = true;
      draggingNodeId.value = dragCandidateId;
    }
    const scale = transform.value.scale || 1;
    customPositions.value = {
      ...customPositions.value,
      [dragCandidateId]: {
        x: Math.round((dragStartNodeX + dx / scale) * 10) / 10,
        y: Math.round((dragStartNodeY + dy / scale) * 10) / 10,
      },
    };
  }

  function clearDragState(): void {
    dragPointerId = null;
    dragCandidateId = null;
    dragStartPositionsSnapshot = null;
    dragMoved = false;
    draggingNodeId.value = null;
  }

  function cancelNodeDragForPinch(): void {
    if (dragPointerId === null) {
      return;
    }
    if (dragMoved && dragStartPositionsSnapshot) {
      customPositions.value = dragStartPositionsSnapshot;
    }
    clearDragState();
  }

  function clearTouchState(): void {
    touchPointers.clear();
    pinchState = null;
    activePointerId = null;
    panning.value = false;
  }

  function getPinchGeometry(): { midpoint: TaskDagPosition; distance: number } | null {
    const viewport = viewportRef.value;
    if (!viewport || touchPointers.size < 2) {
      return null;
    }
    const iterator = touchPointers.values();
    const first = iterator.next().value;
    const second = iterator.next().value;
    if (!first || !second) {
      return null;
    }
    const rect = viewport.getBoundingClientRect();
    return {
      midpoint: {
        x: (first.x + second.x) / 2 - rect.left,
        y: (first.y + second.y) / 2 - rect.top,
      },
      distance: Math.hypot(second.x - first.x, second.y - first.y),
    };
  }

  function startPinch(): void {
    const geometry = getPinchGeometry();
    if (!geometry || geometry.distance < MIN_PINCH_DISTANCE) {
      return;
    }
    pinchState = {
      startTransform: { ...transform.value },
      startMidpoint: geometry.midpoint,
      startDistance: geometry.distance,
    };
    panning.value = true;
    activePointerId = null;
  }

  function safeCapturePointer(element: HTMLElement, pointerId: number): void {
    try {
      element.setPointerCapture(pointerId);
    } catch {
      // Ignore synthetic or already-released pointer capture errors.
    }
  }

  function safeReleasePointer(element: HTMLElement, pointerId: number): void {
    try {
      if (element.hasPointerCapture(pointerId)) {
        element.releasePointerCapture(pointerId);
      }
    } catch {
      // Ignore already-released pointer capture errors.
    }
  }

  function onViewportPointerDownCapture(event: PointerEvent): void {
    if (event.pointerType !== "touch" || !hasRenderableDag.value) {
      return;
    }
    if (event.target instanceof Element && event.target.closest(".task-dag-controls")) {
      return;
    }
    touchPointers.set(event.pointerId, { x: event.clientX, y: event.clientY });
    if (touchPointers.size >= 2) {
      cancelNodeDragForPinch();
      const viewport = viewportRef.value;
      if (viewport) {
        for (const pointerId of touchPointers.keys()) {
          safeCapturePointer(viewport, pointerId);
        }
      }
      startPinch();
      markSuppressPinchClick();
      event.stopPropagation();
    }
  }

  function onViewportPointerMoveCapture(event: PointerEvent): void {
    if (event.pointerType !== "touch" || !touchPointers.has(event.pointerId)) {
      return;
    }
    touchPointers.set(event.pointerId, { x: event.clientX, y: event.clientY });
    if (touchPointers.size < 2) {
      return;
    }
    if (!pinchState) {
      startPinch();
    }
    const geometry = getPinchGeometry();
    if (!pinchState || !geometry || geometry.distance < MIN_PINCH_DISTANCE) {
      return;
    }
    transform.value = computePinchTransform(
      pinchState.startTransform,
      pinchState.startMidpoint,
      pinchState.startDistance,
      geometry.midpoint,
      geometry.distance,
    );
    event.preventDefault();
    event.stopPropagation();
  }

  function onViewportPointerEndCapture(event: PointerEvent): void {
    if (event.pointerType !== "touch" || !touchPointers.has(event.pointerId)) {
      return;
    }
    touchPointers.delete(event.pointerId);
    const viewport = viewportRef.value;
    if (viewport) {
      safeReleasePointer(viewport, event.pointerId);
    }
    if (!pinchState) {
      return;
    }
    markSuppressPinchClick();
    if (touchPointers.size >= 2) {
      startPinch();
      return;
    }
    pinchState = null;
    if (touchPointers.size === 1) {
      const remaining = touchPointers.entries().next().value;
      if (remaining) {
        const [remainingId, point] = remaining;
        activePointerId = remainingId;
        panStartX = point.x;
        panStartY = point.y;
        originX = transform.value.x;
        originY = transform.value.y;
        panning.value = true;
        if (viewport) {
          safeCapturePointer(viewport, remainingId);
        }
      }
      return;
    }
    activePointerId = null;
    panning.value = false;
  }

  function endNodeDrag(event: PointerEvent): void {
    if (dragPointerId !== event.pointerId) {
      return;
    }
    const target = event.currentTarget;
    if (target instanceof HTMLElement && target.hasPointerCapture(event.pointerId)) {
      target.releasePointerCapture(event.pointerId);
    }
    if (dragMoved && dragCandidateId) {
      const draggedId = dragCandidateId;
      suppressClickId = draggedId;
      window.setTimeout(() => {
        if (suppressClickId === draggedId) {
          suppressClickId = null;
        }
      }, 0);
      persistPositions(customPositions.value);
    }
    clearDragState();
  }

  function zoomAround(nextScale: number, anchorX: number, anchorY: number): void {
    const clamped = clampDagScale(nextScale);
    const current = transform.value;
    if (Math.abs(clamped - current.scale) < 0.0005) {
      return;
    }
    const worldX = (anchorX - current.x) / current.scale;
    const worldY = (anchorY - current.y) / current.scale;
    transform.value = {
      x: anchorX - worldX * clamped,
      y: anchorY - worldY * clamped,
      scale: clamped,
    };
  }

  function zoomBy(factor: number): void {
    const { width, height } = viewportSize.value;
    zoomAround(transform.value.scale * factor, width / 2, height / 2);
  }

  function onWheel(event: WheelEvent): void {
    const viewport = viewportRef.value;
    if (!viewport || !hasRenderableDag.value) {
      return;
    }
    const rect = viewport.getBoundingClientRect();
    const delta = Math.max(-240, Math.min(240, event.deltaY));
    const factor = Math.pow(1.0016, -delta);
    zoomAround(transform.value.scale * factor, event.clientX - rect.left, event.clientY - rect.top);
  }

  function onPointerDown(event: PointerEvent): void {
    if (pinchState || touchPointers.size >= 2) {
      return;
    }
    if (event.button !== 0) {
      return;
    }
    if (event.target instanceof Element && event.target.closest("button")) {
      return;
    }
    const viewport = viewportRef.value;
    if (!viewport) {
      return;
    }
    activePointerId = event.pointerId;
    panStartX = event.clientX;
    panStartY = event.clientY;
    originX = transform.value.x;
    originY = transform.value.y;
    panning.value = true;
    viewport.setPointerCapture(event.pointerId);
  }

  function onPointerMove(event: PointerEvent): void {
    if (!panning.value || event.pointerId !== activePointerId) {
      return;
    }
    transform.value = {
      ...transform.value,
      x: originX + (event.clientX - panStartX),
      y: originY + (event.clientY - panStartY),
    };
  }

  function endPan(event: PointerEvent): void {
    if (event.pointerId !== activePointerId) {
      return;
    }
    const viewport = viewportRef.value;
    if (viewport?.hasPointerCapture(event.pointerId)) {
      viewport.releasePointerCapture(event.pointerId);
    }
    activePointerId = null;
    panning.value = false;
  }

  function syncViewportSize(): void {
    const viewport = viewportRef.value;
    if (!viewport) {
      return;
    }
    viewportSize.value = {
      width: viewport.clientWidth,
      height: viewport.clientHeight,
    };
    if (!hasFitted.value && hasRenderableDag.value) {
      fitView();
    }
  }

  watch(
    () =>
      storageScope.value ? `${storageScope.value.roomId}:${storageScope.value.channelId}` : "",
    () => {
      clearDragState();
      clearTouchState();
      const scope = storageScope.value;
      customPositions.value = scope ? loadTaskDagPositions(scope.roomId, scope.channelId) : {};
      hasFitted.value = false;
      void nextTick(fitView);
    },
    { immediate: true },
  );

  watch(options.byId, (index) => {
    if (dragCandidateId && !index.has(dragCandidateId)) {
      clearDragState();
    }
  });

  watch(
    () => dagLayout.value.groups.length + dagLayout.value.nodes.length,
    (count) => {
      if (count === 0) {
        hasFitted.value = false;
        return;
      }
      if (!hasFitted.value) {
        fitView();
      }
    },
  );

  onMounted(() => {
    syncViewportSize();
    const viewport = viewportRef.value;
    if (viewport && typeof ResizeObserver !== "undefined") {
      resizeObserver = new ResizeObserver(syncViewportSize);
      resizeObserver.observe(viewport);
    }
  });

  onBeforeUnmount(() => {
    clearDragState();
    clearTouchState();
    if (suppressPinchClickTimer !== undefined) {
      window.clearTimeout(suppressPinchClickTimer);
    }
    resizeObserver?.disconnect();
  });

  return {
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
  };
}
