<template>
  <div :id="sectionId" class="remote-access" tabindex="-1">
    <template v-if="bridge.snapshot.value">
      <SettingsCard v-if="lan" :title="t('remoteAccess.lanTitle')" section-id="settings-remote-lan">
        <div class="remote-section">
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
                <button
                  v-if="lanUrl"
                  type="button"
                  class="remote-text-link"
                  @click="copyLink(lanUrl)"
                >
                  {{ t(copied === lanUrl ? "remoteAccess.copied" : "remoteAccess.copy") }}
                </button>
              </div>
            </div>
          </form>
          <p v-if="errors.port" id="remote-port-error" class="field-error" role="alert">
            {{ errors.port }}
          </p>
          <p v-if="lan.lastError" class="field-error" role="alert">{{ lan.lastError }}</p>
        </div>
      </SettingsCard>

      <SettingsCard :title="t('remoteAccess.gateTitle')" section-id="settings-remote-gate">
        <div class="remote-section">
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
        </div>
      </SettingsCard>

      <SettingsCard :title="t('remoteAccess.pending')" section-id="settings-remote-pending">
        <div class="remote-section">
          <p v-if="!bridge.snapshot.value.pendingPairings.length">
            {{ t("remoteAccess.noPending") }}
          </p>
          <ul v-else class="remote-list">
            <li v-for="pair in bridge.snapshot.value.pendingPairings" :key="pair.requestId">
              <strong class="confirm-code">{{ pair.confirmCode }}</strong>
              <span
                ><span class="source-badge">{{ t(`remoteAccess.source.${pair.accessMode}`) }}</span>
                {{ pair.deviceLabel }} · {{ pair.fingerprint }}</span
              >
              <span>{{
                t("remoteAccess.expiresIn", {
                  seconds: Math.max(0, Math.ceil((Date.parse(pair.expiresAt) - now) / 1000)),
                })
              }}</span>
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
        </div>
      </SettingsCard>

      <SettingsCard :title="t('remoteAccess.devices')" section-id="settings-remote-devices">
        <div class="remote-section">
          <p v-if="!bridge.snapshot.value.grants.length">{{ t("remoteAccess.noDevices") }}</p>
          <table v-else class="remote-devices-table" :aria-label="t('remoteAccess.devices')">
            <thead>
              <tr>
                <th scope="col">{{ t("remoteAccess.deviceColumn") }}</th>
                <th scope="col">{{ t("remoteAccess.sourceColumn") }}</th>
                <th scope="col">{{ t("remoteAccess.authorizedAt") }}</th>
                <th scope="col">{{ t("remoteAccess.lastUsedColumn") }}</th>
                <th scope="col" class="remote-devices-actions">{{ t("remoteAccess.actions") }}</th>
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
                  <span class="source-badge">{{
                    t(`remoteAccess.source.${grant.accessMode}`)
                  }}</span>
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
      </SettingsCard>
    </template>
    <p v-if="bridge.error.value || actionError" class="field-error" role="alert">
      {{ actionError || bridge.error.value }}
    </p>
  </div>
</template>

<script setup lang="ts">
  import { computed, onBeforeUnmount, onMounted, reactive, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";

  import AppButton from "@/components/AppButton.vue";
  import AppInput from "@/components/AppInput.vue";
  import AppSelect from "@/components/AppSelect.vue";
  import RemoteLinkActions from "@/domains/settings/RemoteLinkActions.vue";
  import SettingsCard from "@/domains/settings/SettingsCard.vue";
  import { useRemoteAccessBridge } from "@/services/remoteAccessBridge";
  import { copyText } from "@/utils/clipboard";
  import { formatDateTime } from "@/utils/time";

  const NO_HOST = "__none__";

  defineProps<{ sectionId: string }>();
  const { t } = useI18n();
  const bridge = useRemoteAccessBridge();
  const gateUrl = ref("");
  const errors = reactive<Partial<Record<"gateUrl" | "port", string>>>({});
  const busy = ref(false);
  const copied = ref("");
  const actionError = ref("");
  const now = ref(Date.now());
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

  let timer: ReturnType<typeof setInterval> | undefined;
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

  onMounted(() => {
    timer = setInterval(() => {
      now.value = Date.now();
    }, 1000);
  });

  onBeforeUnmount(() => {
    if (savePending) {
      flushSave();
    }
    if (portSavePending) {
      flushPortSave();
    }
    clearTimeout(saveTimer);
    clearTimeout(portSaveTimer);
    if (timer) {
      clearInterval(timer);
    }
    if (copiedTimer) {
      clearTimeout(copiedTimer);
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

  function formatTimestamp(value: string | null): string {
    if (!value) {
      return "";
    }
    const parsed = Date.parse(value);
    return Number.isNaN(parsed) ? value : formatDateTime(value);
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
    gap: 8px;
    max-width: 44rem;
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
    grid-template-columns: 8rem auto;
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
  .source-badge {
    display: inline-block;
    border: 1px solid hsl(var(--border));
    border-radius: 4px;
    padding: 0 5px;
    font-size: var(--font-size-micro);
    line-height: var(--line-height-micro);
  }
  .remote-form label {
    margin: 0;
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 400;
  }
  .remote-section > p:not(.field-error) {
    margin: 0;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  .remote-section .field-error {
    margin: 0;
  }
  .remote-list {
    display: grid;
    gap: 8px;
    list-style: none;
    padding: 0;
    margin: 0;
  }
  .remote-list li {
    display: grid;
    gap: 6px;
    padding: 12px;
    border: 1px solid hsl(var(--border));
    border-radius: 6px;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    overflow-wrap: anywhere;
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    padding-top: 2px;
  }
  .confirm-code {
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    letter-spacing: 0.14em;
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
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 400;
    text-decoration: none;
    white-space: nowrap;
    cursor: pointer;
  }
  .remote-devices-table .remote-text-link {
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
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
    font-weight: 400;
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
  @media (max-width: 600px) {
    .lan-controls-row,
    .gate-url-row {
      grid-template-columns: minmax(0, 1fr);
    }
    .lan-port-row {
      grid-template-columns: minmax(0, 8rem) auto;
    }
  }
</style>
