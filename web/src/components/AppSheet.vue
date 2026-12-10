<template>
  <DialogRoot :open="open" @update:open="updateOpen">
    <DialogTrigger v-if="$slots.trigger" as-child><slot name="trigger" /></DialogTrigger>
    <DialogPortal>
      <DialogOverlay class="app-sheet-overlay" />
      <DialogContent
        class="app-sheet"
        :class="contentClass"
        :aria-describedby="undefined"
        @open-auto-focus="focusInitial"
        @escape-key-down="preventBusyClose"
        @interact-outside="preventBusyClose"
        @close-auto-focus="restoreFocus"
      >
        <div class="app-sheet-handle" aria-hidden="true" />
        <header class="app-sheet-header">
          <DialogTitle class="app-sheet-title">{{ title }}</DialogTitle>
          <DialogClose as-child>
            <button
              type="button"
              class="icon-button app-sheet-close"
              :aria-label="t('dialog.close')"
              :disabled="busy"
            >
              <AppIcon name="close" />
            </button>
          </DialogClose>
        </header>
        <div class="app-sheet-body">
          <slot />
        </div>
        <footer v-if="$slots.footer" class="app-sheet-footer">
          <slot name="footer" />
        </footer>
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
    DialogTrigger,
  } from "reka-ui";
  import { watch } from "vue";
  import { useI18n } from "vue-i18n";

  import AppIcon from "@/components/AppIcon.vue";
  import { useBackHandler } from "@/services/mobileBack";

  const { t } = useI18n();
  const props = withDefaults(
    defineProps<{
      open: boolean;
      title: string;
      busy?: boolean;
      contentClass?: string;
      initialFocus?: string;
    }>(),
    { busy: false, contentClass: undefined, initialFocus: undefined },
  );
  const emit = defineEmits<{ close: []; "update:open": [open: boolean] }>();
  let previousFocus: HTMLElement | null = null;

  watch(
    () => props.open,
    (open) => {
      if (open) {
        previousFocus =
          document.activeElement instanceof HTMLElement ? document.activeElement : null;
      }
    },
  );

  function updateOpen(open: boolean): void {
    if (props.busy) {
      return;
    }
    emit("update:open", open);
    if (!open) {
      emit("close");
    }
  }

  useBackHandler(
    () => props.open,
    () => updateOpen(false),
  );

  function preventBusyClose(event: Event): void {
    if (props.busy) {
      event.preventDefault();
    }
  }

  function focusInitial(event: Event): void {
    if (!props.initialFocus || !(event.target instanceof HTMLElement)) {
      return;
    }
    const target = event.target.querySelector<HTMLElement>(props.initialFocus);
    target?.focus();
    if (!target || target.ownerDocument.activeElement !== target) {
      return;
    }
    event.preventDefault();
  }

  function restoreFocus(event: Event): void {
    if (previousFocus?.isConnected) {
      event.preventDefault();
      previousFocus.focus();
    }
  }
</script>

<style>
  .app-sheet-overlay {
    position: fixed;
    z-index: 44;
    inset: 0;
    background: hsl(222 30% 10% / 0.36);
  }
  .app-sheet {
    position: fixed;
    z-index: 50;
    left: 0;
    right: 0;
    bottom: 0;
    display: flex;
    flex-direction: column;
    width: 100%;
    max-height: calc(var(--app-viewport-height, 100dvh) - env(safe-area-inset-top) - 16px);
    padding: 8px max(16px, env(safe-area-inset-right)) max(12px, env(safe-area-inset-bottom))
      max(16px, env(safe-area-inset-left));
    border-top: 1px solid hsl(var(--border));
    border-radius: var(--radius-lg) var(--radius-lg) 0 0;
    background: hsl(var(--card));
    color: hsl(var(--foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    box-shadow: var(--shadow-sheet-up);
    outline: none;
  }
  .app-sheet-handle {
    width: 36px;
    height: 4px;
    margin: 0 auto 8px;
    border-radius: var(--radius-xs);
    background: hsl(var(--border));
    flex-shrink: 0;
  }
  .app-sheet-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    min-height: 40px;
    margin-bottom: 8px;
    flex-shrink: 0;
  }
  .app-sheet-title {
    margin: 0;
    font-size: var(--font-size-title);
    line-height: var(--line-height-title);
    font-weight: 600;
  }
  .app-sheet-close {
    width: 40px;
    height: 40px;
    flex-shrink: 0;
  }
  .app-sheet-body {
    flex: 1 1 auto;
    min-height: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
  }
  .app-sheet-footer {
    flex-shrink: 0;
    margin-top: 10px;
    padding-top: 10px;
    border-top: 1px solid hsl(var(--border));
  }
</style>
