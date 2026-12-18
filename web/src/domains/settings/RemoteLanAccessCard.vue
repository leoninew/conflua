<template>
  <SettingsCard
    v-if="bridge.available.value && lan"
    :title="t('remoteAccess.lanTitle')"
    section-id="settings-remote-lan"
  >
    <template #titleSuffix>
      <span v-if="lan.status === 'error'" class="status-badge" data-tone="danger">
        {{ t("remoteAccess.status.error") }}
      </span>
    </template>
    <template #actions>
      <div class="remote-header-actions">
        <form class="lan-port-inline" novalidate @submit.prevent="flushPortSave">
          <label for="remote-lan-port" class="lan-port-label">
            {{ t("remoteAccess.lanPort") }}
          </label>
          <div class="lan-port-input-wrap">
            <AppInput
              id="remote-lan-port"
              v-model="lanPort"
              inputmode="numeric"
              :clearable="false"
              :disabled="busy"
              :invalid="Boolean(portError)"
              :aria-describedby="portError ? 'remote-port-error' : undefined"
              @update:model-value="schedulePortSave"
              @blur="flushPortSave"
            />
          </div>
        </form>
        <button
          type="button"
          class="remote-text-link"
          :disabled="busy || refreshingAdapters"
          @click="refreshAdapters"
        >
          <AppIcon name="refresh" :class="{ 'is-spinning': refreshingAdapters }" />
          <span>{{ t("remoteAccess.refreshAdapters") }}</span>
        </button>
      </div>
    </template>

    <div class="remote-section">
      <p v-if="portError" id="remote-port-error" class="field-error" role="alert">
        {{ portError }}
      </p>

      <p v-if="!hasAnyAdapters" class="remote-empty-text">
        {{ t("remoteAccess.lanNoAdapters") }}
      </p>

      <template v-else>
        <ul
          v-if="visibleOnlineAdapters.length > 0 || offlineAdapters.length > 0"
          class="entity-card-list"
          :aria-label="t('remoteAccess.lanTitle')"
        >
          <li
            v-for="row in visibleOnlineAdapters"
            :key="row.key"
            class="entity-card lan-adapter-card"
            :class="{ 'is-active': row.enabled && row.listening }"
            :data-adapter-key="row.key"
          >
            <div class="lan-adapter-row">
              <div class="lan-adapter-main">
                <AppIcon name="network" class="entity-card-icon" />
                <span class="entity-card-meta">
                  <span class="entity-card-name-row">
                    <span class="entity-card-name" :title="row.displayName">{{
                      row.displayName
                    }}</span>
                    <span v-if="row.isVirtual" class="status-badge">
                      {{ t("remoteAccess.lanVirtualTag") }}
                    </span>
                  </span>
                  <span class="entity-card-subtitle" :title="row.url || row.host">
                    {{ row.url || row.host }}
                  </span>
                </span>
              </div>
              <div class="entity-card-actions lan-adapter-actions">
                <template v-if="row.enabled && row.listening && row.url">
                  <QrCodeHoverTooltip
                    :value="!busy ? row.url : null"
                    :label="t('remoteAccess.qrAriaLabel', { channel: row.displayName || row.host })"
                  >
                    <button
                      type="button"
                      class="icon-button lan-adapter-qr-trigger"
                      :disabled="busy"
                      :aria-label="
                        t('remoteAccess.qrAriaLabel', { channel: row.displayName || row.host })
                      "
                      @click.stop
                    >
                      <AppIcon name="qr-code" />
                    </button>
                  </QrCodeHoverTooltip>
                  <button
                    type="button"
                    class="icon-button lan-adapter-copy"
                    :disabled="busy"
                    :aria-label="
                      t(copied === row.url ? 'remoteAccess.copied' : 'remoteAccess.copy')
                    "
                    :title="t(copied === row.url ? 'remoteAccess.copied' : 'remoteAccess.copy')"
                    @click="copyLink(row.url)"
                  >
                    <AppIcon :name="copied === row.url ? 'check' : 'copy'" />
                  </button>
                </template>
                <SwitchRoot
                  :model-value="row.enabled"
                  class="app-switch"
                  :disabled="busy"
                  :aria-label="
                    t('remoteAccess.lanToggleAdapter', { name: row.displayName || row.host })
                  "
                  @update:model-value="(next) => toggleAdapter(row.interfaceName, Boolean(next))"
                >
                  <SwitchThumb class="app-switch-thumb" />
                </SwitchRoot>
              </div>
            </div>
            <p v-if="row.error" class="field-error lan-adapter-error" role="alert">
              {{ row.error }}
            </p>
          </li>

          <li
            v-for="row in offlineAdapters"
            :key="row.key"
            class="entity-card lan-adapter-card is-offline"
            :data-adapter-key="row.key"
          >
            <div class="lan-adapter-row">
              <div class="lan-adapter-main">
                <AppIcon name="network" class="entity-card-icon" />
                <span class="entity-card-meta">
                  <span class="entity-card-name-row">
                    <span class="entity-card-name" :title="row.displayName">{{
                      row.displayName
                    }}</span>
                  </span>
                  <span class="entity-card-subtitle">{{
                    t("remoteAccess.lanAdapterOffline")
                  }}</span>
                </span>
              </div>
              <div class="entity-card-actions lan-adapter-actions">
                <SwitchRoot
                  :model-value="true"
                  class="app-switch"
                  :disabled="busy"
                  :aria-label="t('remoteAccess.lanToggleAdapter', { name: row.displayName })"
                  @update:model-value="(next) => toggleAdapter(row.interfaceName, Boolean(next))"
                >
                  <SwitchThumb class="app-switch-thumb" />
                </SwitchRoot>
              </div>
            </div>
          </li>
        </ul>

        <div v-if="collapsedVirtualAdapters.length > 0" class="lan-virtual-toggle-row">
          <button
            type="button"
            class="entity-card-collapse-toggle"
            :aria-expanded="showVirtual ? 'true' : 'false'"
            @click="showVirtual = !showVirtual"
          >
            <AppIcon
              :name="showVirtual ? 'chevron-down' : 'chevron'"
              class="entity-card-collapse-chevron"
            />
            <span>{{
              showVirtual
                ? t("remoteAccess.lanHideVirtual")
                : t("remoteAccess.lanShowVirtual", { count: collapsedVirtualAdapters.length })
            }}</span>
          </button>
        </div>
      </template>

      <p v-if="showGlobalLanError" class="field-error" role="alert">{{ lan.lastError }}</p>
      <p v-if="actionError" class="field-error" role="alert">{{ actionError }}</p>
    </div>
  </SettingsCard>
