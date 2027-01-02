<template>
  <div
    v-if="resizable"
    class="app-drawer-shell"
    :class="[{ 'is-fixed': position === 'fixed' }, containerClass]"
    :style="shellStyle"
    :data-resizing="isDragging ? 'true' : undefined"
    data-testid="app-resizable-drawer"
  >
    <SplitterGroup direction="horizontal" class="app-drawer-splitter">
      <SplitterPanel :order="0" :min-size="minBackdropPercent" class="app-drawer-spacer" />
      <SplitterResizeHandle
        class="app-drawer-resize-handle"
        data-drawer-resize-handle
        :aria-label="resizeLabel"
        @dragging="handleDragging"
        @keydown.capture="handleResizeKeydown"
      />
      <SplitterPanel
        ref="drawerPanel"
        size-unit="px"
        :order="1"
        :default-size="initialWidth"
        :min-size="minWidth"
        :max-size="maxWidth"
        class="app-drawer-panel"
        :class="panelClass"
        @resize="handleResize"
      >
        <slot />
      </SplitterPanel>
    </SplitterGroup>
  </div>
  <slot v-else />
</template>

<script lang="ts">
  export function clampDrawerWidth(width: number, minWidth: number, maxWidth: number): number {
    if (!Number.isFinite(width)) {
      return minWidth;
    }
    const safeMin = Math.min(minWidth, maxWidth);
    const safeMax = Math.max(minWidth, maxWidth);
    return Math.min(safeMax, Math.max(safeMin, Math.round(width)));
  }
</script>

<script setup lang="ts">
  import { getActivePinia } from "pinia";
  import { SplitterGroup, SplitterPanel, SplitterResizeHandle } from "reka-ui";
  import { computed, ref } from "vue";

  import { type DrawerWidthKey, usePanelPreferencesStore } from "@/stores/panelPreferences";

  const props = withDefaults(
    defineProps<{
      resizable?: boolean;
      storageKey?: DrawerWidthKey;
      defaultWidth: number;
      minWidth: number;
      maxWidth: number;
      minBackdropPercent?: number;
      resizeLabel: string;
      containerClass?: string;
      panelClass?: string;
      leftInset?: string;
      zIndex?: number;
      position?: "absolute" | "fixed";
    }>(),
    {
      resizable: true,
      storageKey: undefined,
      minBackdropPercent: 10,
      containerClass: undefined,
      panelClass: undefined,
      leftInset: undefined,
      zIndex: undefined,
      position: "absolute",
    },
  );

  const emit = defineEmits<{
    resize: [width: number];
    dragging: [dragging: boolean];
  }>();

  const drawerPanel = ref<InstanceType<typeof SplitterPanel>>();
  const isDragging = ref(false);
  let keyboardResizing = false;

  const panelPreferences = getActivePinia() ? usePanelPreferencesStore() : undefined;

  const RESIZE_KEYS = new Set(["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "Home", "End"]);

  function resolveInitialWidth(): number {
    const saved = props.storageKey ? panelPreferences?.widths[props.storageKey] : undefined;
    return clampDrawerWidth(saved ?? props.defaultWidth, props.minWidth, props.maxWidth);
  }

  const initialWidth = computed(() => resolveInitialWidth());

  const shellStyle = computed(() => ({
    ...(props.leftInset ? { left: props.leftInset } : {}),
    ...(props.zIndex !== undefined ? { zIndex: String(props.zIndex) } : {}),
  }));

  function handleDragging(dragging: boolean): void {
    isDragging.value = dragging;
    emit("dragging", dragging);
  }

  function handleResizeKeydown(event: KeyboardEvent): void {
    if (RESIZE_KEYS.has(event.key)) {
      keyboardResizing = true;
      queueMicrotask(() => {
        keyboardResizing = false;
      });
    }
  }

  function handleResize(size: number): void {
    if (!Number.isFinite(size) || size <= 0) {
      return;
    }
    const clamped = clampDrawerWidth(size, props.minWidth, props.maxWidth);
    if (props.storageKey && panelPreferences && (isDragging.value || keyboardResizing)) {
      panelPreferences.setWidth(props.storageKey, clamped);
    }
    emit("resize", clamped);
  }

  defineExpose({
    drawerPanel,
    initialWidth,
    isDragging,
    handleDragging,
    handleResizeKeydown,
    handleResize,
  });
</script>

<style>
  .app-drawer-shell {
    position: absolute;
    inset: 0;
    z-index: 20;
    display: flex;
    pointer-events: none;
  }

  .app-drawer-shell.is-fixed {
    position: fixed;
  }

  .app-drawer-splitter {
    flex: 1 1 0;
    width: 100%;
    height: 100%;
    min-width: 0;
    min-height: 0;
    pointer-events: none;
  }

  .app-drawer-spacer {
    min-width: 0;
    min-height: 0;
    pointer-events: none;
  }

  .app-drawer-resize-handle {
    position: relative;
    z-index: 2;
    display: flex;
    align-items: center;
    justify-content: center;
    flex: 0 0 1px;
    width: 1px;
    margin-right: -1px;
    cursor: col-resize;
    outline: none;
    pointer-events: auto;
    touch-action: none;
  }

  .app-drawer-resize-handle::after {
    content: "";
    position: absolute;
    inset: 0 -6px;
  }

  .app-drawer-resize-handle::before {
    content: "";
    position: absolute;
    inset: 0 auto 0 0;
    width: 1px;
    background: transparent;
    transition:
      width 120ms ease,
      background-color 120ms ease,
      transform 120ms ease;
  }

  .app-drawer-resize-handle:hover::before,
  .app-drawer-resize-handle:focus-visible::before,
  .app-drawer-resize-handle[data-state="drag"]::before {
    width: 3px;
    transform: translateX(-1px);
    background: hsl(var(--primary));
  }

  .app-drawer-resize-handle:focus-visible {
    outline: 1px solid hsl(var(--muted-foreground) / 0.7);
    outline-offset: 2px;
  }

  .app-drawer-panel {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    height: 100%;
    pointer-events: auto;
  }

  .app-drawer-shell[data-resizing="true"] .app-drawer-panel,
  .app-drawer-shell[data-resizing="true"] .app-drawer-panel > * {
    transition: none !important;
  }

  @media (prefers-reduced-motion: reduce) {
    .app-drawer-resize-handle::before {
      transition: none;
    }
  }
</style>
