<template>
  <SettingsCard
    v-if="bridge.available.value && lan"
    :title="t('remoteAccess.lanTitle')"
    section-id="settings-remote-lan"
  >
    <template #titleSuffix>
      <span class="status-badge" :data-tone="accessStatusTone(lan.status)">
        {{ t(`remoteAccess.status.${lan.status}`) }}
      </span>
    </template>
    <template #actions>
      <button
        type="button"
        class="remote-text-link"
        :disabled="busy || refreshingAdapters"
        @click="refreshAdapters"
      >
        {{ t("remoteAccess.refreshAdapters") }}
      </button>
    </template>

    <div class="remote-section">
      <form class="lan-controls-row" novalidate @submit.prevent="flushPortSave">
        <AppSelect
          id="remote-lan-host"
          :label="t('remoteAccess.lanHost')"
          :placeholder="t('remoteAccess.selectHost')"
          :model-value="lan.enabled && lan.selectedHost ? lan.selectedHost : NO_HOST"
          :options="hostOptions"
          :disabled="busy || !lan.addresses.length"
          @update:model-value="chooseHost"
        />
        <div class="setup-field">
          <label for="remote-lan-port">{{ t("remoteAccess.lanPort") }}</label>
          <div class="lan-port-row">
            <AppInput
              id="remote-lan-port"
              v-model="lanPort"
              inputmode="numeric"
              :disabled="busy"
              :clear-label="t('remoteAccess.clear')"
              :invalid="Boolean(portError)"
              :aria-describedby="portError ? 'remote-port-error' : undefined"
              @update:model-value="schedulePortSave"
              @blur="flushPortSave"
            />
            <button
              v-if="lanUrl"
              type="button"
              class="remote-text-link lan-copy-link"
              @click="copyLink(lanUrl)"
            >
              {{ t(copied === lanUrl ? "remoteAccess.copied" : "remoteAccess.copy") }}
            </button>
          </div>
        </div>
      </form>
      <p v-if="portError" id="remote-port-error" class="field-error" role="alert">
        {{ portError }}
      </p>
      <p v-if="lan.lastError" class="field-error" role="alert">{{ lan.lastError }}</p>
      <p v-if="actionError" class="field-error" role="alert">{{ actionError }}</p>
    </div>
  </SettingsCard>
</template>