</template>

<script setup lang="ts">
  import { SwitchRoot, SwitchThumb } from "reka-ui";
  import { computed, onBeforeUnmount, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";

  import AppIcon from "@/components/AppIcon.vue";
  import AppInput from "@/components/AppInput.vue";
  import QrCodeHoverTooltip from "@/components/QrCodeHoverTooltip.vue";
  import SettingsCard from "@/domains/settings/SettingsCard.vue";
  import { useAsyncCardAction, useTimedCopy } from "@/domains/settings/useSettingsCardHelpers";
  import { useRemoteAccessBridge } from "@/services/remoteAccessBridge";
  import { useToastsStore } from "@/stores/toasts";

  interface OnlineAdapterRow {
    kind: "online";
    key: string;
    interfaceName: string;
    displayName: string;
    host: string;
    url: string;
    enabled: boolean;
    listening: boolean;
    isVirtual: boolean;
    error: string | null;
  }

  interface OfflineAdapterRow {
    kind: "offline";
    key: string;
    interfaceName: string;
    displayName: string;
  }

  const { t } = useI18n();
  const bridge = useRemoteAccessBridge();
  const toasts = useToastsStore();

  const refreshingAdapters = ref(false);
  const showVirtual = ref(false);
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

  const onlineAdapters = computed<OnlineAdapterRow[]>(() => {
    const lanState = lan.value;
    if (!lanState) {
      return [];
    }
    return lanState.addresses.map((addr) => {
      const interfaceName = (addr.label || addr.host).trim();
      const enabled =
        typeof addr.enabled === "boolean"
          ? addr.enabled
          : Boolean(
              lanState.enabled && lanState.selectedHost && addr.host === lanState.selectedHost,
            );
      const listening =
        typeof addr.listening === "boolean"
          ? addr.listening
          : Boolean(enabled && lanState.status === "listening");
      return {
        kind: "online",
        key: `online:${interfaceName.toLowerCase()}:${addr.host}`,
        interfaceName,
        displayName: addr.label || addr.host,
        host: addr.host,
        url: addr.url ? addr.url.replace(/\/+$/, "") : "",
        enabled,
        listening,
        isVirtual: Boolean(addr.isVirtual),
        error: addr.error?.trim() ? addr.error.trim() : null,
      };
    });
  });

  const offlineAdapters = computed<OfflineAdapterRow[]>(() => {
    const enabledNames = lan.value?.enabledInterfaces ?? [];
    if (enabledNames.length === 0) {
      return [];
    }
    const onlineKeys = new Set(
      onlineAdapters.value
        .flatMap((row) => [row.interfaceName.toLowerCase(), row.host.toLowerCase()])
        .filter(Boolean),
    );
    const seen = new Set<string>();
    const result: OfflineAdapterRow[] = [];
    for (const rawName of enabledNames) {
      const trimmed = rawName.trim();
      if (!trimmed) {
        continue;
      }
      const lower = trimmed.toLowerCase();
      if (onlineKeys.has(lower) || seen.has(lower)) {
        continue;
      }
      seen.add(lower);
      result.push({
        kind: "offline",
        key: `offline:${lower}`,
        interfaceName: trimmed,
        displayName: trimmed,
      });
    }
    return result;
  });

  const primaryOnlineAdapters = computed(() =>
    onlineAdapters.value.filter((row) => !row.isVirtual || row.enabled),
  );
  const collapsedVirtualAdapters = computed(() =>
    onlineAdapters.value.filter((row) => row.isVirtual && !row.enabled),
  );
  const visibleOnlineAdapters = computed(() =>
    showVirtual.value
      ? [...primaryOnlineAdapters.value, ...collapsedVirtualAdapters.value]
      : primaryOnlineAdapters.value,
  );
  const hasAnyAdapters = computed(
    () =>
      primaryOnlineAdapters.value.length > 0 ||
      offlineAdapters.value.length > 0 ||
      collapsedVirtualAdapters.value.length > 0,
  );
  const showGlobalLanError = computed(() => {
    const msg = lan.value?.lastError?.trim();
    if (!msg) {
      return false;
    }
    return !onlineAdapters.value.some((row) => row.error === msg);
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

  function currentEnabledInterfaces(): string[] {
    const lanState = lan.value;
    if (!lanState) {
      return [];
    }
    if (Array.isArray(lanState.enabledInterfaces)) {
      return lanState.enabledInterfaces.map((item) => item.trim()).filter(Boolean);
    }
    return onlineAdapters.value.filter((row) => row.enabled).map((row) => row.interfaceName);
  }

  function toggleAdapter(interfaceName: string, enable: boolean): void {
    if (busy.value) {
      return;
    }
    const target = interfaceName.trim();
    if (!target) {
      return;
    }
    const targetLower = target.toLowerCase();
    const existing = currentEnabledInterfaces();
    const nextInterfaces = enable
      ? existing.some((item) => item.toLowerCase() === targetLower)
        ? existing
        : [...existing, target]
      : existing.filter((item) => item.toLowerCase() !== targetLower);

    void run(() =>
      bridge.saveLanConfig({
        interfaces: nextInterfaces,
        enabled: nextInterfaces.length > 0,
      }),
    );
  }

  async function copyLink(url: string): Promise<void> {
    if (!url) {
      return;
    }
    try {
      await copyTimedValue(url);
      toasts.success({ key: "remoteAccess.copied" });
    } catch {
      toasts.error({ key: "remoteAccess.copyFailed" });
    }
  }

  defineExpose({
    lanPort,
    portError,
    showVirtual,
    toggleAdapter,
    flushPortSave,
    copyLink,
  });
</script>

<style scoped>
  .remote-section {
    display: grid;
    gap: 10px;
  }
  .remote-header-actions {
    display: inline-flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 12px;
  }
  .lan-port-inline {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .lan-port-label {
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    white-space: nowrap;
  }
  .lan-port-input-wrap {
    width: 5rem;
  }
  .lan-port-input-wrap :deep(.app-input-control) {
    min-height: 28px;
    padding: 2px 8px;
    font-variant-numeric: tabular-nums;
  }
  .remote-empty-text {
    margin: 0;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  .lan-adapter-card {
    display: grid;
    gap: 6px;
    padding: 8px 12px;
  }
  .lan-adapter-card.is-offline {
    opacity: 0.72;
  }
  .lan-adapter-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    min-width: 0;
    min-height: 40px;
  }
  .lan-adapter-main {
    display: flex;
    align-items: center;
    gap: 10px;
    flex: 1 1 auto;
    min-width: 0;
  }
  .lan-adapter-actions {
    gap: 6px;
  }
  .lan-adapter-qr-trigger,
  .lan-adapter-copy {
    width: 30px;
    height: 30px;
    color: hsl(var(--muted-foreground));
  }
  .lan-adapter-qr-trigger :deep(svg),
  .lan-adapter-copy :deep(svg) {
    width: 16px;
    height: 16px;
  }
  .lan-adapter-error {
    margin: 0;
    padding-left: 26px;
  }
  .lan-virtual-toggle-row {
    display: flex;
    align-items: center;
  }
  .remote-header-actions :deep(.is-spinning) {
    animation: lan-refresh-spin 900ms linear infinite;
  }
  @keyframes lan-refresh-spin {
    from {
      transform: rotate(0deg);
    }
    to {
      transform: rotate(360deg);
    }
  }
  .remote-section .field-error {
    margin: 0;
  }
  @media (hover: none), (pointer: coarse) {
    .lan-adapter-qr-trigger,
    .lan-adapter-copy {
      width: 36px;
      height: 36px;
    }
  }
</style>
