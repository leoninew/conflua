<template>
  <SettingsCard
    v-if="bridge.snapshot.value"
    :title="t('remoteAccess.authTitle')"
    :section-id="sectionId"
  >
    <div class="remote-section">
      <ul
        v-if="bridge.snapshot.value.pendingPairings.length"
        id="settings-remote-pending"
        class="remote-pending-list"
        :aria-label="t('remoteAccess.pending')"
      >
        <li
          v-for="pair in bridge.snapshot.value.pendingPairings"
          :key="pair.requestId"
          class="entity-card remote-pending-item"
        >
          <div class="remote-pending-info" :title="pendingDeviceTitle(pair)">
            <AppIcon
              :name="resolveGrantDeviceIcon(pair.deviceLabel)"
              class="remote-auth-device-icon"
            />
            <span class="remote-pending-label">{{ pair.deviceLabel }}</span>
            <AppTooltip :text="t(`remoteAccess.source.${pair.accessMode}`)">
              <span
                class="remote-channel-icon-wrap"
                :aria-label="t(`remoteAccess.source.${pair.accessMode}`)"
              >
                <AppIcon :name="channelIcon(pair.accessMode)" class="remote-channel-icon" />
              </span>
            </AppTooltip>
            <span class="remote-pending-expires">{{
              t("remoteAccess.expiresIn", {
                seconds: Math.max(0, Math.ceil((Date.parse(pair.expiresAt) - now) / 1000)),
              })
            }}</span>
          </div>
          <div class="remote-pending-controls">
            <strong class="confirm-code">{{ pair.confirmCode }}</strong>
            <div class="actions">
              <button
                type="button"
                class="remote-text-link remote-text-link-muted"
                :disabled="busy"
                @click="run(() => bridge.reject(pair.requestId))"
              >
                {{ t("remoteAccess.reject") }}
              </button>
              <AppButton
                class="remote-approve-button"
                :disabled="busy || Date.parse(pair.expiresAt) <= now"
                @click="run(() => bridge.approve(pair.requestId))"
                >{{ t("remoteAccess.approve") }}</AppButton
              >
            </div>
          </div>
        </li>
      </ul>

      <div id="settings-remote-devices" class="remote-devices-block" tabindex="-1">
        <p v-if="!aggregatedGrants.length" class="remote-empty-text">
          {{ t("remoteAccess.noDevices") }}
        </p>
        <div v-else class="remote-auth-lists">
          <ul
            v-if="activeGrants.length"
            class="entity-card-list"
            :aria-label="t('remoteAccess.devices')"
          >
            <RemoteAuthGrantCard
              v-for="device in activeGrants"
              :key="device.key"
              :device="device"
              :busy="busy || revokingBusy"
              @request-revoke="openRevokeDialog"
            />
          </ul>
          <p v-else class="remote-empty-text">
            {{ t("remoteAccess.noDevices") }}
          </p>

          <div v-if="revokedGrants.length" class="remote-auth-revoked-section">
            <button
              type="button"
              class="remote-auth-revoked-toggle"
              :aria-expanded="revokedExpanded"
              @click="revokedExpanded = !revokedExpanded"
            >
              <AppIcon
                :name="revokedExpanded ? 'chevron-down' : 'chevron'"
                class="remote-auth-revoked-chevron"
              />
              <span>{{ t("remoteAccess.grantStatus.revoked") }} ({{ revokedGrants.length }})</span>
            </button>
            <ul
              v-if="revokedExpanded"
              class="entity-card-list"
              :aria-label="t('remoteAccess.grantStatus.revoked')"
            >
              <RemoteAuthGrantCard
                v-for="device in revokedGrants"
                :key="device.key"
                :device="device"
                :busy="busy"
              />
            </ul>
          </div>
        </div>
      </div>
      <p v-if="actionError" class="field-error" role="alert">{{ actionError }}</p>
    </div>
  </SettingsCard>

  <AppDialog
    :open="Boolean(revokingDevice)"
    :title="revokeDialogTitle"
    :busy="revokingBusy"
    @close="closeRevokeDialog"
  >
    <div class="setup-form">
      <p>{{ revokeDialogPrompt }}</p>
      <p v-if="revokeError" class="field-error" role="alert">{{ revokeError }}</p>
      <footer class="dialog-actions">
        <AppButton variant="secondary" :disabled="revokingBusy" @click="closeRevokeDialog">
          {{ t("common.cancel") }}
        </AppButton>
        <AppButton
          variant="warning"
          :loading="revokingBusy"
          :loading-label="t('remoteAccess.revoking')"
          @click="confirmRevoke"
        >
          {{ t("remoteAccess.revoke") }}
        </AppButton>
      </footer>
    </div>
  </AppDialog>
