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
      <ul class="local-address-endpoints" :aria-label="localDisplayName">
        <template v-if="resolved.lanItems.length > 0">
          <li
            v-for="item in resolved.lanItems"
            :key="item.host || item.url || item.label"
            class="local-address-endpoint"
          >
            <div class="local-address-endpoint-row">
              <AppIcon
                name="network"
                class="local-address-endpoint-icon"
                :title="lanItemChannelLabel(item)"
              />
              <span class="local-address-endpoint-url" :title="item.url">
                {{ item.url }}
              </span>
              <span
                v-if="item.label && item.label !== item.host"
                class="local-address-adapter-tag"
                :title="item.label"
              >
                {{ item.label }}
              </span>
              <span
                v-if="item.liveState !== 'online'"
                class="device-live-status local-address-live-status"
                :data-status="item.liveState"
                :title="lanItemStatusTooltip(item)"
              >
                <span class="local-address-status-label">{{ lanItemStatusLabel(item) }}</span>
              </span>
              <div class="local-address-actions">
                <QrCodeHoverTooltip
                  :value="item.url"
                  :label="
                    t('remoteAccess.qrAriaLabel', {
                      channel: lanItemChannelLabel(item),
                    })
                  "
                >
                  <button
                    type="button"
                    class="icon-button local-address-qr-trigger"
                    :aria-label="
                      t('remoteAccess.qrAriaLabel', {
                        channel: lanItemChannelLabel(item),
                      })
                    "
                  >
                    <AppIcon name="qr-code" />
                  </button>
                </QrCodeHoverTooltip>
                <button
                  type="button"
                  class="icon-button local-address-copy"
                  :class="{ 'is-copied': copiedUrl === item.url }"
                  :title="t(copiedUrl === item.url ? 'remoteAccess.copied' : 'remoteAccess.copy')"
                  :aria-label="
                    t('remoteAccess.localAddressesCopyChannel', {
                      channel: lanItemChannelLabel(item),
                    })
                  "
                  @click="copyAddress(item.url)"
                >
                  <AppIcon :name="copiedUrl === item.url ? 'check' : 'copy'" />
                </button>
              </div>
            </div>
            <p v-if="item.error" class="field-error local-address-error" role="alert">
              {{ item.error }}
            </p>
          </li>
        </template>

        <li v-else class="local-address-endpoint">
          <div class="local-address-endpoint-row">
            <AppIcon
              name="network"
              class="local-address-endpoint-icon"
              :title="t('remoteAccess.lanTitle')"
            />
            <span class="local-address-endpoint-empty" :title="lanUnavailableMessage">
              {{ lanUnavailableMessage }}
            </span>
            <span
              v-if="resolved.lan.liveState !== 'online'"
              class="device-live-status local-address-live-status"
              :data-status="resolved.lan.liveState"
              :title="lanStatusTooltip"
            >
              <span class="local-address-status-label">{{ lanStatusLabel }}</span>
            </span>
            <div class="local-address-actions" />
          </div>
          <p v-if="resolved.lan.error" class="field-error local-address-error" role="alert">
            {{ resolved.lan.error }}
          </p>
        </li>

        <template v-if="resolved.gateItems.length > 0">
          <li
            v-for="item in resolved.gateItems"
            :key="item.id || item.url"
            class="local-address-endpoint"
          >
            <div class="local-address-endpoint-row">
              <AppIcon
                name="globe"
                class="local-address-endpoint-icon"
                :title="gateItemChannelLabel(item)"
              />
              <span class="local-address-endpoint-url" :title="item.url">
                {{ item.url }}
              </span>
              <span v-if="item.label" class="local-address-adapter-tag" :title="item.label">
                {{ item.label }}
              </span>
              <span
                v-if="item.liveState !== 'online'"
                class="device-live-status local-address-live-status"
                :data-status="item.liveState"
                :title="gateItemStatusTooltip(item)"
                :aria-busy="item.liveState === 'connecting' || undefined"
              >
                <AppSpinner v-if="item.liveState === 'connecting'" class="device-status-spinner" />
                <span class="local-address-status-label">{{ gateItemStatusLabel(item) }}</span>
              </span>
              <div class="local-address-actions">
                <QrCodeHoverTooltip
                  :value="item.url"
                  :label="
                    t('remoteAccess.qrAriaLabel', {
                      channel: gateItemChannelLabel(item),
                    })
                  "
                >
                  <button
                    type="button"
                    class="icon-button local-address-qr-trigger"
                    :aria-label="
                      t('remoteAccess.qrAriaLabel', {
                        channel: gateItemChannelLabel(item),
                      })
                    "
                  >
                    <AppIcon name="qr-code" />
                  </button>
                </QrCodeHoverTooltip>
                <button
                  type="button"
                  class="icon-button local-address-copy"
                  :class="{ 'is-copied': copiedUrl === item.url }"
                  :title="t(copiedUrl === item.url ? 'remoteAccess.copied' : 'remoteAccess.copy')"
                  :aria-label="
                    t('remoteAccess.localAddressesCopyChannel', {
                      channel: gateItemChannelLabel(item),
                    })
                  "
                  @click="copyAddress(item.url)"
                >
                  <AppIcon :name="copiedUrl === item.url ? 'check' : 'copy'" />
                </button>
              </div>
            </div>
            <p v-if="item.error" class="field-error local-address-error" role="alert">
              {{ item.error }}
            </p>
          </li>
        </template>

        <li v-else class="local-address-endpoint">
          <div class="local-address-endpoint-row">
            <AppIcon
              name="globe"
              class="local-address-endpoint-icon"
              :title="t('gateways.relayTitle')"
            />
            <span class="local-address-endpoint-empty" :title="gateUnavailableMessage">
              {{ gateUnavailableMessage }}
            </span>
            <span
              v-if="resolved.gate.liveState !== 'online'"
              class="device-live-status local-address-live-status"
              :data-status="resolved.gate.liveState"
              :title="gateStatusTooltip"
              :aria-busy="resolved.gate.liveState === 'connecting' || undefined"
            >
              <AppSpinner
                v-if="resolved.gate.liveState === 'connecting'"
                class="device-status-spinner"
              />
              <span class="local-address-status-label">{{ gateStatusLabel }}</span>
            </span>
            <div class="local-address-actions" />
          </div>
          <p v-if="resolved.gate.error" class="field-error local-address-error" role="alert">
            {{ resolved.gate.error }}
          </p>
        </li>
      </ul>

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
  import QrCodeHoverTooltip from "@/components/QrCodeHoverTooltip.vue";
  import {
    resolveLocalConnectionAddresses,
    type LocalGateEndpointView,
    type LocalLanEndpointView,
  } from "@/domains/remote/localConnectionAddresses";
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
    if (resolved.value.lan.unavailableReason === "no_adapter") {
      return t("peers.liveStatus.offline");
    }
    return t(`remoteAccess.status.${resolved.value.lan.status}`);
  });

  const lanStatusTooltip = computed(() => t(`remoteAccess.status.${resolved.value.lan.status}`));

  function lanItemChannelLabel(item: LocalLanEndpointView): string {
    const base = t("remoteAccess.lanTitle");
    if (resolved.value.lanItems.length > 1 && item.label && item.label !== item.host) {
      return `${base} · ${item.label}`;
    }
    return base;
  }

  function lanItemStatusLabel(item: LocalLanEndpointView): string {
    return t(`remoteAccess.status.${item.status}`);
  }

  function lanItemStatusTooltip(item: LocalLanEndpointView): string {
    return t(`remoteAccess.status.${item.status}`);
  }

  function gateItemChannelLabel(item: LocalGateEndpointView): string {
    const base = t("gateways.relayTitle");
    if (resolved.value.gateItems.length > 1 && item.label) {
      return `${base} · ${item.label}`;
    }
    return base;
  }

  function gateItemStatusLabel(item: LocalGateEndpointView): string {
    if (item.status === "disconnected") {
      return t("peers.liveStatus.offline");
    }
    return t(`remoteAccess.status.${item.status}`);
  }

  function gateItemStatusTooltip(item: LocalGateEndpointView): string {
    return t(`remoteAccess.status.${item.status}`);
  }

  const gateStatusLabel = computed(() => {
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
    width: min(520px, calc(100vw - 32px));
  }
  .local-address-loading {
    min-height: 84px;
  }
  .local-address-body {
    display: grid;
    gap: 14px;
  }
  .local-address-endpoints {
    display: grid;
    gap: 4px;
    margin: 0;
    padding: 0;
    list-style: none;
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
  .local-address-adapter-tag {
    flex: 0 1 auto;
    max-width: 96px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    padding: 1px 6px;
    border-radius: var(--radius-sm);
    background: hsl(var(--muted) / 0.85);
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 400;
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
  .local-address-status-label {
    white-space: nowrap;
  }
  .local-address-actions {
    display: inline-flex;
    align-items: center;
    justify-content: flex-end;
    gap: 2px;
    flex: none;
    min-width: 58px;
    height: 28px;
  }
  .local-address-qr-trigger,
  .local-address-copy {
    width: 28px;
    height: 28px;
    color: hsl(var(--muted-foreground));
  }
  .local-address-qr-trigger:hover,
  .local-address-copy:hover {
    color: hsl(var(--foreground));
  }
  .local-address-copy.is-copied {
    color: hsl(var(--primary));
  }
  .local-address-qr-trigger :deep(svg),
  .local-address-copy :deep(svg) {
    width: 16px;
    height: 16px;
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
  @media (hover: none), (pointer: coarse) {
    .local-address-endpoint-row {
      min-height: 40px;
    }
    .local-address-actions {
      min-width: 74px;
      height: 36px;
    }
    .local-address-qr-trigger,
    .local-address-copy {
      width: 36px;
      height: 36px;
    }
  }
</style>
