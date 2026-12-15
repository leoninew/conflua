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
      <div class="remote-header-actions">
        <button
          type="button"
          class="remote-text-link"
          :disabled="busy || refreshingAdapters"
          @click="refreshAdapters"
        >
          {{ t("remoteAccess.refreshAdapters") }}
        </button>
        <button
          type="button"
          class="remote-text-link"
          :disabled="busy || !lanUrl"
          @click="lanUrl && copyLink(lanUrl)"
        >
          {{ t(copied && copied === lanUrl ? "remoteAccess.copied" : "remoteAccess.copy") }}
        </button>
      </div>
    </template>

    <div class="remote-section">
      <form class="lan-controls-row" novalidate @submit.prevent="flushPortSave">
        <AppSelect
          id="remote-lan-host"
          :label="t('remoteAccess.lanHost')"
          :placeholder="t('remoteAccess.selectHost')"
          :model-value="lan.enabled ? (lan.selectedHost ?? '') : NO_HOST"
          :options="hostOptions"
          :disabled="busy || (!lan.addresses.length && !lan.enabled)"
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
  import { useAsyncCardAction, useTimedCopy } from "@/domains/settings/useSettingsCardHelpers";
  import { useRemoteAccessBridge } from "@/services/remoteAccessBridge";

  const NO_HOST = "__none__";

  const { t } = useI18n();
  const bridge = useRemoteAccessBridge();

  const refreshingAdapters = ref(false);
  const portError = ref("");
  let portSaveTimer: ReturnType<typeof setTimeout> | undefined;
  let portSavePending = false;
  const { busy, actionError, run } = useAsyncCardAction({
    onFinally: () => {
      if (portSavePending) {
        flushPortSave();
      }
    },
  });
  const { copiedValue: copied, copy: copyTimedValue } = useTimedCopy();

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
    { value: NO_HOST, label: t("remoteAccess.lanDisabledOption") },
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

  onBeforeUnmount(() => {
    if (portSavePending) {
      flushPortSave();
    }
    clearTimeout(portSaveTimer);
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
        await copyTimedValue(url);
      } catch {
        throw new Error(t("remoteAccess.copyFailed"));
      }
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
    width: 7.5rem;
  }
  .remote-header-actions {
    display: inline-flex;
    align-items: center;
    gap: 16px;
  }
  .remote-section .field-error {
    margin: 0;
  }
  @media (max-width: 640px) {
    .lan-controls-row {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
