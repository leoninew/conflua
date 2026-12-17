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
      <section class="local-address-qr-card" :aria-label="t('remoteAccess.qrTitle')">
        <div class="local-address-qr-header">
          <span class="local-address-qr-title">{{ t("remoteAccess.qrTitle") }}</span>
          <div class="local-address-qr-tabs" role="group" :aria-label="t('remoteAccess.qrTitle')">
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

        <div class="local-address-qr-body" :class="{ 'is-empty': !activeQrUrl }">
          <QrCodeSvg
            v-if="activeQrUrl"
            :value="activeQrUrl"
            :label="t('remoteAccess.qrAriaLabel', { channel: activeQrChannelLabel })"
          />
          <div class="local-address-qr-meta">
            <div class="local-address-qr-status-row">
              <span
                class="device-live-status local-address-live-status"
                :data-status="activeChannelState.liveState"
                :title="activeStatusTooltip"
                :aria-busy="activeChannelState.liveState === 'connecting' || undefined"
              >
                <AppSpinner
                  v-if="activeChannelState.liveState === 'connecting'"
                  class="device-status-spinner"
                />
                <span
                  v-else
                  class="device-status-dot"
                  :data-status="activeChannelState.liveState"
                />
                <span class="device-live-status-label">{{ activeStatusLabel }}</span>
              </span>
              <button
                v-if="activeQrUrl"
                type="button"
                class="icon-button local-address-copy"
                :class="{ 'is-copied': copiedUrl === activeQrUrl }"
                :title="t(copiedUrl === activeQrUrl ? 'remoteAccess.copied' : 'remoteAccess.copy')"
                :aria-label="
                  t('remoteAccess.localAddressesCopyChannel', {
                    channel: activeQrChannelLabel,
                  })
                "
                @click="copyAddress(activeQrUrl)"
              >
                <AppIcon :name="copiedUrl === activeQrUrl ? 'check' : 'copy'" />
              </button>
            </div>
            <p v-if="activeQrUrl" class="local-address-qr-url" :title="activeQrUrl">
              {{ activeQrUrl }}
            </p>
            <p
              v-else-if="activeUnavailableMessage"
              class="local-address-qr-empty"
              :title="activeUnavailableMessage"
            >
              {{ activeUnavailableMessage }}
            </p>
            <p
              v-if="activeChannelState.error"
              class="field-error local-address-channel-error"
              role="alert"
            >
              {{ activeChannelState.error }}
            </p>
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

  const resolved = computed(() => resolveLocalConnectionAddresses(bridge.snapshot.value));

  const preferredQrChannel = computed<QrChannel>(() => {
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
    return "lan";
  });

  const activeQrChannel = computed<QrChannel>(
    () => selectedQrChannel.value ?? preferredQrChannel.value,
  );

  const activeChannelState = computed(() =>
    activeQrChannel.value === "gate" ? resolved.value.gate : resolved.value.lan,
  );

  const activeQrUrl = computed(() => activeChannelState.value.url);

  const activeQrChannelLabel = computed(() =>
    activeQrChannel.value === "gate" ? t("gateways.relayTitle") : t("remoteAccess.lanTitle"),
  );

  const activeUnavailableMessage = computed(() => {
    if (activeQrChannel.value === "gate") {
      switch (resolved.value.gate.unavailableReason) {
        case "disabled":
          return t("remoteAccess.localAddressesGateDisabled");
        case "unconfigured":
          return t("remoteAccess.localAddressesGateUnconfigured");
        default:
          return "";
      }
    }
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

  const activeStatusLabel = computed(() => {
    if (activeQrChannel.value === "gate") {
      if (resolved.value.gate.liveState === "online") {
        return t("peers.liveStatus.online");
      }
      if (resolved.value.gate.status === "disconnected") {
        return t("peers.liveStatus.offline");
      }
      return t(`remoteAccess.status.${resolved.value.gate.status}`);
    }
    if (resolved.value.lan.liveState === "online") {
      return t("peers.liveStatus.online");
    }
    if (resolved.value.lan.unavailableReason === "no_adapter") {
      return t("peers.liveStatus.offline");
    }
    return t(`remoteAccess.status.${resolved.value.lan.status}`);
  });

  const activeStatusTooltip = computed(() =>
    t(`remoteAccess.status.${activeChannelState.value.status}`),
  );

  function selectQrChannel(channel: QrChannel): void {
    selectedQrChannel.value = channel;
  }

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
  .local-address-qr-body.is-empty {
    align-items: flex-start;
  }
  .local-address-qr-meta {
    display: grid;
    gap: 8px;
    min-width: 0;
    flex: 1 1 auto;
  }
  .local-address-qr-status-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    min-width: 0;
  }
  .local-address-live-status[data-status="error"] {
    color: hsl(var(--destructive));
  }
  .local-address-live-status .device-status-dot[data-status="error"] {
    background: hsl(var(--destructive));
    box-shadow: 0 0 0 2px hsl(var(--destructive) / 0.18);
  }
  .local-address-copy {
    flex: none;
    width: 28px;
    height: 28px;
    color: hsl(var(--muted-foreground));
  }
  .local-address-copy:hover {
    color: hsl(var(--foreground));
  }
  .local-address-copy.is-copied {
    color: hsl(var(--primary));
  }
  .local-address-copy :deep(svg) {
    width: 16px;
    height: 16px;
  }
  .local-address-qr-url {
    margin: 0;
    font-family: var(--font-mono, ui-monospace, SFMono-Regular, Menlo, monospace);
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    color: hsl(var(--foreground));
    overflow-wrap: anywhere;
  }
  .local-address-qr-empty {
    margin: 0;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    color: hsl(var(--muted-foreground));
  }
  .local-address-channel-error,
  .local-address-error {
    margin: 0;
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
    .local-address-qr-meta {
      width: 100%;
    }
  }
  @media (hover: none), (pointer: coarse) {
    .local-address-copy {
      width: 36px;
      height: 36px;
    }
  }
</style>
