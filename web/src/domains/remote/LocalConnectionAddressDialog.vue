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

  const loading = ref(false);

  const localDisplayName = computed(() => props.localLabel?.trim() || t("peers.local"));
  const resolved = computed(() => resolveLocalConnectionAddresses(bridge.snapshot.value));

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
    justify-content: center;
    flex: none;
    width: 28px;
    height: 28px;
  }
  .local-address-copy {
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
  .local-address-error {
    margin: 0 0 0 30px;
  }
  .local-address-footer {
    display: flex;
    justify-content: flex-end;
    padding-top: 8px;
    border-top: 1px solid hsl(var(--border) / 0.7);
  }
  @media (hover: none), (pointer: coarse) {
    .local-address-endpoint-row {
      min-height: 40px;
    }
    .local-address-copy-slot,
    .local-address-copy {
      width: 36px;
      height: 36px;
    }
  }
</style>
