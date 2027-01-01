<template>
  <DialogRoot :open="open" @update:open="handleOpenChange">
    <DialogPortal>
      <DialogOverlay class="image-lightbox-overlay" />
      <DialogContent
        class="image-lightbox-content"
        :aria-describedby="undefined"
        @keydown="handleKeydown"
        @escape-key-down="handleDialogEscapeKeyDown"
        @interact-outside="handleDialogInteractOutside"
      >
        <DialogTitle class="sr-only">{{ t("lightbox.title") }}</DialogTitle>
        <header class="image-lightbox-toolbar">
          <div class="image-lightbox-meta">
            <span v-if="images.length > 1" class="image-lightbox-counter">
              {{ currentIndex + 1 }} / {{ images.length }}
            </span>
            <span class="image-lightbox-zoom-label">{{ Math.round(zoom * 100) }}%</span>
          </div>
          <div class="image-lightbox-controls">
            <button
              type="button"
              class="image-lightbox-btn"
              :disabled="zoom <= MIN_LIGHTBOX_ZOOM"
              :aria-label="t('lightbox.zoomOut')"
              :title="t('lightbox.zoomOut')"
              @click="zoomOut"
            >
              <AppIcon name="zoom-out" />
            </button>
            <button
              type="button"
              class="image-lightbox-btn"
              :disabled="zoom >= MAX_LIGHTBOX_ZOOM"
              :aria-label="t('lightbox.zoomIn')"
              :title="t('lightbox.zoomIn')"
              @click="zoomIn"
            >
              <AppIcon name="zoom-in" />
            </button>
            <button
              type="button"
              class="image-lightbox-btn"
              :aria-label="zoom === 1 ? t('lightbox.actualSize') : t('lightbox.resetZoom')"
              :title="zoom === 1 ? t('lightbox.actualSize') : t('lightbox.resetZoom')"
              @click="toggleZoomPreset"
            >
              <AppIcon name="rotate-ccw" />
            </button>
            <button
              v-if="showAndroidMediaActions"
              type="button"
              class="image-lightbox-btn"
              data-testid="lightbox-save-button"
              :disabled="mediaBusy"
              :aria-busy="mediaAction === 'save'"
              :aria-label="t('lightbox.saveToGallery')"
              :title="t('lightbox.saveToGallery')"
              @click="handleSaveToGallery"
            >
              <AppIcon name="download" />
            </button>
            <button
              v-if="showAndroidMediaActions"
              type="button"
              class="image-lightbox-btn"
              data-testid="lightbox-share-button"
              :disabled="mediaBusy"
              :aria-busy="mediaAction === 'share'"
              :aria-label="t('lightbox.share')"
              :title="t('lightbox.share')"
              @click="handleShareImage"
            >
              <AppIcon name="share" />
            </button>
            <button
              v-if="showBrowserDownload"
              type="button"
              class="image-lightbox-btn"
              data-testid="lightbox-download-button"
              :disabled="mediaBusy"
              :aria-busy="mediaAction === 'download'"
              :aria-label="t('lightbox.download')"
              :title="t('lightbox.download')"
              @click="handleBrowserDownload"
            >
              <AppIcon name="download" />
            </button>
            <a
              v-if="showExternalLink && currentImage"
              class="image-lightbox-btn"
              :href="currentImage.src"
              target="_blank"
              rel="noopener noreferrer"
              :aria-label="t('lightbox.openOriginal')"
              :title="t('lightbox.openOriginal')"
            >
              <AppIcon name="external-link" />
            </a>
            <DialogClose as-child>
              <button
                type="button"
                class="image-lightbox-btn"
                :aria-label="t('lightbox.close')"
                :title="t('lightbox.close')"
              >
                <AppIcon name="close" />
              </button>
            </DialogClose>
          </div>
        </header>

        <div
          class="image-lightbox-stage"
          @click.self="handleStageClick"
          @wheel.prevent="handleWheel"
          @pointerdown="handlePointerDown"
          @pointermove="handlePointerMove"
          @pointerup="handlePointerUp"
          @pointercancel="handlePointerUp"
          @touchstart.passive="handleTouchStart"
          @touchmove="handleTouchMove"
          @touchend="handleTouchEnd"
        >
          <button
            v-if="images.length > 1"
            type="button"
            class="image-lightbox-nav is-prev"
            :aria-label="t('lightbox.previous')"
            :title="t('lightbox.previous')"
            @click.stop="goPrevious"
          >
            <AppIcon name="chevron-left" />
          </button>

          <img
            v-if="currentImage"
            :src="currentImage.src"
            :alt="currentImage.alt"
            referrerpolicy="no-referrer"
            class="image-lightbox-img"
            :class="{ 'is-zoomed': zoom > 1, 'is-dragging': dragging }"
            :style="imageStyle"
            draggable="false"
            @dblclick.stop="toggleZoomPreset"
            @contextmenu="handleImageContextMenu"
            @click.stop
          />

          <button
            v-if="images.length > 1"
            type="button"
            class="image-lightbox-nav is-next"
            :aria-label="t('lightbox.next')"
            :title="t('lightbox.next')"
            @click.stop="goNext"
          >
            <AppIcon name="chevron" />
          </button>
        </div>
      </DialogContent>
    </DialogPortal>
  </DialogRoot>
