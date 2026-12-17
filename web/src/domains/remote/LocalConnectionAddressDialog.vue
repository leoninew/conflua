<template>
  <AppDialog
    :open="open"
    :busy="false"
    :title="t('remoteAccess.localAddressesTitle')"
    content-class="local-address-dialog"
    @close="emit('close')"
  >
    <AppLoading v-if="loading && !bridge.snapshot.value" class="local-address-loading">
      {{ t("common.loading") }}
    </AppLoading>

    <div v-else class="local-address-body">
      <div class="local-address-group">
        <div class="local-address-device" :title="localDisplayName">
          <AppIcon name="monitor" class="local-address-device-icon" />
          <span class="local-address-device-name">{{ localDisplayName }}</span>
        </div>

        <ul class="local-address-endpoints" :aria-label="localDisplayName">
          <li class="local-address-endpoint">
            <div class="local-address-endpoint-row">
              <AppIcon
                name="network"
                class="local-address-endpoint-icon"
                :title="t('remoteAccess.lanTitle')"
              />
              <span
                v-if="resolved.lan.url"
                class="local-address-endpoint-url"
                :title="resolved.lan.url"
              >
                {{ resolved.lan.url }}
              </span>
              <span v-else class="local-address-endpoint-empty" :title="lanUnavailableMessage">
                {{ lanUnavailableMessage }}
              </span>
              <span
                class="device-live-status local-address-live-status"
                :data-status="resolved.lan.liveState"
                :title="lanStatusTooltip"
              >
                <span class="device-status-dot" :data-status="resolved.lan.liveState" />
                <span class="device-live-status-label">{{ lanStatusLabel }}</span>
              </span>
              <div class="local-address-copy-slot">
                <button
                  v-if="hasBothQrChannels"
                  type="button"
                  class="icon-button local-address-qr-toggle"
                  :class="{ 'is-active': activeQrChannel === 'lan' }"
                  :aria-label="
                    t('remoteAccess.qrShowChannel', { channel: t('remoteAccess.lanTitle') })
                  "
                  :title="t('remoteAccess.qrShowChannel', { channel: t('remoteAccess.lanTitle') })"
                  :aria-pressed="activeQrChannel === 'lan'"
                  @click="selectQrChannel('lan')"
                >
                  <AppIcon name="qr-code" />
                </button>
                <button
                  v-if="resolved.lan.url"
                  type="button"
                  class="icon-button local-address-copy"
                  :class="{ 'is-copied': copiedUrl === resolved.lan.url }"
                  :title="
                    t(copiedUrl === resolved.lan.url ? 'remoteAccess.copied' : 'remoteAccess.copy')
                  "
                  :aria-label="
                    t('remoteAccess.localAddressesCopyChannel', {
                      channel: t('remoteAccess.lanTitle'),
                    })
                  "
                  @click="copyAddress(resolved.lan.url)"
                >
                  <AppIcon :name="copiedUrl === resolved.lan.url ? 'check' : 'copy'" />
                </button>
              </div>
            </div>
            <p v-if="resolved.lan.error" class="field-error local-address-error" role="alert">
              {{ resolved.lan.error }}
            </p>
          </li>

          <li class="local-address-endpoint">
            <div class="local-address-endpoint-row">
              <AppIcon
                name="globe"
                class="local-address-endpoint-icon"
                :title="t('gateways.relayTitle')"
              />
              <span
                v-if="resolved.gate.url"
                class="local-address-endpoint-url"
                :title="resolved.gate.url"
              >
                {{ resolved.gate.url }}
              </span>
              <span v-else class="local-address-endpoint-empty" :title="gateUnavailableMessage">
                {{ gateUnavailableMessage }}
              </span>
              <span
                class="device-live-status local-address-live-status"
                :data-status="resolved.gate.liveState"
                :title="gateStatusTooltip"
                :aria-busy="resolved.gate.liveState === 'connecting' || undefined"
              >
                <AppSpinner
                  v-if="resolved.gate.liveState === 'connecting'"
                  class="device-status-spinner"
                />
                <span v-else class="device-status-dot" :data-status="resolved.gate.liveState" />
                <span class="device-live-status-label">{{ gateStatusLabel }}</span>
              </span>
              <div class="local-address-copy-slot">
                <button
                  v-if="hasBothQrChannels"
                  type="button"
                  class="icon-button local-address-qr-toggle"
                  :class="{ 'is-active': activeQrChannel === 'gate' }"
                  :aria-label="
                    t('remoteAccess.qrShowChannel', { channel: t('gateways.relayTitle') })
                  "
                  :title="t('remoteAccess.qrShowChannel', { channel: t('gateways.relayTitle') })"
                  :aria-pressed="activeQrChannel === 'gate'"
                  @click="selectQrChannel('gate')"
                >
                  <AppIcon name="qr-code" />
                </button>
                <button
                  v-if="resolved.gate.url"
                  type="button"
                  class="icon-button local-address-copy"
                  :class="{ 'is-copied': copiedUrl === resolved.gate.url }"
                  :title="
                    t(copiedUrl === resolved.gate.url ? 'remoteAccess.copied' : 'remoteAccess.copy')
                  "
                  :aria-label="
                    t('remoteAccess.localAddressesCopyChannel', {
                      channel: t('gateways.relayTitle'),
                    })
                  "
                  @click="copyAddress(resolved.gate.url)"
                >
                  <AppIcon :name="copiedUrl === resolved.gate.url ? 'check' : 'copy'" />
                </button>
              </div>
            </div>
            <p v-if="resolved.gate.error" class="field-error local-address-error" role="alert">
              {{ resolved.gate.error }}
            </p>
          </li>
        </ul>
      </div>

      <section
        v-if="activeQrUrl && activeQrChannel"
        class="local-address-qr-card"
        :aria-label="t('remoteAccess.qrTitle')"
      >
        <div class="local-address-qr-header">
          <span class="local-address-qr-title">{{ t("remoteAccess.qrTitle") }}</span>
          <div
            v-if="hasBothQrChannels"
            class="local-address-qr-tabs"
            role="group"
            :aria-label="t('remoteAccess.qrTitle')"
          >
            <button
              type="button"
              class="local-address-qr-tab"
              :class="{ 'is-active': activeQrChannel === 'lan' }"
              :aria-pressed="activeQrChannel === 'lan'"
              @click="selectQrChannel('lan')"
            >
              {{ t("remoteAccess.lanTitle") }}
            </button>
            <button
              type="button"
              class="local-address-qr-tab"
              :class="{ 'is-active': activeQrChannel === 'gate' }"
              :aria-pressed="activeQrChannel === 'gate'"
              @click="selectQrChannel('gate')"
            >
              {{ t("gateways.relayTitle") }}
            </button>
          </div>
        </div>
        <div class="local-address-qr-body">
          <QrCodeSvg
            :value="activeQrUrl"
            :label="t('remoteAccess.qrAriaLabel', { channel: activeQrChannelLabel })"
          />
          <div class="local-address-qr-meta">
            <span class="local-address-qr-channel">{{ activeQrChannelLabel }}</span>
            <p class="local-address-qr-url" :title="activeQrUrl">{{ activeQrUrl }}</p>
            <p class="local-address-qr-hint">{{ t("remoteAccess.qrHint") }}</p>
          </div>
        </div>
      </section>

      <p v-if="bridge.error.value" class="field-error local-address-error" role="alert">
        {{ bridge.error.value }}
      </p>

      <footer class="local-address-footer">
        <button type="button" class="remote-text-link" @click="openConnectionSettings">
          <span>{{ t("remoteAccess.localAddressesOpenSettings") }}</span>
        </button>
      </footer>
    </div>
  </AppDialog>
