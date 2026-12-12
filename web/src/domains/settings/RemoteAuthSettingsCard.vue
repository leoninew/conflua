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
          class="remote-pending-item"
        >
          <div class="remote-pending-info" :title="pendingDeviceTitle(pair)">
            <span class="remote-pending-label">{{ pair.deviceLabel }}</span>
            <span class="remote-mode-badge">{{ t(`remoteAccess.source.${pair.accessMode}`) }}</span>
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
        <table v-else class="remote-devices-table" :aria-label="t('remoteAccess.devices')">
          <thead>
            <tr>
              <th scope="col">{{ t("remoteAccess.deviceColumn") }}</th>
              <th scope="col">{{ t("remoteAccess.sourceColumn") }}</th>
              <th scope="col">{{ t("remoteAccess.authorizedAt") }}</th>
              <th scope="col">{{ t("remoteAccess.lastUsedColumn") }}</th>
              <th scope="col" class="remote-devices-actions">
                {{ t("remoteAccess.actions") }}
              </th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="device in aggregatedGrants" :key="device.key">
              <td :title="deviceTitle(device)">
                <span class="remote-device-label">{{ device.deviceLabel }}</span>
                <span v-if="device.status !== 'active'" class="remote-device-revoked">
                  {{ t(`remoteAccess.grantStatus.${device.status}`) }}
                </span>
              </td>
              <td>
                <div class="remote-mode-badges">
                  <span v-for="mode in device.accessModes" :key="mode" class="remote-mode-badge">
                    {{ t(`remoteAccess.source.${mode}`) }}
                  </span>
                </div>
              </td>
              <td :data-label="t('remoteAccess.authorizedAt')">
                {{ formatTimestamp(device.createdAt) }}
              </td>
              <td :data-label="t('remoteAccess.lastUsedColumn')">
                {{ formatTimestamp(device.lastSeenAt) }}
              </td>
              <td class="remote-devices-actions">
                <button
                  v-if="device.status === 'active'"
                  type="button"
                  class="remote-text-link remote-text-link-danger"
                  :disabled="busy"
                  :aria-label="t('remoteAccess.revokeDeviceAria', { device: device.deviceLabel })"
                  :title="
                    device.accessModes.length > 1
                      ? t('remoteAccess.revokeAllChannelsHint')
                      : undefined
                  "
                  @click="run(() => bridge.revoke(device.revokeGrantId))"
                >
                  {{ t("remoteAccess.revoke") }}
                </button>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
      <p v-if="actionError" class="field-error" role="alert">{{ actionError }}</p>
    </div>
  </SettingsCard>
</template>

<script setup lang="ts">
  import { computed, onBeforeUnmount, onMounted, ref } from "vue";
  import { useI18n } from "vue-i18n";

  import AppButton from "@/components/AppButton.vue";
  import SettingsCard from "@/domains/settings/SettingsCard.vue";
  import {
    aggregateDeviceGrants,
    type AggregatedDeviceGrant,
  } from "@/domains/settings/remoteAuthGrants";
  import { useRemoteAccessBridge } from "@/services/remoteAccessBridge";
  import { formatDateTime } from "@/utils/time";

  defineProps<{ sectionId: string }>();
  const { t } = useI18n();
  const bridge = useRemoteAccessBridge();
  const aggregatedGrants = computed(() =>
    aggregateDeviceGrants(bridge.snapshot.value?.grants ?? []),
  );
  const busy = ref(false);
  const actionError = ref("");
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
    }
  }

  function pendingDeviceTitle(pair: { deviceLabel: string; fingerprint: string }): string {
    return pair.fingerprint ? `${pair.deviceLabel} · ${pair.fingerprint}` : pair.deviceLabel;
  }

  function deviceTitle(device: AggregatedDeviceGrant): string {
    const parts = [device.fingerprint, device.clientDeviceId].filter(
      (part): part is string => typeof part === "string" && part.length > 0,
    );
    return parts.join(" · ");
  }

  function formatTimestamp(value: string | null): string {
    if (!value) {
      return "";
    }
    const parsed = Date.parse(value);
    return Number.isNaN(parsed) ? value : formatDateTime(value);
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
    min-height: 44px;
    padding: 6px 12px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-md);
    background: hsl(var(--card));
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
    line-height: var(--line-height-body);
    font-weight: 500;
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
  .remote-text-link {
    display: inline-flex;
    align-items: center;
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
    opacity: 0.5;
    cursor: not-allowed;
  }
  .remote-text-link-muted {
    color: hsl(var(--muted-foreground));
  }
  .remote-text-link-muted:hover:not(:disabled) {
    background: hsl(var(--muted));
    color: hsl(var(--foreground));
  }
  .remote-text-link-danger {
    color: hsl(var(--destructive));
  }
  .remote-text-link-danger:hover:not(:disabled) {
    background: hsl(var(--destructive) / 0.1);
  }
  .remote-devices-table {
    width: 100%;
    border-collapse: collapse;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  .remote-devices-table th,
  .remote-devices-table td {
    padding: 8px 8px;
    text-align: left;
    font-variant-numeric: tabular-nums;
    vertical-align: middle;
  }
  .remote-devices-table th:first-child,
  .remote-devices-table td:first-child {
    padding-inline-start: 0;
  }
  .remote-devices-table th:last-child,
  .remote-devices-table td:last-child {
    padding-inline-end: 0;
  }
  .remote-devices-table th {
    color: hsl(var(--muted-foreground));
    font-weight: 400;
  }
  .remote-devices-table tbody tr {
    border-top: 1px solid hsl(var(--border));
  }
  .remote-devices-table tbody tr:hover {
    background: hsl(var(--muted) / 0.45);
  }
  .remote-devices-actions {
    width: 64px;
    text-align: right !important;
    white-space: nowrap;
  }
  .remote-device-label {
    font-weight: 500;
  }
  .remote-mode-badges {
    display: inline-flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px;
  }
  .remote-device-revoked {
    margin-left: 6px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    line-height: var(--line-height-micro);
  }
  @media (hover: none), (pointer: coarse) {
    .remote-text-link {
      min-height: 38px;
      padding: 6px 8px;
      margin-inline: -8px;
    }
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
  @media (max-width: 720px) {
    .remote-devices-table,
    .remote-devices-table tbody {
      display: block;
      width: 100%;
    }
    .remote-devices-table thead {
      display: none;
    }
    .remote-devices-table tbody tr {
      display: grid;
      grid-template-columns: minmax(0, 1fr) auto;
      gap: 4px 12px;
      padding: 12px 0;
    }
    .remote-devices-table td {
      display: block;
      padding: 0;
    }
    .remote-devices-table td:nth-child(1) {
      grid-column: 1;
      overflow-wrap: anywhere;
    }
    .remote-devices-table td:nth-child(2) {
      grid-column: 2;
      justify-self: end;
    }
    .remote-devices-table td[data-label] {
      grid-column: 1 / -1;
      color: hsl(var(--muted-foreground));
    }
    .remote-devices-table td[data-label]::before {
      content: attr(data-label) ": ";
    }
    .remote-devices-actions {
      grid-column: 1 / -1;
      width: auto;
      text-align: left !important;
      padding-top: 2px;
    }
  }
</style>
