<template>
  <DialogRoot :open="open" @update:open="handleOpenChange">
    <DialogPortal>
      <DialogOverlay class="member-terminal-overlay" />
      <DialogContent
        class="member-terminal-drawer"
        :class="{ 'is-fullscreen': isFullscreen }"
        :aria-describedby="undefined"
        @open-auto-focus="focusDrawer"
        @close-auto-focus="restoreFocus"
      >
        <header class="member-terminal-header">
          <div class="member-terminal-heading">
            <DialogTitle class="member-terminal-title">
              <MemberIdentity
                v-if="member"
                :member="member"
                :session-name="sessionName"
                :runtime="resolvedRuntime"
              />
              <span class="sr-only">
                {{ t("terminal.title", { name: member?.name ?? "" }) }}
              </span>
            </DialogTitle>
            <span
              v-if="member?.kind === 'agent'"
              class="detail-presence member-terminal-presence"
              :data-presence="member.presence"
            >
              {{ t(`sidebar.${member.presence}`) }}
            </span>
          </div>
          <div class="member-terminal-actions">
            <button
              v-if="member && member.kind === 'agent' && !member.deletedAt"
              type="button"
              class="icon-button member-terminal-action-button"
              :aria-label="t('terminal.message')"
              :title="t('terminal.message')"
              @click="handleMessageMember"
            >
              <AppIcon name="chat" />
            </button>
            <button
              v-if="member && member.presence === 'busy'"
              type="button"
              class="icon-button member-terminal-action-button member-terminal-interrupt-button"
              :disabled="interrupting"
              :aria-label="t('sidebar.interruptMember', { name: member.name })"
              :title="t('sidebar.interruptMember', { name: member.name })"
              @click="$emit('interrupt', member)"
            >
              <AppIcon name="stop" />
            </button>
            <button
              type="button"
              class="icon-button member-terminal-action-button"
              :aria-label="t('terminal.clear')"
              :title="t('terminal.clear')"
              @click="clear"
            >
              <AppIcon name="eraser" />
            </button>
            <button
              type="button"
              class="icon-button member-terminal-action-button member-terminal-expand-button"
              :aria-label="t(isFullscreen ? 'terminal.restore' : 'terminal.expand')"
              :title="t(isFullscreen ? 'terminal.restore' : 'terminal.expand')"
              @click="handleToggleFullscreen"
            >
              <AppIcon :name="isFullscreen ? 'minimize' : 'maximize'" />
            </button>
            <button
              type="button"
              class="icon-button member-terminal-action-button"
              :aria-label="t('terminal.close')"
              :title="t('terminal.close')"
              @click="$emit('close')"
            >
              <AppIcon name="close" />
            </button>
          </div>
        </header>
        <div class="member-terminal-body">
          <div ref="terminalHost" class="member-terminal-canvas" />
          <div
            v-if="status === 'connecting'"
            class="member-terminal-status-overlay"
            role="status"
            aria-live="polite"
          >
            <AppSpinner />
            <span>{{ t("terminal.connecting") }}</span>
          </div>
          <div
            v-else-if="status === 'waiting'"
            class="member-terminal-waiting-banner"
            role="status"
            aria-live="polite"
          >
            <span>{{ t("terminal.waiting") }}</span>
          </div>
          <div
            v-else-if="status === 'error' || status === 'disconnected'"
            class="member-terminal-notice"
            :class="{ 'is-centered': !hasOutput, 'is-error': status === 'error' }"
            :role="status === 'error' ? 'alert' : 'status'"
          >
            <span class="member-terminal-notice-text">{{ t(errorKey) }}</span>
            <button type="button" class="member-terminal-retry-button" @click="reconnect">
              {{ t("terminal.reconnect") }}
            </button>
          </div>
        </div>
      </DialogContent>
    </DialogPortal>
  </DialogRoot>
</template>

<script setup lang="ts">
  import "@xterm/xterm/css/xterm.css";

  import { FitAddon } from "@xterm/addon-fit";
  import { Terminal } from "@xterm/xterm";
  import { DialogContent, DialogOverlay, DialogPortal, DialogRoot, DialogTitle } from "reka-ui";
  import { nextTick, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";

  import AppIcon from "@/components/AppIcon.vue";
  import AppSpinner from "@/components/AppSpinner.vue";
  import MemberIdentity from "@/domains/room/MemberIdentity.vue";
  import {
    createReadonlyTerminalViewport,
    useMemberTerminalDrawer,
  } from "@/services/memberTerminal";
  import type { AgentRuntime, Member } from "@/services/roomApi";

  import "./member-terminal.css";

  const props = withDefaults(
    defineProps<{
      open: boolean;
      roomId: string;
      channelId: string;
      member?: Member;
      sessionName?: string;
      runtime?: AgentRuntime;
      interrupting?: boolean;
    }>(),
    {
      member: undefined,
      sessionName: undefined,
      runtime: undefined,
      interrupting: false,
    },
  );

  const emit = defineEmits<{
    close: [];
    interrupt: [member: Member];
    message: [member: Member];
  }>();

  const { t } = useI18n();
  const terminalHost = ref<HTMLElement | null>(null);
  let previousFocus: HTMLElement | null = null;
  let skipRestoreFocus = false;

  const {
    status,
    errorKey,
    hasOutput,
    resolvedRuntime,
    isFullscreen,
    clear,
    reconnect,
    toggleFullscreen,
    fit,
  } = useMemberTerminalDrawer(
    {
      open: () => props.open,
      roomId: () => props.roomId,
      channelId: () => props.channelId,
      member: () => props.member,
      runtime: () => props.runtime,
      hostElement: terminalHost,
    },
    {
      createViewport: (initialTheme) =>
        createReadonlyTerminalViewport({
          createTerminal: (options) => new Terminal(options),
          createFitAddon: () => new FitAddon(),
          initialTheme,
        }),
    },
  );

  watch(
    () => props.open,
    (open) => {
      if (open) {
        skipRestoreFocus = false;
        const active = document.activeElement;
        previousFocus =
          active instanceof HTMLElement &&
          (!active.matches(".sidebar-member-actions .sidebar-member-action-button") ||
            active.matches(":focus-visible"))
            ? active
            : null;
      }
    },
  );

  function handleMessageMember(): void {
    if (!props.member || props.member.kind !== "agent" || props.member.deletedAt) {
      return;
    }
    skipRestoreFocus = true;
    emit("message", props.member);
  }

  function handleOpenChange(nextOpen: boolean): void {
    if (!nextOpen) {
      emit("close");
    }
  }

  function handleToggleFullscreen(): void {
    toggleFullscreen();
    void nextTick(() => {
      fit();
    });
  }

  function focusDrawer(event: Event): void {
    if (!(event.target instanceof HTMLElement)) {
      return;
    }
    event.preventDefault();
    event.target.focus({ preventScroll: true });
  }

  function restoreFocus(event: Event): void {
    event.preventDefault();
    if (skipRestoreFocus) {
      skipRestoreFocus = false;
      return;
    }
    if (previousFocus?.isConnected) {
      previousFocus.focus({ preventScroll: true });
    }
  }
</script>
