<template>
  <DialogRoot :open="open" @update:open="updateOpen">
    <DialogTrigger v-if="$slots.trigger" as-child><slot name="trigger" /></DialogTrigger>
    <DialogPortal>
      <DialogOverlay class="dialog-overlay" :class="overlayClass" />
      <DialogContent
        class="app-dialog"
        :class="contentClass"
        :aria-describedby="undefined"
        @open-auto-focus="focusInitial"
        @escape-key-down="handleEscapeKeyDown"
        @interact-outside="handleInteractOutside"
        @close-auto-focus="restoreFocus"
      >
        <header class="dialog-heading">
          <DialogTitle>{{ title }}</DialogTitle>
          <DialogClose as-child>
            <button
              type="button"
              class="icon-button"
              :aria-label="t('dialog.close')"
              :disabled="busy"
            >
              <AppIcon name="close" />
            </button>
          </DialogClose>
        </header>
        <slot />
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
  import {
    isContextMenuDismissEvent,
    isContextMenuOpen,
    isInteractionInContextMenuHost,
  } from "@/services/contextMenu";
  import { useBackHandler } from "@/services/mobileBack";

  const { t } = useI18n();
  const props = defineProps<{
    open: boolean;
    title: string;
    busy: boolean;
    overlayClass?: string;
    contentClass?: string;
    initialFocus?: string;
  }>();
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

  function handleEscapeKeyDown(event: Event): void {
    if (props.busy || isContextMenuOpen() || isContextMenuDismissEvent(event)) {
      event.preventDefault();
    }
  }

  function handleInteractOutside(event: Event): void {
    if (
      props.busy ||
      isContextMenuOpen() ||
      isContextMenuDismissEvent(event) ||
      isInteractionInContextMenuHost(event)
    ) {
      event.preventDefault();
    }
  }

  function focusInitial(event: Event): void {
    if (!(event.target instanceof HTMLElement)) {
      return;
    }
    if (props.initialFocus) {
      const target = event.target.querySelector<HTMLElement>(props.initialFocus);
      target?.focus();
      if (target && target.ownerDocument.activeElement === target) {
        event.preventDefault();
        if (
          (target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement) &&
          target.selectionStart !== null
        ) {
          const end = target.value.length;
          target.setSelectionRange(end, end);
        }
        return;
      }
    }
    event.preventDefault();
    event.target.focus({ preventScroll: true });
  }

  function restoreFocus(event: Event): void {
    if (previousFocus?.isConnected) {
      event.preventDefault();
      previousFocus.focus();
    }
  }
</script>
