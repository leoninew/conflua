<template>
  <div class="remote-access" tabindex="-1">
    <SettingsCard
      v-if="bridge.snapshot.value"
      :title="t('remoteAccess.inboundTitle')"
      :section-id="sectionId"
    >
      <div class="remote-section remote-inbound-stack">
        <p class="remote-section-desc">{{ t("remoteAccess.inboundDescription") }}</p>

        <section v-if="lan" id="settings-remote-lan" class="remote-subblock" tabindex="-1">
          <header class="remote-subblock-header">
            <div class="remote-subblock-title-row">
              <h3>{{ t("remoteAccess.lanTitle") }}</h3>
              <span class="access-status-badge" :data-status="lan.status">
                {{ t(`remoteAccess.status.${lan.status}`) }}
              </span>
            </div>
            <button
              type="button"
              class="remote-text-link"
              :disabled="busy || refreshingAdapters"
              @click="refreshAdapters"
            >
              {{ t("remoteAccess.refreshAdapters") }}
            </button>
          </header>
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
                  :invalid="Boolean(errors.port)"
                  :aria-describedby="errors.port ? 'remote-port-error' : undefined"
                  @update:model-value="schedulePortSave"
                  @blur="flushPortSave"
                />
                <RemoteLinkActions
                  v-if="lanUrl"
                  :url="lanUrl"
                  :copied="copied === lanUrl"
                  @copy="copyLink(lanUrl)"
                />
              </div>
            </div>
          </form>
          <p v-if="errors.port" id="remote-port-error" class="field-error" role="alert">
            {{ errors.port }}
          </p>
          <p v-if="lan.lastError" class="field-error" role="alert">{{ lan.lastError }}</p>
        </section>

        <hr v-if="lan" class="remote-subblock-divider" />

        <section id="settings-remote-gate" class="remote-subblock" tabindex="-1">
          <header class="remote-subblock-header">
            <div class="remote-subblock-title-row">
              <h3>{{ t("remoteAccess.gateTitle") }}</h3>
              <span
                class="access-status-badge"
                :data-status="bridge.snapshot.value.connectionStatus"
              >
                {{ t(`remoteAccess.status.${bridge.snapshot.value.connectionStatus}`) }}
              </span>
            </div>
          </header>
          <form class="remote-form" novalidate @submit.prevent="flushSave">
            <label for="remote-gate-url">{{ t("remoteAccess.gateUrl") }}</label>
            <div class="gate-url-row">
              <AppInput
                id="remote-gate-url"
                v-model="gateUrl"
                :placeholder="t('remoteAccess.gateUrlPlaceholder')"
                :clear-label="t('remoteAccess.clear')"
                :invalid="Boolean(errors.gateUrl)"
                :aria-describedby="errors.gateUrl ? 'remote-gate-error' : undefined"
                @update:model-value="scheduleSave"
                @blur="flushSave"
                @clear="flushSave"
              />
              <RemoteLinkActions
                v-if="gateUrlForPairing"
                :url="gateUrlForPairing"
                :copied="copied === gateUrlForPairing"
                @copy="copyLink(gateUrlForPairing)"
              />
            </div>
            <p v-if="errors.gateUrl" id="remote-gate-error" class="field-error" role="alert">
              {{ errors.gateUrl }}
            </p>
            <p v-if="bridge.snapshot.value.lastError" class="field-error" role="alert">
              {{ bridge.snapshot.value.lastError }}
            </p>
          </form>
        </section>
      </div>
    </SettingsCard>
    <p v-if="bridge.error.value || actionError" class="field-error" role="alert">
      {{ actionError || bridge.error.value }}
    </p>
  </div>
</template>

