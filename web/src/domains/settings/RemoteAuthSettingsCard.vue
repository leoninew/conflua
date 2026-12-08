<template>
  <SettingsCard
    v-if="bridge.snapshot.value"
    :title="t('remoteAccess.authTitle')"
    :section-id="sectionId"
  >
    <template #titleSuffix>
      <span v-if="bridge.snapshot.value.pendingPairings.length" class="pending-count-badge">
        {{
          t("remoteAccess.pendingCountBadge", {
            count: bridge.snapshot.value.pendingPairings.length,
          })
        }}
      </span>
    </template>
    <div class="remote-section">
      <p class="remote-section-desc">{{ t("remoteAccess.authDescription") }}</p>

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
          <div class="remote-pending-main">
            <strong class="confirm-code">{{ pair.confirmCode }}</strong>
            <div class="remote-pending-meta">
              <div class="remote-pending-device">
                <span class="source-badge">{{ t(`remoteAccess.source.${pair.accessMode}`) }}</span>
                <span class="remote-pending-label">{{ pair.deviceLabel }}</span>
                <span class="remote-pending-fp">{{ pair.fingerprint }}</span>
              </div>
              <span class="remote-pending-expires">{{
                t("remoteAccess.expiresIn", {
                  seconds: Math.max(0, Math.ceil((Date.parse(pair.expiresAt) - now) / 1000)),
                })
              }}</span>
            </div>
          </div>
          <div class="actions">
            <AppButton
              :disabled="busy || Date.parse(pair.expiresAt) <= now"
              @click="run(() => bridge.approve(pair.requestId))"
              >{{ t("remoteAccess.approve") }}</AppButton
            >
            <AppButton
              variant="secondary"
              :disabled="busy"
              @click="run(() => bridge.reject(pair.requestId))"
              >{{ t("remoteAccess.reject") }}</AppButton
            >
          </div>
        </li>
      </ul>

      <div id="settings-remote-devices" class="remote-devices-block" tabindex="-1">
        <p v-if="!bridge.snapshot.value.grants.length" class="remote-empty-text">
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
            <tr v-for="grant in bridge.snapshot.value.grants" :key="grant.grantId">
              <td :title="grant.fingerprint">
                <span class="remote-device-label">{{ grant.deviceLabel }}</span>
                <span v-if="grant.status !== 'active'" class="remote-device-revoked">
                  {{ t(`remoteAccess.grantStatus.${grant.status}`) }}
                </span>
              </td>
              <td>
                <span class="source-badge">{{ t(`remoteAccess.source.${grant.accessMode}`) }}</span>
              </td>
              <td :data-label="t('remoteAccess.authorizedAt')">
                {{ formatTimestamp(grant.createdAt) }}
              </td>
              <td :data-label="t('remoteAccess.lastUsedColumn')">
                {{ formatTimestamp(grant.lastSeenAt ?? grant.firstUsedAt) }}
              </td>
              <td class="remote-devices-actions">
                <button
                  v-if="grant.status === 'active'"
                  type="button"
                  class="remote-text-link remote-text-link-danger"
                  :disabled="busy"
                  @click="run(() => bridge.revoke(grant.grantId))"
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
  import { onBeforeUnmount, onMounted, ref } from "vue";
  import { useI18n } from "vue-i18n";

  import AppButton from "@/components/AppButton.vue";
  import SettingsCard from "@/domains/settings/SettingsCard.vue";
  import { useRemoteAccessBridge } from "@/services/remoteAccessBridge";
  import { formatDateTime } from "@/utils/time";

  defineProps<{ sectionId: string }>();
  const { t } = useI18n();
  const bridge = useRemoteAccessBridge();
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
  .remote-section-desc,
  .remote-empty-text {
    margin: 0;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  .pending-count-badge {
    display: inline-flex;
    align-items: center;
    padding: 1px 6px;
    border-radius: 4px;
    background: hsl(var(--warning) / 0.16);
    color: hsl(var(--warning));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 500;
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
    flex-wrap: wrap;
    gap: 12px;
    padding: 12px 14px;
    border: 1px solid hsl(var(--warning) / 0.4);
    border-radius: 8px;
    background: hsl(var(--warning) / 0.1);
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  .remote-pending-main {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 12px;
    min-width: 0;
    flex: 1 1 240px;
  }
  .remote-pending-meta {
    display: grid;
    gap: 2px;
    min-width: 0;
  }
  .remote-pending-device {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
  }
  .remote-pending-label {
    font-weight: 600;
    color: hsl(var(--foreground));
  }
  .remote-pending-fp,
  .remote-pending-expires {
    color: hsl(var(--muted-foreground));
  }
  .confirm-code {
    padding: 4px 10px;
    border: 1px solid hsl(var(--warning) / 0.45);
    border-radius: 6px;
    background: hsl(var(--card));
    font-size: var(--font-size-title);
    line-height: var(--line-height-title);
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    letter-spacing: 0.14em;
    color: hsl(var(--primary));
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    flex-shrink: 0;
  }
  .source-badge {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 40px;
    border-radius: 4px;
    padding: 1px 6px;
    background: hsl(var(--primary) / 0.1);
    color: hsl(var(--primary));
    font-size: var(--font-size-micro);
    line-height: var(--line-height-micro);
    font-weight: 500;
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