</template>

<script setup lang="ts">
  import { computed, onBeforeUnmount, onMounted, ref } from "vue";
  import { useI18n } from "vue-i18n";

  import AppButton from "@/components/AppButton.vue";
  import AppDialog from "@/components/AppDialog.vue";
  import AppIcon from "@/components/AppIcon.vue";
  import AppTooltip from "@/components/AppTooltip.vue";
  import { peerModeIcon } from "@/domains/remote/peerMenuGroups";
  import RemoteAuthGrantCard from "@/domains/settings/RemoteAuthGrantCard.vue";
  import SettingsCard from "@/domains/settings/SettingsCard.vue";
  import {
    aggregateDeviceGrants,
    resolveGrantDeviceIcon,
    type AggregatedDeviceGrant,
    type RemoteAccessChannel,
  } from "@/domains/settings/remoteAuthGrants";
  import { useAsyncCardAction } from "@/domains/settings/useSettingsCardHelpers";
  import { useRemoteAccessBridge } from "@/services/remoteAccessBridge";

  defineProps<{ sectionId: string }>();
  const { t } = useI18n();
  const bridge = useRemoteAccessBridge();
  const aggregatedGrants = computed(() =>
    aggregateDeviceGrants(bridge.snapshot.value?.grants ?? []),
  );
  const activeGrants = computed(() =>
    aggregatedGrants.value.filter((device) => device.status === "active"),
  );
  const revokedGrants = computed(() =>
    aggregatedGrants.value.filter((device) => device.status !== "active"),
  );
  const revokedExpanded = ref(false);
  const { busy, actionError, run } = useAsyncCardAction();
  const revokingDevice = ref<AggregatedDeviceGrant | null>(null);
  const revokingBusy = ref(false);
  const revokeError = ref("");
  const revokeDialogTitle = computed(() =>
    revokingDevice.value
      ? t("remoteAccess.revokeTitle", { device: revokingDevice.value.deviceLabel })
      : "",
  );
  const revokeDialogPrompt = computed(() => {
    const device = revokingDevice.value;
    if (!device) {
      return "";
    }
    return t(
      device.accessModes.length > 1
        ? "remoteAccess.revokeAllChannelsConfirm"
        : "remoteAccess.revokeConfirm",
      { device: device.deviceLabel },
    );
  });

  function openRevokeDialog(device: AggregatedDeviceGrant): void {
    if (busy.value || revokingBusy.value) {
      return;
    }
    revokeError.value = "";
    revokingDevice.value = device;
  }

  function closeRevokeDialog(): void {
    if (revokingBusy.value) {
      return;
    }
    revokingDevice.value = null;
    revokeError.value = "";
  }

  async function confirmRevoke(): Promise<void> {
    const target = revokingDevice.value;
    if (!target || revokingBusy.value) {
      return;
    }
    revokingBusy.value = true;
    revokeError.value = "";
    try {
      await bridge.revoke(target.revokeGrantId);
      revokingDevice.value = null;
    } catch (caught) {
      revokeError.value = caught instanceof Error ? caught.message : String(caught);
    } finally {
      revokingBusy.value = false;
    }
  }
  const now = ref(Date.now());
  let timer: ReturnType<typeof setInterval> | undefined;

  onMounted(() => {
    timer = setInterval(() => {
      now.value = Date.now();
    }, 1000);
  });

  onBeforeUnmount(() => {
    if (timer) {
      clearInterval(timer);
    }
  });

  function channelIcon(mode: RemoteAccessChannel): "network" | "globe" {
    return peerModeIcon(mode) === "network" ? "network" : "globe";
  }

  function pendingDeviceTitle(pair: { deviceLabel: string; fingerprint: string }): string {
    return pair.fingerprint ? `${pair.deviceLabel} · ${pair.fingerprint}` : pair.deviceLabel;
  }