<script setup lang="ts">
  import { computed, onBeforeUnmount, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";

  import AppInput from "@/components/AppInput.vue";
  import AppSelect from "@/components/AppSelect.vue";
  import { accessStatusTone } from "@/domains/settings/accessStatusTone";
  import SettingsCard from "@/domains/settings/SettingsCard.vue";
  import { useRemoteAccessBridge } from "@/services/remoteAccessBridge";
  import { copyText } from "@/utils/clipboard";

  const NO_HOST = "__none__";

  const { t } = useI18n();
  const bridge = useRemoteAccessBridge();

  const busy = ref(false);
  const refreshingAdapters = ref(false);
  const copied = ref("");
  const portError = ref("");
  const actionError = ref("");

  const lan = computed(() => bridge.snapshot.value?.lan);
  const lanPort = ref("");

  watch(
    () => lan.value?.port,
    (port) => {
      if (port !== undefined) {
        lanPort.value = String(port);
      }
    },
    { immediate: true },
  );

  const hostOptions = computed(() => [
    { value: NO_HOST, label: t("remoteAccess.selectHost") },
    ...(lan.value?.addresses ?? []).map(({ host, label }) => ({
      value: host,
      label: label && label !== host ? `${host} · ${label}` : host,
    })),
  ]);

  const lanUrl = computed(() => {
    if (!lan.value?.enabled || !lan.value.selectedHost || !lan.value.pairingUrl) {
      return null;
    }
    return lan.value.pairingUrl.replace(/\/+$/, "");
  });

  let copiedTimer: ReturnType<typeof setTimeout> | undefined;
  let portSaveTimer: ReturnType<typeof setTimeout> | undefined;
  let portSavePending = false;

  onBeforeUnmount(() => {
    if (portSavePending) {
      flushPortSave();
    }
    clearTimeout(portSaveTimer);
    if (copiedTimer) {
      clearTimeout(copiedTimer);
    }
  });

  async function refreshAdapters(): Promise<void> {
    if (refreshingAdapters.value) {
      return;
    }
    refreshingAdapters.value = true;
    try {
      await bridge.refresh(true);
    } finally {
      refreshingAdapters.value = false;
    }
  }

  async function run(action: () => Promise<void>): Promise<void> {
    if (busy.value) {
      return;
    }
    busy.value = true;
    actionError.value = "";
    try {
      await action();
    } catch (caught) {
      actionError.value = caught instanceof Error ? caught.message : String(caught);
    } finally {
      busy.value = false;
      if (portSavePending) {
        flushPortSave();
      }
    }
  }

  function schedulePortSave(): void {
    portError.value = "";
    portSavePending = true;
    clearTimeout(portSaveTimer);
    portSaveTimer = setTimeout(flushPortSave, 700);
  }

  function flushPortSave(): void {
    clearTimeout(portSaveTimer);
    savePort();
  }

  function savePort(): void {
    if (busy.value) {
      return;
    }
    portSavePending = false;
    portError.value = "";
    const trimmed = lanPort.value.trim();
    const port = Number(trimmed);
    if (!/^\d+$/.test(trimmed) || port < 1024 || port > 65535) {
      portError.value = t("remoteAccess.invalidPort");
      return;
    }
    if (port === lan.value?.port) {
      if (lanPort.value !== String(port)) {
        lanPort.value = String(port);
      }
      return;
    }
    void run(async () => {
      await bridge.saveLanConfig({ port });
      lanPort.value = String(lan.value?.port ?? port);
    });
  }

  function chooseHost(host: string): void {
    if (host === NO_HOST) {
      void run(() => bridge.saveLanConfig({ host: "", enabled: false }));
      return;
    }
    void run(() => bridge.saveLanConfig({ host, enabled: true }));
  }

  function copyLink(url: string): void {
    void run(async () => {
      try {
        await copyText(url);
      } catch {
        throw new Error(t("remoteAccess.copyFailed"));
      }
      copied.value = url;
      if (copiedTimer) {
        clearTimeout(copiedTimer);
      }
      copiedTimer = setTimeout(() => {
        copied.value = "";
      }, 1500);
    });
  }
</script>

<style scoped>
  .remote-section {
    --remote-control-width: 22rem;
    display: grid;
    gap: 12px;
  }
  .lan-controls-row {
    display: grid;
    grid-template-columns: minmax(0, var(--remote-control-width)) auto;
    justify-content: start;
    align-items: start;
    gap: 12px;
  }
  .lan-port-row {
    display: grid;
    grid-template-columns: 7.5rem auto;
    justify-content: start;
    align-items: center;
    gap: 12px;
  }
  .lan-copy-link {
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
  }
  .remote-section .field-error {
    margin: 0;
  }
  .remote-text-link {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 6px;
    margin-inline: -6px;
    border: 0;
    border-radius: var(--radius-xs);
    background: transparent;
    color: hsl(var(--primary));
    font: inherit;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 400;
    text-decoration: none;
    white-space: nowrap;
    cursor: pointer;
  }
  .remote-text-link:hover:not(:disabled) {
    background: hsl(var(--primary) / 0.1);
  }
  .remote-text-link:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: 1px;
  }
  .remote-text-link:disabled {
    opacity: 0.4;
    cursor: not-allowed;
  }
  @media (hover: none), (pointer: coarse) {
    .remote-text-link {
      min-height: 38px;
      padding: 6px 8px;
      margin-inline: -8px;
    }
  }
  @media (max-width: 640px) {
    .lan-controls-row {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
