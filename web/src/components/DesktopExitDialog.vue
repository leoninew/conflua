<template>
  <AppDialog :open="open" :title="t('desktopExit.title')" :busy="busy" @close="cancel">
    <div class="setup-form">
      <div class="setup-form-content">
        <template v-if="allowForceExit">
          <p v-if="failures.length" role="status">{{ t("desktopExit.partial") }}</p>
          <p v-else-if="confirming" role="status">{{ t("desktopExit.exiting") }}</p>
          <p v-if="error" class="field-error" role="alert">{{ translateMessage(error) }}</p>
          <ul v-if="failures.length" class="grid max-h-48 gap-3 overflow-y-auto text-sm">
            <li v-for="failure in failures" :key="failure.sessionId">
              <SessionLookup :session-id="failure.sessionId" />
              <p v-if="failure.bindings.length">{{ t("forms.sessionBindings") }}</p>
              <p v-else-if="failure.status === 'unknown'">
                {{ t("errors.sessionCloseUnknown") }}
              </p>
              <p v-else>{{ t("errors.sessionCloseFailed") }}</p>
              <ul v-if="failure.bindings.length" class="break-all">
                <li
                  v-for="binding in failure.bindings"
                  :key="`${binding.roomId}:${binding.channelId}:${binding.memberId}`"
                >
                  {{ t("forms.sessionBinding", binding) }}
                </li>
              </ul>
            </li>
          </ul>
        </template>
        <template v-else>
          <p v-if="activeSessionCount === 0 && canMinimizeToTray">
            {{ t("desktopExit.closePrompt") }}
          </p>
          <template v-else>
            <p>{{ t("desktopExit.confirm", { count: activeSessionCount }) }}</p>
            <AppCheckbox v-model="closeSessions" class="node-delete-check" :disabled="busy">
              {{ t("desktopExit.closeSessions") }}
            </AppCheckbox>
          </template>
          <AppCheckbox
            v-if="canMinimizeToTray"
            v-model="rememberChoice"
            class="node-delete-check"
            data-testid="desktop-exit-remember"
            :disabled="busy"
          >
            {{ t("desktopExit.rememberChoice") }}
          </AppCheckbox>
          <p v-if="error" class="field-error" role="alert">{{ translateMessage(error) }}</p>
        </template>
      </div>
      <footer class="dialog-actions">
        <AppButton variant="secondary" :disabled="busy" @click="cancel">
          {{ t("common.cancel") }}
        </AppButton>
        <AppButton
          v-if="allowForceExit"
          variant="warning"
          :loading="forcing"
          :disabled="forcing"
          :loading-label="t('desktopExit.exiting')"
          @click="forceExit"
        >
          {{ t("desktopExit.forceExit") }}
        </AppButton>
        <template v-else>
          <AppButton
            v-if="canMinimizeToTray"
            variant="secondary"
            data-testid="desktop-exit-minimize"
            :loading="minimizing"
            :disabled="busy"
            @click="minimizeToTray"
          >
            {{ t("desktopExit.minimizeToTray") }}
          </AppButton>
          <AppButton
            :loading="confirming"
            :disabled="busy"
            :loading-label="t('desktopExit.exiting')"
            @click="confirmExit"
          >
            {{ t("desktopExit.confirmAction") }}
          </AppButton>
        </template>
      </footer>
    </div>
  </AppDialog>
</template>

<script setup lang="ts">
  import { onBeforeUnmount, onMounted } from "vue";
  import { useI18n } from "vue-i18n";

  import AppButton from "@/components/AppButton.vue";
  import AppCheckbox from "@/components/AppCheckbox.vue";
  import AppDialog from "@/components/AppDialog.vue";
  import SessionLookup from "@/domains/room/SessionLookup.vue";
  import { translateMessage } from "@/i18n";
  import { useDesktopExitDialog } from "@/services/desktopExit";

  const { t } = useI18n();
  const {
    open,
    activeSessionCount,
    canMinimizeToTray,
    rememberChoice,
    closeSessions,
    confirming,
    forcing,
    minimizing,
    busy,
    error,
    failures,
    allowForceExit,
    mount,
    unmount,
    confirmExit,
    forceExit,
    minimizeToTray,
    cancel,
  } = useDesktopExitDialog();

  onMounted(() => {
    mount();
  });

  onBeforeUnmount(() => {
    unmount();
  });
</script>

<style scoped>
  .setup-form-content :deep(.node-delete-check),
  .setup-form-content :deep(.node-delete-check[data-state="checked"]) {
    justify-self: start;
    gap: 8px;
    min-height: 28px;
    padding: 0;
    border-color: transparent;
    background: transparent;
    color: hsl(var(--foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    text-align: start;
  }

  .setup-form-content :deep(.node-delete-check:focus-visible) {
    outline: 2px solid hsl(var(--primary));
    outline-offset: 2px;
  }
</style>