</script>

<style scoped>
  .remote-section {
    display: grid;
    gap: 12px;
  }
  .remote-empty-text {
    margin: 0;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  .remote-pending-list {
    display: grid;
    gap: 8px;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .remote-pending-item {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    min-height: 48px;
    padding: 6px 12px;
  }
  .remote-pending-info {
    display: flex;
    align-items: center;
    gap: 8px;
    flex: 1 1 auto;
    min-width: 0;
  }
  .remote-pending-label {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-body);
    line-height: 1.35;
    font-weight: 400;
    color: hsl(var(--foreground));
  }
  .remote-pending-expires {
    flex: none;
    white-space: nowrap;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-variant-numeric: tabular-nums;
    color: hsl(var(--muted-foreground));
  }
  .remote-pending-controls {
    display: flex;
    align-items: center;
    gap: 14px;
    flex: none;
  }
  .confirm-code {
    flex: none;
    white-space: nowrap;
    font-size: var(--font-size-title);
    line-height: var(--line-height-title);
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    letter-spacing: 0.14em;
    color: hsl(var(--foreground));
  }
  .actions {
    display: inline-flex;
    align-items: center;
    gap: 10px;
    flex: none;
  }
  .remote-approve-button {
    min-height: 30px;
    padding: 4px 12px;
  }
  .remote-section .field-error {
    margin: 0;
  }
  .remote-devices-block {
    outline: none;
  }
  .remote-auth-lists {
    display: grid;
    gap: 10px;
  }
  .remote-auth-revoked-section {
    display: grid;
    gap: 8px;
  }
  .remote-auth-revoked-toggle {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    justify-self: start;
    padding: 2px 6px;
    margin-left: -6px;
    border: 0;
    border-radius: var(--radius-xs);
    background: transparent;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    cursor: pointer;
    transition:
      background-color 120ms ease,
      color 120ms ease;
  }
  .remote-auth-revoked-toggle:hover {
    background: hsl(var(--muted));
    color: hsl(var(--foreground));
  }
  .remote-auth-revoked-toggle:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: 1px;
  }
  .remote-auth-revoked-chevron {
    width: 14px;
    height: 14px;
    flex: none;
  }
  .remote-auth-device-icon {
    flex: none;
    width: 16px;
    height: 16px;
    color: hsl(var(--muted-foreground));
  }
  .remote-channel-icon-wrap {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 22px;
    height: 22px;
    border-radius: var(--radius-xs);
    color: hsl(var(--muted-foreground));
    transition:
      background-color 120ms ease,
      color 120ms ease;
  }
  .remote-channel-icon-wrap:hover {
    background: hsl(var(--muted));
    color: hsl(var(--foreground));
  }
  .remote-channel-icon {
    flex: none;
    width: 15px;
    height: 15px;
  }
  :global(.remote-auth-tooltip) {
    display: grid;
    gap: 4px;
    font-size: var(--font-size-caption);
    line-height: 1.4;
  }
  :global(.remote-auth-tooltip-row) {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 12px;
  }
  :global(.remote-auth-tooltip-key) {
    color: hsl(var(--muted-foreground));
    white-space: nowrap;
  }
  :global(.remote-auth-tooltip-val) {
    color: hsl(var(--popover-foreground));
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  :global(.remote-auth-tooltip-id) {
    margin-top: 2px;
    padding-top: 4px;
    border-top: 1px solid hsl(var(--border) / 0.7);
    color: hsl(var(--muted-foreground));
    font-variant-numeric: tabular-nums;
    word-break: break-all;
  }
  @media (max-width: 640px) {
    .remote-pending-item {
      flex-wrap: wrap;
      gap: 8px 12px;
    }
    .remote-pending-controls {
      width: 100%;
      justify-content: space-between;
    }
  }
</style>