</template>

<script setup lang="ts">
  import { computed, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";
  import { useRouter } from "vue-router";

  import AppDialog from "@/components/AppDialog.vue";
  import AppIcon from "@/components/AppIcon.vue";
  import AppLoading from "@/components/AppLoading.vue";
  import AppSpinner from "@/components/AppSpinner.vue";
  import QrCodeSvg from "@/components/QrCodeSvg.vue";
  import { resolveLocalConnectionAddresses } from "@/domains/remote/localConnectionAddresses";
  import { useTimedCopy } from "@/domains/settings/useSettingsCardHelpers";
  import { useRemoteAccessBridge } from "@/services/remoteAccessBridge";
  import { useToastsStore } from "@/stores/toasts";

  const props = defineProps<{
    open: boolean;
    localLabel?: string;
  }>();
  const emit = defineEmits<{ close: [] }>();

  const { t } = useI18n();
  const router = useRouter();
  const bridge = useRemoteAccessBridge();
  const toasts = useToastsStore();
  const { copiedValue: copiedUrl, copy: copyTimedValue } = useTimedCopy();

  type QrChannel = "lan" | "gate";

  const loading = ref(false);
  const selectedQrChannel = ref<QrChannel>();

  const localDisplayName = computed(() => props.localLabel?.trim() || t("peers.local"));
  const resolved = computed(() => resolveLocalConnectionAddresses(bridge.snapshot.value));

  const hasBothQrChannels = computed(() =>
    Boolean(resolved.value.lan.url && resolved.value.gate.url),
  );

  const preferredQrChannel = computed<QrChannel | undefined>(() => {
    if (resolved.value.lan.url && resolved.value.lan.liveState === "online") {
      return "lan";
    }
    if (resolved.value.gate.url && resolved.value.gate.liveState === "online") {
      return "gate";
    }
    if (resolved.value.lan.url) {
      return "lan";
    }
    if (resolved.value.gate.url) {
      return "gate";
    }
    return undefined;
  });

  const activeQrChannel = computed<QrChannel | undefined>(() => {
    if (selectedQrChannel.value === "lan" && resolved.value.lan.url) {
      return "lan";
    }
    if (selectedQrChannel.value === "gate" && resolved.value.gate.url) {
      return "gate";
    }
    return preferredQrChannel.value;
  });

  const activeQrUrl = computed(() => {
    if (activeQrChannel.value === "lan") {
      return resolved.value.lan.url;
    }
    if (activeQrChannel.value === "gate") {
      return resolved.value.gate.url;
    }
    return undefined;
  });

  const activeQrChannelLabel = computed(() =>
    activeQrChannel.value === "gate" ? t("gateways.relayTitle") : t("remoteAccess.lanTitle"),
  );

  function selectQrChannel(channel: QrChannel): void {
    selectedQrChannel.value = channel;
  }

  const lanUnavailableMessage = computed(() => {
    switch (resolved.value.lan.unavailableReason) {
      case "disabled":
        return t("remoteAccess.localAddressesLanDisabled");
      case "no_adapter":
        return t("remoteAccess.localAddressesLanNoAdapter");
      case "not_listening":
        return t("remoteAccess.localAddressesLanNotListening");
      case "error":
        return t("remoteAccess.localAddressesLanError");
      default:
        return "";
    }
  });

  const gateUnavailableMessage = computed(() => {
    switch (resolved.value.gate.unavailableReason) {
      case "disabled":
        return t("remoteAccess.localAddressesGateDisabled");
      case "unconfigured":
        return t("remoteAccess.localAddressesGateUnconfigured");
      default:
        return "";
    }
  });

  const lanStatusLabel = computed(() => {
    if (resolved.value.lan.liveState === "online") {
      return t("peers.liveStatus.online");
    }
    if (resolved.value.lan.unavailableReason === "no_adapter") {
      return t("peers.liveStatus.offline");
    }
    return t(`remoteAccess.status.${resolved.value.lan.status}`);
  });

  const lanStatusTooltip = computed(() => t(`remoteAccess.status.${resolved.value.lan.status}`));

  const gateStatusLabel = computed(() => {
    if (resolved.value.gate.liveState === "online") {
      return t("peers.liveStatus.online");
    }
    if (resolved.value.gate.status === "disconnected") {
      return t("peers.liveStatus.offline");
    }
    return t(`remoteAccess.status.${resolved.value.gate.status}`);
  });

  const gateStatusTooltip = computed(() => t(`remoteAccess.status.${resolved.value.gate.status}`));

  async function refreshSnapshot(): Promise<void> {
    const showLoading = bridge.snapshot.value === null;
    if (showLoading) {
      loading.value = true;
    }
    try {
      await bridge.refresh(true);
    } finally {
      loading.value = false;
    }
  }

  watch(
    () => props.open,
    (open) => {
      if (open) {
        selectedQrChannel.value = undefined;
        void refreshSnapshot();
      }
    },
    { immediate: true },
  );

  async function copyAddress(url: string): Promise<void> {
    try {
      await copyTimedValue(url);
      toasts.success({ key: "remoteAccess.copied" });
    } catch {
      toasts.error({ key: "remoteAccess.copyFailed" });
    }
  }

  function openConnectionSettings(): void {
    emit("close");
    void router.push({ name: "preferences", hash: "#settings-remote-lan" });
  }
</script>

<style scoped>
  :global(.app-dialog.local-address-dialog) {
    width: min(500px, calc(100vw - 32px));
  }
  .local-address-loading {
    min-height: 84px;
  }
  .local-address-body {
    display: grid;
    gap: 14px;
  }
  .local-address-group {
    display: grid;
    gap: 4px;
    min-width: 0;
  }
  .local-address-device {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    padding: 2px 4px;
    color: hsl(var(--foreground));
  }
  .local-address-device-icon {
    flex: none;
    width: 16px;
    height: 16px;
    color: hsl(var(--muted-foreground));
  }
  .local-address-device-name {
    flex: 1 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 400;
  }
  .local-address-endpoints {
    display: grid;
    gap: 4px;
    margin: 0 0 0 11px;
    padding: 0 0 0 10px;
    list-style: none;
    border-left: 1px solid hsl(var(--border) / 0.75);
  }
  .local-address-endpoint {
    display: grid;
    gap: 4px;
    min-width: 0;
  }
  .local-address-endpoint-row {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    min-height: 34px;
    padding: 2px 2px 2px 6px;
    border-radius: var(--radius-sm);
    transition: background-color 120ms ease;
  }
  .local-address-endpoint-row:hover {
    background: hsl(var(--muted) / 0.65);
  }
  .local-address-endpoint-icon {
    flex: none;
    width: 16px;
    height: 16px;
    color: hsl(var(--muted-foreground));
  }
  .local-address-endpoint-url {
    flex: 1 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 400;
    color: hsl(var(--foreground));
  }
  .local-address-endpoint-empty {
    flex: 1 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 400;
    color: hsl(var(--muted-foreground));
  }
  .local-address-live-status[data-status="error"] {
    color: hsl(var(--destructive));
  }
  .local-address-live-status .device-status-dot[data-status="error"] {
    background: hsl(var(--destructive));
    box-shadow: 0 0 0 2px hsl(var(--destructive) / 0.18);
  }
  .local-address-copy-slot {
    display: inline-flex;
    align-items: center;
    justify-content: flex-end;
    gap: 2px;
    flex: none;
    min-width: 28px;
    height: 28px;
  }
  .local-address-copy,
  .local-address-qr-toggle {
    width: 28px;
    height: 28px;
    color: hsl(var(--muted-foreground));
  }
  .local-address-copy:hover,
  .local-address-qr-toggle:hover {
    color: hsl(var(--foreground));
  }
  .local-address-copy.is-copied,
  .local-address-qr-toggle.is-active {
    color: hsl(var(--primary));
  }
  .local-address-copy :deep(svg),
  .local-address-qr-toggle :deep(svg) {
    width: 16px;
    height: 16px;
  }
  .local-address-qr-card {
    display: grid;
    gap: 12px;
    padding: 12px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-md);
    background: hsl(var(--muted) / 0.35);
  }
  .local-address-qr-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: wrap;
  }
  .local-address-qr-title {
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 500;
    color: hsl(var(--foreground));
  }
  .local-address-qr-tabs {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    padding: 2px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--background));
  }
  .local-address-qr-tab {
    padding: 2px 10px;
    border-radius: var(--radius-xs);
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    color: hsl(var(--muted-foreground));
    cursor: pointer;
    transition:
      background-color 120ms ease,
      color 120ms ease;
  }
  .local-address-qr-tab:hover {
    color: hsl(var(--foreground));
  }
  .local-address-qr-tab.is-active {
    background: hsl(var(--primary) / 0.12);
    color: hsl(var(--primary));
    font-weight: 500;
  }
  .local-address-qr-body {
    display: flex;
    align-items: center;
    gap: 14px;
    min-width: 0;
  }
  .local-address-qr-meta {
    display: grid;
    gap: 6px;
    min-width: 0;
    flex: 1 1 auto;
  }
  .local-address-qr-channel {
    display: inline-flex;
    align-items: center;
    width: fit-content;
    padding: 1px 8px;
    border: 1px solid hsl(var(--border));
    border-radius: 999px;
    font-size: 11px;
    line-height: 1.5;
    color: hsl(var(--muted-foreground));
    background: hsl(var(--background));
  }
  .local-address-qr-url {
    margin: 0;
    font-family: var(--font-mono, ui-monospace, SFMono-Regular, Menlo, monospace);
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    color: hsl(var(--foreground));
    overflow-wrap: anywhere;
  }
  .local-address-qr-hint {
    margin: 0;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    color: hsl(var(--muted-foreground));
  }
  .local-address-error {
    margin: 0 0 0 30px;
  }
  .local-address-footer {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    margin-top: 4px;
  }
  @media (max-width: 480px) {
    .local-address-qr-body {
      flex-direction: column;
      align-items: flex-start;
    }
  }
  @media (hover: none), (pointer: coarse) {
    .local-address-endpoint-row {
      min-height: 40px;
    }
    .local-address-copy-slot,
    .local-address-copy,
    .local-address-qr-toggle {
      min-width: 36px;
      height: 36px;
    }
    .local-address-copy,
    .local-address-qr-toggle {
      width: 36px;
    }
  }
</style>