</template>

<script setup lang="ts">
  import {
    DialogClose,
    DialogContent,
    DialogOverlay,
    DialogPortal,
    DialogRoot,
    DialogTitle,
  } from "reka-ui";
  import { computed, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";

  import AppIcon from "@/components/AppIcon.vue";
  import {
    MAX_LIGHTBOX_ZOOM,
    MIN_LIGHTBOX_ZOOM,
    buildImageLightboxContextMenuItems,
    clampLightboxZoom,
    isSafeLightboxExternalUrl,
    stepLightboxIndex,
    stepLightboxZoom,
    type LightboxImage,
  } from "@/components/imageLightboxState";
  import {
    canUseAndroidMediaActions,
    downloadImageInBrowser,
    isAndroidShell,
    saveImageViaAndroid,
    shareImageViaAndroid,
  } from "@/services/capacitorShell";
  import {
    isContextMenuDismissEvent,
    isContextMenuOpen,
    isInteractionInContextMenuHost,
    openContextMenuFromEvent,
  } from "@/services/contextMenu";
  import { useBackHandler } from "@/services/mobileBack";
  import { useToastsStore } from "@/stores/toasts";

  const props = withDefaults(
    defineProps<{
      open: boolean;
      images: readonly LightboxImage[];
      initialIndex?: number;
    }>(),
    { initialIndex: 0 },
  );
  const emit = defineEmits<{ close: [] }>();
  const { t } = useI18n();
  const toasts = useToastsStore();

  const currentIndex = ref(0);
  const zoom = ref(1);
  const offsetX = ref(0);
  const offsetY = ref(0);
  const dragging = ref(false);
  const mediaAction = ref<"save" | "share" | "download" | null>(null);
  const mediaBusy = computed(() => mediaAction.value !== null);
  const showExternalLink = computed(() => !isAndroidShell());

  let dragPointerId: number | null = null;
  let dragStartX = 0;
  let dragStartY = 0;
  let dragOriginX = 0;
  let dragOriginY = 0;
  let pinchStartDistance = 0;
  let pinchStartZoom = 1;
  let suppressStageCloseClick = false;

  function isSameOriginMediaSrc(src: string): boolean {
    const trimmed = src.trim();
    if (!trimmed) {
      return false;
    }
    if (trimmed.startsWith("/") && !trimmed.startsWith("//")) {
      return true;
    }
    if (/^(?:data:|blob:)/i.test(trimmed)) {
      return true;
    }
    try {
      const currentOrigin = typeof window !== "undefined" ? window.location?.origin : undefined;
      if (!currentOrigin) {
        return false;
      }
      return new URL(trimmed, currentOrigin).origin === currentOrigin;
    } catch {
      return false;
    }
  }

  const currentImage = computed(() => props.images[currentIndex.value]);
  const isCurrentImageSameOrigin = computed(() =>
    currentImage.value ? isSameOriginMediaSrc(currentImage.value.src) : false,
  );
  const showAndroidMediaActions = computed(
    () => isCurrentImageSameOrigin.value && isAndroidShell() && canUseAndroidMediaActions(),
  );
  const showBrowserDownload = computed(() => isCurrentImageSameOrigin.value && !isAndroidShell());
  const imageStyle = computed(() => ({
    transform: `translate3d(${offsetX.value}px, ${offsetY.value}px, 0) scale(${zoom.value})`,
  }));

  function resetTransform(): void {
    zoom.value = 1;
    offsetX.value = 0;
    offsetY.value = 0;
    dragging.value = false;
    dragPointerId = null;
    pinchStartDistance = 0;
  }

  watch(
    () => [props.open, props.initialIndex, props.images.length] as const,
    ([isOpen, start]) => {
      if (isOpen) {
        currentIndex.value = Math.min(Math.max(0, start), Math.max(0, props.images.length - 1));
        suppressStageCloseClick = false;
        resetTransform();
      }
    },
    { immediate: true },
  );

  function close(): void {
    emit("close");
  }

  function handleStageClick(): void {
    if (suppressStageCloseClick || isContextMenuOpen()) {
      suppressStageCloseClick = false;
      return;
    }
    close();
  }

  function handleOpenChange(isOpen: boolean): void {
    if (!isOpen) {
      close();
    }
  }

  useBackHandler(
    () => props.open,
    () => close(),
  );

  function zoomIn(): void {
    zoom.value = stepLightboxZoom(zoom.value, 1);
  }

  function zoomOut(): void {
    const next = stepLightboxZoom(zoom.value, -1);
    zoom.value = next;
    if (next <= 1) {
      offsetX.value = 0;
      offsetY.value = 0;
    }
  }

  function toggleZoomPreset(): void {
    if (zoom.value === 1) {
      zoom.value = 2;
    } else {
      resetTransform();
    }
  }

  function goPrevious(): void {
    if (props.images.length <= 1) {
      return;
    }
    currentIndex.value = stepLightboxIndex(currentIndex.value, props.images.length, -1);
    resetTransform();
  }

  function goNext(): void {
    if (props.images.length <= 1) {
      return;
    }
    currentIndex.value = stepLightboxIndex(currentIndex.value, props.images.length, 1);
    resetTransform();
  }

  async function handleSaveToGallery(): Promise<void> {
    const image = currentImage.value;
    if (!image || mediaBusy.value) {
      return;
    }
    mediaAction.value = "save";
    try {
      const result = await saveImageViaAndroid(image.src, image.alt || undefined);
      if (result.ok) {
        toasts.success({ key: "lightbox.savedToGallery" });
      } else {
        toasts.error({ key: "lightbox.saveFailed" });
      }
    } catch {
      toasts.error({ key: "lightbox.saveFailed" });
    } finally {
      mediaAction.value = null;
    }
  }

  async function handleShareImage(): Promise<void> {
    const image = currentImage.value;
    if (!image || mediaBusy.value) {
      return;
    }
    mediaAction.value = "share";
    try {
      const result = await shareImageViaAndroid(image.src, image.alt || undefined);
      if (!result.ok) {
        toasts.error({ key: "lightbox.shareFailed" });
      }
    } catch {
      toasts.error({ key: "lightbox.shareFailed" });
    } finally {
      mediaAction.value = null;
    }
  }

  async function handleBrowserDownload(): Promise<void> {
    const image = currentImage.value;
    if (!image || mediaBusy.value) {
      return;
    }
    mediaAction.value = "download";
    try {
      await downloadImageInBrowser(image.src, image.alt || undefined);
    } catch {
      toasts.error({ key: "lightbox.downloadFailed" });
    } finally {
      mediaAction.value = null;
    }
  }

  function handleWheel(event: WheelEvent): void {
    const direction = event.deltaY < 0 ? 1 : -1;
    const next = stepLightboxZoom(zoom.value, direction);
    zoom.value = next;
    if (next <= 1) {
      offsetX.value = 0;
      offsetY.value = 0;
    }
  }

  function shouldBlockDialogDismiss(event: Event): boolean {
    return (
      isContextMenuOpen() ||
      isContextMenuDismissEvent(event) ||
      isInteractionInContextMenuHost(event)
    );
  }

  function handleDialogEscapeKeyDown(event: Event): void {
    if (shouldBlockDialogDismiss(event)) {
      event.preventDefault();
    }
  }

  function handleDialogInteractOutside(event: Event): void {
    if (shouldBlockDialogDismiss(event)) {
      event.preventDefault();
    }
  }

  function openOriginalImage(): void {
    const image = currentImage.value;
    if (!image || !isSafeLightboxExternalUrl(image.src) || typeof window === "undefined") {
      return;
    }
    window.open(image.src, "_blank", "noopener,noreferrer");
  }

  function handleImageContextMenu(event: MouseEvent): void {
    const items = buildImageLightboxContextMenuItems({
      image: currentImage.value,
      zoom: zoom.value,
      showBrowserDownload: showBrowserDownload.value,
      showExternalLink: showExternalLink.value,
      mediaBusy: mediaBusy.value,
      translate: t,
      onDownload: handleBrowserDownload,
      onToggleZoomPreset: toggleZoomPreset,
      onOpenOriginal: openOriginalImage,
    });
    openContextMenuFromEvent(event, {
      ariaLabel: t("lightbox.title"),
      targetEl: null,
      items,
    });
  }

  function handleKeydown(event: KeyboardEvent): void {
    if (isContextMenuOpen()) {
      return;
    }
    if (event.key === "ArrowLeft") {
      event.preventDefault();
      goPrevious();
    } else if (event.key === "ArrowRight") {
      event.preventDefault();
      goNext();
    } else if (event.key === "+" || event.key === "=") {
      event.preventDefault();
      zoomIn();
    } else if (event.key === "-") {
      event.preventDefault();
      zoomOut();
    } else if (event.key === "0") {
      event.preventDefault();
      resetTransform();
    }
  }

  function handlePointerDown(event: PointerEvent): void {
    if (isContextMenuOpen() || isContextMenuDismissEvent(event)) {
      suppressStageCloseClick = true;
      return;
    }
    suppressStageCloseClick = false;
    if (zoom.value <= 1 || event.button !== 0 || !(event.target instanceof HTMLImageElement)) {
      return;
    }
    dragPointerId = event.pointerId;
    dragging.value = true;
    dragStartX = event.clientX;
    dragStartY = event.clientY;
    dragOriginX = offsetX.value;
    dragOriginY = offsetY.value;
    (event.currentTarget as HTMLElement | null)?.setPointerCapture?.(event.pointerId);
  }

  function handlePointerMove(event: PointerEvent): void {
    if (!dragging.value || event.pointerId !== dragPointerId) {
      return;
    }
    offsetX.value = dragOriginX + (event.clientX - dragStartX);
    offsetY.value = dragOriginY + (event.clientY - dragStartY);
  }

  function handlePointerUp(event: PointerEvent): void {
    if (event.pointerId !== dragPointerId) {
      return;
    }
    dragging.value = false;
    dragPointerId = null;
  }

  function touchDistance(touches: TouchList): number {
    const dx = touches[0].clientX - touches[1].clientX;
    const dy = touches[0].clientY - touches[1].clientY;
    return Math.hypot(dx, dy);
  }

  function handleTouchStart(event: TouchEvent): void {
    if (event.touches.length === 2) {
      pinchStartDistance = touchDistance(event.touches);
      pinchStartZoom = zoom.value;
      dragging.value = false;
      dragPointerId = null;
    }
  }

  function handleTouchMove(event: TouchEvent): void {
    if (event.touches.length === 2 && pinchStartDistance > 0) {
      event.preventDefault();
      const ratio = touchDistance(event.touches) / pinchStartDistance;
      const next = clampLightboxZoom(pinchStartZoom * ratio);
      zoom.value = next;
      if (next <= 1) {
        offsetX.value = 0;
        offsetY.value = 0;
      }
    }
  }

  function handleTouchEnd(event: TouchEvent): void {
    if (event.touches.length < 2) {
      pinchStartDistance = 0;
    }
  }
</script>

<style>
  .image-lightbox-overlay {
    position: fixed;
    z-index: 70;
    inset: 0;
    background: rgb(8 12 22 / 0.86);
    backdrop-filter: blur(4px);
  }
  .image-lightbox-content {
    position: fixed;
    z-index: 75;
    inset: 0;
    display: flex;
    flex-direction: column;
    width: 100%;
    height: var(--app-viewport-height, 100dvh);
    color: #f8fafc;
    outline: none;
  }
  .image-lightbox-toolbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-shrink: 0;
    padding: max(10px, env(safe-area-inset-top)) max(12px, env(safe-area-inset-right)) 10px
      max(12px, env(safe-area-inset-left));
    background: linear-gradient(to bottom, rgb(8 12 22 / 0.65), transparent);
  }
  .image-lightbox-meta {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-variant-numeric: tabular-nums;
  }
  .image-lightbox-counter,
  .image-lightbox-zoom-label {
    padding: 4px 8px;
    border-radius: 6px;
    background: rgb(255 255 255 / 0.12);
    color: #f8fafc;
    font-weight: 500;
  }
  .image-lightbox-controls {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .image-lightbox-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 44px;
    height: 44px;
    padding: 0;
    border: 1px solid rgb(255 255 255 / 0.14);
    border-radius: 6px;
    background: rgb(15 23 42 / 0.65);
    color: #f8fafc;
    text-decoration: none;
    transition: background-color 120ms ease;
  }
  .image-lightbox-btn:hover:not(:disabled) {
    background: rgb(255 255 255 / 0.18);
  }
  .image-lightbox-btn:disabled {
    opacity: 0.4;
  }
  .image-lightbox-btn:focus-visible {
    outline: 2px solid #93c5fd;
    outline-offset: 1px;
  }
  .image-lightbox-btn svg {
    width: 18px;
    height: 18px;
  }
  .image-lightbox-stage {
    position: relative;
    display: flex;
    align-items: center;
    justify-content: center;
    flex: 1 1 auto;
    min-height: 0;
    overflow: hidden;
    padding: 12px max(12px, env(safe-area-inset-right)) max(16px, env(safe-area-inset-bottom))
      max(12px, env(safe-area-inset-left));
    touch-action: none;
  }
  .image-lightbox-img {
    max-width: 100%;
    max-height: 100%;
    object-fit: contain;
    border-radius: 4px;
    user-select: none;
    cursor: zoom-in;
    transition: transform 100ms ease-out;
    will-change: transform;
  }
  .image-lightbox-img.is-zoomed {
    cursor: grab;
  }
  .image-lightbox-img.is-dragging {
    cursor: grabbing;
    transition: none;
  }
  .image-lightbox-nav {
    position: absolute;
    top: 50%;
    transform: translateY(-50%);
    z-index: 2;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 44px;
    height: 44px;
    border: 1px solid rgb(255 255 255 / 0.18);
    border-radius: 6px;
    background: rgb(15 23 42 / 0.72);
    color: #f8fafc;
  }
  .image-lightbox-nav:hover {
    background: rgb(255 255 255 / 0.22);
  }
  .image-lightbox-nav.is-prev {
    left: max(12px, env(safe-area-inset-left));
  }
  .image-lightbox-nav.is-next {
    right: max(12px, env(safe-area-inset-right));
  }
</style>