<script setup lang="ts">
  import { computed, onBeforeUnmount, reactive, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";

  import AppInput from "@/components/AppInput.vue";
  import AppSelect from "@/components/AppSelect.vue";
  import RemoteLinkActions from "@/domains/settings/RemoteLinkActions.vue";
  import SettingsCard from "@/domains/settings/SettingsCard.vue";
  import { useRemoteAccessBridge } from "@/services/remoteAccessBridge";
  import { copyText } from "@/utils/clipboard";

  const NO_HOST = "__none__";

  withDefaults(defineProps<{ sectionId?: string }>(), {
    sectionId: "settings-remote-access",
  });
  const { t } = useI18n();
  const bridge = useRemoteAccessBridge();
  const gateUrl = ref("");
  const errors = reactive<Partial<Record<"gateUrl" | "port", string>>>({});
  const busy = ref(false);
  const refreshingAdapters = ref(false);
  const copied = ref("");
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
  const gateUrlForPairing = computed(() => bridge.snapshot.value?.config.pairingUrl || null);

  let copiedTimer: ReturnType<typeof setTimeout> | undefined;
  let saveTimer: ReturnType<typeof setTimeout> | undefined;
  let portSaveTimer: ReturnType<typeof setTimeout> | undefined;
  let savePending = false;
  let portSavePending = false;
  let initialized = false;

  watch(
    bridge.snapshot,
    (state) => {
      if (!initialized && state) {
        gateUrl.value = state.config.gateUrl;
        initialized = true;
      }
    },
    { immediate: true },
  );

  onBeforeUnmount(() => {
    if (savePending) {
      flushSave();
    }
    if (portSavePending) {
      flushPortSave();
    }
    clearTimeout(saveTimer);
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

  async function run(action: () => Promise<void>) {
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
      if (savePending) {
        flushSave();
      }
      if (portSavePending) {
        flushPortSave();
      }
    }
  }

  function scheduleSave() {
    delete errors.gateUrl;
    savePending = true;
    clearTimeout(saveTimer);
    saveTimer = setTimeout(flushSave, 700);
  }

  function flushSave() {
    clearTimeout(saveTimer);
    save();
  }

  function save() {
    if (busy.value) {
      return;
    }
    savePending = false;
    delete errors.gateUrl;
    const trimmed = gateUrl.value.trim();
    const normalized = trimmed.replace(/\/+$/, "");
    if (normalized === (bridge.snapshot.value?.config.gateUrl ?? "")) {
      if (gateUrl.value !== normalized) {
        gateUrl.value = normalized;
      }
      return;
    }
    if (!normalized) {
      void run(async () => {
        await bridge.saveConfig({ gateUrl: "", enabled: false });
        if (gateUrl.value.trim() === trimmed) {
          gateUrl.value = bridge.snapshot.value?.config.gateUrl ?? "";
        }
      });
      return;
    }
    try {
      const url = new URL(normalized);
      if (
        !["http:", "https:"].includes(url.protocol) ||
        !url.hostname ||
        url.username ||
        url.password ||
        url.search ||
        url.hash
      ) {
        throw new Error();
      }
    } catch {
      errors.gateUrl = t("remoteAccess.invalidUrl");
      return;
    }
    void run(async () => {
      await bridge.saveConfig({ gateUrl: normalized, enabled: true });
      if (gateUrl.value.trim() === trimmed) {
        gateUrl.value = bridge.snapshot.value?.config.gateUrl ?? normalized;
      }
    });
  }

  function schedulePortSave() {
    delete errors.port;
    portSavePending = true;
    clearTimeout(portSaveTimer);
    portSaveTimer = setTimeout(flushPortSave, 700);
  }

  function flushPortSave() {
    clearTimeout(portSaveTimer);
    savePort();
  }

  function savePort() {
    if (busy.value) {
      return;
    }
    portSavePending = false;
    delete errors.port;
    const trimmed = lanPort.value.trim();
    const port = Number(trimmed);
    if (!/^\d+$/.test(trimmed) || port < 1024 || port > 65535) {
      errors.port = t("remoteAccess.invalidPort");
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

  function chooseHost(host: string) {
    if (host === NO_HOST) {
      void run(() => bridge.saveLanConfig({ host: "", enabled: false }));
      return;
    }
    void run(() => bridge.saveLanConfig({ host, enabled: true }));
  }

  function copyLink(url: string) {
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
  .remote-access {
    --remote-control-width: 22rem;
    outline: none;
  }
  .remote-form,
  .remote-section {
    display: grid;
    gap: 12px;
  }
  .remote-section-desc {
    margin: 0;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  .remote-subblock {
    display: grid;
    gap: 10px;
    scroll-margin-block-start: 16px;
    outline: none;
  }
  .remote-subblock-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px;
  }
  .remote-subblock-title-row {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .remote-subblock-header h3 {
    margin: 0;
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 600;
  }
  .remote-subblock-divider {
    margin: 2px 0;
    border: 0;
    border-top: 1px solid hsl(var(--border));
  }
  .access-status-badge {
    display: inline-flex;
    align-items: center;
    padding: 1px 6px;
    border-radius: 4px;
    background: hsl(var(--muted));
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    line-height: var(--line-height-micro);
    font-weight: 500;
  }
  .access-status-badge[data-status="listening"],
  .access-status-badge[data-status="connected"] {
    background: hsl(var(--success) / 0.14);
    color: hsl(var(--success));
  }
  .access-status-badge[data-status="connecting"] {
    background: hsl(var(--warning) / 0.16);
    color: hsl(var(--warning));
  }
  .access-status-badge[data-status="error"],
  .access-status-badge[data-status="auth_error"] {
    background: hsl(var(--destructive) / 0.12);
    color: hsl(var(--destructive));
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
  .gate-url-row {
    display: grid;
    grid-template-columns: minmax(0, var(--remote-control-width)) auto;
    justify-content: start;
    align-items: center;
    gap: 8px 12px;
  }
  .remote-form label {
    margin: 0;
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 400;
  }
  .remote-section .field-error {
    margin: 0;
  }
  .remote-text-link {
    display: inline-flex;
    align-items: center;
    padding: 2px 6px;
    margin-inline: -6px;
    border: 0;
    border-radius: 4px;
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
    opacity: 0.5;
    cursor: not-allowed;
  }
  @media (hover: none), (pointer: coarse) {
    .remote-text-link {
      min-height: 38px;
      padding: 6px 8px;
      margin-inline: -8px;
    }
  }
  @media (max-width: 720px) {
    .lan-controls-row,
    .gate-url-row {
      grid-template-columns: minmax(0, 1fr);
    }
    .lan-port-row {
      grid-template-columns: minmax(0, 7.5rem) auto;
    }
  }
</style>
