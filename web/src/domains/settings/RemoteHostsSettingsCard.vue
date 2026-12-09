<template>
  <SettingsCard :title="t('peers.hostsTitle')" :section-id="sectionId">
    <template #titleSuffix>
      <span v-if="!loading && unifiedDevices.length > 0" class="hosts-count-badge">
        {{ t("peers.hostsCount", { count: unifiedDevices.length }) }}
      </span>
    </template>
    <template #actions>
      <AppButton
        v-if="isLocalHostManager || remote.accessMode.value === 'gate'"
        variant="primary"
        :disabled="loading"
        @click="openAddDevice"
      >
        <template #icon><AppIcon name="plus" /></template>
        {{ t("peers.add") }}
      </AppButton>
    </template>

    <div class="remote-hosts-body">
      <p class="remote-hosts-description">
        {{
          isLocalHostManager
            ? t("peers.hostsDescription")
            : remote.accessMode.value === "gate"
              ? t("peers.clientHostsDescription")
              : t("peers.lanDeviceDescription")
        }}
      </p>

      <AppLoading v-if="loading && unifiedDevices.length === 0">{{
        t("common.loading")
      }}</AppLoading>
      <div v-else-if="loadError" class="remote-hosts-error" role="alert">
        <p class="field-error">{{ translateMessage(loadError) }}</p>
        <button type="button" class="remote-text-link" @click="loadPeers">
          {{ t("common.retry") }}
        </button>
      </div>
      <p v-else-if="unifiedDevices.length === 0" class="remote-hosts-empty">
        {{ t("peers.noSavedHosts") }}
      </p>
      <table v-else class="remote-hosts-table" :aria-label="t('peers.hostsTitle')">
        <thead>
          <tr>
            <th scope="col">{{ t("peers.name") }}</th>
            <th scope="col">{{ t("peers.connection") }}</th>
            <th scope="col">{{ t("peers.addressColumn") }}</th>
            <th v-if="isLocalHostManager" scope="col">{{ t("settings.status") }}</th>
            <th scope="col" class="remote-hosts-actions-col">{{ t("remoteAccess.actions") }}</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="device in unifiedDevices" :key="device.id">
            <td class="remote-host-name-cell">
              <span class="remote-host-name" :title="device.label">{{ device.label }}</span>
              <span v-if="device.isCurrent" class="host-current-badge">
                {{ t("remote.currentBadge") }}
              </span>
            </td>
            <td>
              <span class="host-mode-badge">{{ t(`remoteAccess.source.${device.mode}`) }}</span>
            </td>
            <td :data-label="t('peers.addressColumn')" class="remote-host-address-cell">
              <span class="remote-host-address" :title="device.address">{{ device.address }}</span>
            </td>
            <td v-if="isLocalHostManager" :data-label="t('settings.status')">
              <span v-if="device.peer" class="host-status-badge" :data-status="device.peer.status">
                {{ t(`peers.${device.peer.status}`) }}
              </span>
            </td>
            <td class="remote-hosts-actions-col">
              <div class="remote-host-row-actions">
                <button
                  v-if="device.canSwitch"
                  type="button"
                  class="remote-text-link"
                  :disabled="switchingDeviceId === device.id"
                  @click="switchToDevice(device)"
                >
                  {{ t("remote.switchAction") }}
                </button>
                <button
                  v-if="device.peer && device.peer.status !== 'authorized'"
                  type="button"
                  class="remote-text-link"
                  @click="peerSwitcher.openPairing(device.peer, false)"
                >
                  {{ t("peers.rePair") }}
                </button>
                <button
                  v-if="device.canRename"
                  type="button"
                  class="remote-text-link"
                  @click="startRename(device)"
                >
                  {{ t("peers.renameShort") }}
                </button>
                <button
                  v-if="device.canRemove"
                  type="button"
                  class="remote-text-link remote-text-link-danger"
                  :disabled="device.removeDisabled"
                  :title="device.removeDisabled ? t('peers.cannotRemoveActive') : undefined"
                  @click="startRemove(device)"
                >
                  {{ t("peers.removeShort") }}
                </button>
              </div>
            </td>
          </tr>
        </tbody>
      </table>
      <p v-if="deviceActionError" class="field-error" role="alert">{{ deviceActionError }}</p>
    </div>
  </SettingsCard>

  <AppDialog
    :open="Boolean(renamingDevice)"
    :title="renamingDevice ? t('peers.rename', { name: renamingDevice.label }) : ''"
    :busy="renaming"
    @close="closeRename"
  >
    <form class="setup-form" novalidate @submit.prevent="commitRename">
      <div class="setup-field">
        <label for="rename-peer-input">{{ t("peers.name") }}</label>
        <AppInput
          id="rename-peer-input"
          v-model="renameDraft"
          :disabled="renaming"
          :invalid="Boolean(renameError)"
          :clear-label="t('remoteAccess.clear')"
          autocomplete="off"
          @input="renameError = null"
        />
        <p v-if="renameError" class="field-error" role="alert">
          {{ translateMessage(renameError) }}
        </p>
      </div>
      <footer class="dialog-actions">
        <AppButton variant="secondary" :disabled="renaming" @click="closeRename">
          {{ t("common.cancel") }}
        </AppButton>
        <AppButton
          type="submit"
          variant="primary"
          :loading="renaming"
          :loading-label="t('settings.saving')"
        >
          {{ t("peers.save") }}
        </AppButton>
      </footer>
    </form>
  </AppDialog>

  <AppDialog
    :open="Boolean(removingDevice)"
    :title="removingDevice ? t('peers.remove', { name: removingDevice.label }) : ''"
    :busy="removingBusy"
    @close="closeRemove"
  >
    <div class="setup-form">
      <p>{{ removingDevice ? t("peers.deleteConfirm", { name: removingDevice.label }) : "" }}</p>
      <p v-if="removeError" class="field-error" role="alert">{{ removeError }}</p>
      <footer class="dialog-actions">
        <AppButton variant="secondary" :disabled="removingBusy" @click="closeRemove">
          {{ t("common.cancel") }}
        </AppButton>
        <AppButton
          variant="warning"
          :loading="removingBusy"
          :loading-label="t('forms.deleting')"
          @click="confirmRemove"
        >
          {{ t("peers.removeShort") }}
        </AppButton>
      </footer>
    </div>
  </AppDialog>

  <AppDialog
    :open="clientAddOpen"
    :title="t('peers.add')"
    :busy="clientAddBusy"
    @close="closeClientAdd"
  >
    <form class="setup-form" novalidate @submit.prevent="submitClientAdd">
      <div class="setup-field">
        <label for="client-add-host-input">{{ t("peers.clientAddInputLabel") }}</label>
        <AppInput
          id="client-add-host-input"
          v-model="clientAddInput"
          :placeholder="t('peers.clientAddInputPlaceholder')"
          :disabled="clientAddBusy"
          :invalid="Boolean(clientAddError)"
          :clear-label="t('remoteAccess.clear')"
          autocomplete="off"
          autocapitalize="off"
          spellcheck="false"
          @input="clientAddError = null"
        />
        <p class="remote-hosts-description">{{ t("peers.clientAddWebHint") }}</p>
      </div>
      <div class="setup-field">
        <label for="client-add-host-label">{{ t("peers.optionalName") }}</label>
        <AppInput
          id="client-add-host-label"
          v-model="clientAddLabel"
          :disabled="clientAddBusy"
          :clear-label="t('remoteAccess.clear')"
          autocomplete="off"
        />
      </div>
      <p v-if="clientAddError" class="field-error" role="alert">{{ clientAddError }}</p>
      <footer class="dialog-actions">
        <AppButton variant="secondary" :disabled="clientAddBusy" @click="closeClientAdd">
          {{ t("common.cancel") }}
        </AppButton>
        <AppButton
          type="submit"
          variant="primary"
          :loading="clientAddBusy"
          :loading-label="t('remote.connectingInstance')"
        >
          {{ t("peers.saveAndConnect") }}
        </AppButton>
      </footer>
    </form>
  </AppDialog>
</template>

<script setup lang="ts">
  import { computed, onScopeDispose, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";
  import { useRouter } from "vue-router";

  import AppButton from "@/components/AppButton.vue";
  import AppDialog from "@/components/AppDialog.vue";
  import AppIcon from "@/components/AppIcon.vue";
  import AppInput from "@/components/AppInput.vue";
  import AppLoading from "@/components/AppLoading.vue";
  import { useDesktopPeerSwitcher } from "@/domains/remote/desktopPeerSwitcher";
  import { buildAuthorizedTarget, verifyRemoteAccess } from "@/domains/remote/remoteNavigation";
  import { parseClientHostInput } from "@/domains/settings/remoteHostValidation";
  import SettingsCard from "@/domains/settings/SettingsCard.vue";
  import { translateMessage, type MessageDescriptor } from "@/i18n";
  import { describeApiError } from "@/services/api";
  import { getAndroidShellInfo } from "@/services/capacitorShell";
  import { activePeer, useRemoteContext } from "@/services/remoteContext";
  import {
    listPeerDirectory,
    renamePeer,
    type RemotePeerTargetView,
  } from "@/services/remotePeersApi";
  import { useToastsStore } from "@/stores/toasts";

  interface UnifiedDeviceRow {
    id: string;
    label: string;
    mode: "lan" | "gate";
    address: string;
    isCurrent: boolean;
    canSwitch: boolean;
    canRename: boolean;
    canRemove: boolean;
    removeDisabled: boolean;
    source: "local-peer" | "web-gate" | "web-lan";
    peer?: RemotePeerTargetView;
    instanceId?: string;
  }

  defineProps<{ sectionId: string }>();
  const { t } = useI18n();
  const router = useRouter();
  const remote = useRemoteContext();
  const peerSwitcher = useDesktopPeerSwitcher();
  const toasts = useToastsStore();

  const isLocalHostManager = computed(() => peerSwitcher.available.value);

  const targets = ref<RemotePeerTargetView[]>([]);
  const loading = ref(false);
  const loadError = ref<MessageDescriptor | null>(null);
  const deviceActionError = ref<string | null>(null);
  const switchingDeviceId = ref<string | null>(null);

  const renamingDevice = ref<UnifiedDeviceRow | null>(null);
  const renameDraft = ref("");
  const renaming = ref(false);
  const renameError = ref<MessageDescriptor | null>(null);

  const removingDevice = ref<UnifiedDeviceRow | null>(null);
  const removingBusy = ref(false);
  const removeError = ref<string | null>(null);

  const clientAddOpen = ref(false);
  const clientAddInput = ref("");
  const clientAddLabel = ref("");
  const clientAddBusy = ref(false);
  const clientAddError = ref<string | null>(null);

  let activeRequest: AbortController | undefined;

  function formatPeerAddress(peer: RemotePeerTargetView): string {
    if (peer.mode === "gate" && peer.instanceId) {
      return `${peer.baseUrl} · ${peer.instanceId}`;
    }
    return peer.baseUrl;
  }

  const unifiedDevices = computed<UnifiedDeviceRow[]>(() => {
    if (isLocalHostManager.value) {
      return targets.value.map((peer) => ({
        id: peer.targetId,
        label: peer.label,
        mode: peer.mode,
        address: formatPeerAddress(peer),
        isCurrent: peer.targetId === activePeer.value?.targetId,
        canSwitch: false,
        canRename: true,
        canRemove: true,
        removeDisabled: false,
        source: "local-peer",
        peer,
      }));
    }

    const origin = typeof window !== "undefined" ? window.location.origin : "";
    if (remote.accessMode.value === "gate") {
      const records = remote.knownInstances.value;
      return records.map((item) => {
        const isCurrent = item.instanceId === remote.instanceId.value;
        return {
          id: item.instanceId,
          label: item.label || item.instanceId,
          mode: "gate",
          address: origin ? `${origin} · ${item.instanceId}` : item.instanceId,
          isCurrent,
          canSwitch: !isCurrent,
          canRename: true,
          canRemove: true,
          removeDisabled: isCurrent,
          source: "web-gate",
          instanceId: item.instanceId,
        };
      });
    }

    const shellGateway = getAndroidShellInfo()?.activeGateway;
    const lanLabel =
      remote.lanLabel.value ||
      shellGateway?.label ||
      (typeof window !== "undefined" ? window.location.hostname : "") ||
      t("remoteAccess.lanTitle");
    return [
      {
        id: remote.instanceId.value || "lan-current",
        label: lanLabel,
        mode: "lan",
        address: origin,
        isCurrent: true,
        canSwitch: false,
        canRename: false,
        canRemove: false,
        removeDisabled: true,
        source: "web-lan",
      },
    ];
  });

  async function loadPeers(): Promise<void> {
    if (!isLocalHostManager.value) {
      targets.value = [];
      return;
    }
    activeRequest?.abort();
    const controller = new AbortController();
    activeRequest = controller;
    loading.value = true;
    loadError.value = null;
    try {
      const directory = await listPeerDirectory(controller.signal);
      if (!controller.signal.aborted) {
        targets.value = directory.targets;
        peerSwitcher.localLabel.value = directory.localLabel;
      }
    } catch (caught) {
      if (!controller.signal.aborted) {
        loadError.value = describeApiError(caught, "peers.failed");
      }
    } finally {
      if (activeRequest === controller) {
        loading.value = false;
      }
    }
  }

  function openAddDevice(): void {
    if (isLocalHostManager.value) {
      peerSwitcher.managing.value = true;
      return;
    }
    clientAddInput.value = "";
    clientAddLabel.value = "";
    clientAddError.value = null;
    clientAddOpen.value = true;
  }

  function closeClientAdd(): void {
    if (clientAddBusy.value) {
      return;
    }
    clientAddOpen.value = false;
    clientAddError.value = null;
  }

  async function switchWebGateInstance(instanceId: string, label?: string): Promise<void> {
    switchingDeviceId.value = instanceId;
    deviceActionError.value = null;
    try {
      remote.enableRemoteMode(instanceId);
      remote.selectInstance(instanceId, label);
      const access = await verifyRemoteAccess(instanceId);
      if (access === "authorized") {
        await router.push(buildAuthorizedTarget(instanceId));
      } else {
        await router.push({
          name: "remote-pair",
          query: { instance: instanceId },
        });
      }
    } finally {
      switchingDeviceId.value = null;
    }
  }

  async function switchToDevice(device: UnifiedDeviceRow): Promise<void> {
    deviceActionError.value = null;
    if (device.source === "web-gate" && device.instanceId) {
      await switchWebGateInstance(device.instanceId, device.label);
    }
  }

  async function submitClientAdd(): Promise<void> {
    if (clientAddBusy.value) {
      return;
    }
    clientAddError.value = null;
    const raw = clientAddInput.value.trim();
    const label = clientAddLabel.value.trim();
    const parsed = parseClientHostInput(raw);
    if (!parsed || parsed.kind === "lan") {
      clientAddError.value = t("peers.clientAddInvalid");
      return;
    }

    clientAddBusy.value = true;
    try {
      if (parsed.kind === "gate-link") {
        if (typeof window !== "undefined" && parsed.origin !== window.location.origin) {
          window.location.assign(parsed.url);
          return;
        }
        clientAddOpen.value = false;
        await switchWebGateInstance(parsed.instanceId, label || undefined);
        return;
      }
      clientAddOpen.value = false;
      await switchWebGateInstance(parsed.instanceId, label || undefined);
    } finally {
      clientAddBusy.value = false;
    }
  }

  function startRename(device: UnifiedDeviceRow): void {
    renamingDevice.value = device;
    renameDraft.value = device.label;
    renameError.value = null;
  }

  function closeRename(): void {
    if (renaming.value) {
      return;
    }
    renamingDevice.value = null;
    renameError.value = null;
  }

  async function commitRename(): Promise<void> {
    const target = renamingDevice.value;
    if (!target || renaming.value) {
      return;
    }
    const nextLabel = renameDraft.value.trim();
    if (!nextLabel) {
      renameError.value = { key: "peers.requiredName" };
      return;
    }
    if (nextLabel === target.label) {
      closeRename();
      return;
    }
    renaming.value = true;
    renameError.value = null;
    try {
      if (target.source === "local-peer" && target.peer) {
        const updated = await renamePeer(target.peer.targetId, nextLabel);
        targets.value = targets.value.map((item) =>
          item.targetId === updated.targetId ? updated : item,
        );
        peerSwitcher.notifyPeersChanged();
      } else if (target.source === "web-gate" && target.instanceId) {
        remote.rememberInstance(target.instanceId, nextLabel);
      }
      renamingDevice.value = null;
      toasts.success({ key: "peers.renamed" });
    } catch (caught) {
      renameError.value = describeApiError(caught, "peers.failed");
    } finally {
      renaming.value = false;
    }
  }

  function startRemove(device: UnifiedDeviceRow): void {
    if (device.removeDisabled) {
      return;
    }
    if (device.source === "local-peer" && device.peer) {
      peerSwitcher.removing.value = device.peer;
      return;
    }
    removingDevice.value = device;
    removeError.value = null;
  }

  function closeRemove(): void {
    if (removingBusy.value) {
      return;
    }
    removingDevice.value = null;
    removeError.value = null;
  }

  function confirmRemove(): void {
    const target = removingDevice.value;
    if (!target || removingBusy.value) {
      return;
    }
    removingBusy.value = true;
    removeError.value = null;
    try {
      if (target.source === "web-gate" && target.instanceId) {
        remote.forgetInstance(target.instanceId);
      }
      removingDevice.value = null;
    } finally {
      removingBusy.value = false;
    }
  }

  watch(
    [isLocalHostManager, () => peerSwitcher.peersRevision.value],
    () => {
      void loadPeers();
    },
    { immediate: true },
  );

  onScopeDispose(() => {
    activeRequest?.abort();
  });
</script>

<style scoped>
  .hosts-count-badge {
    display: inline-flex;
    align-items: center;
    padding: 1px 6px;
    border-radius: 4px;
    background: hsl(var(--muted));
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 500;
  }
  .remote-hosts-body {
    display: grid;
    gap: 10px;
  }
  .remote-hosts-description,
  .remote-hosts-empty {
    margin: 0;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  .remote-hosts-error {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }
  .remote-hosts-error .field-error {
    margin: 0;
  }
  .remote-hosts-table {
    width: 100%;
    border-collapse: collapse;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  .remote-hosts-table th,
  .remote-hosts-table td {
    padding: 9px 8px;
    text-align: left;
    vertical-align: middle;
  }
  .remote-hosts-table th:first-child,
  .remote-hosts-table td:first-child {
    padding-inline-start: 0;
  }
  .remote-hosts-table th:last-child,
  .remote-hosts-table td:last-child {
    padding-inline-end: 0;
  }
  .remote-hosts-table th {
    color: hsl(var(--muted-foreground));
    font-weight: 400;
  }
  .remote-hosts-table tbody tr {
    border-top: 1px solid hsl(var(--border));
  }
  .remote-hosts-table tbody tr:hover {
    background: hsl(var(--muted) / 0.45);
  }
  .remote-host-name-cell {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }
  .remote-host-name {
    font-weight: 500;
    color: hsl(var(--foreground));
    overflow-wrap: anywhere;
  }
  .remote-host-address {
    color: hsl(var(--muted-foreground));
    font-family: ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;
    overflow-wrap: anywhere;
  }
  .host-mode-badge {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 44px;
    padding: 1px 6px;
    border-radius: 4px;
    background: hsl(var(--primary) / 0.1);
    color: hsl(var(--primary));
    font-size: var(--font-size-micro);
    line-height: var(--line-height-micro);
    font-weight: 500;
    white-space: nowrap;
  }
  .host-current-badge {
    display: inline-flex;
    align-items: center;
    padding: 1px 5px;
    border-radius: 4px;
    background: hsl(var(--primary) / 0.14);
    color: hsl(var(--primary));
    font-size: var(--font-size-micro);
    line-height: var(--line-height-micro);
    font-weight: 500;
    white-space: nowrap;
  }
  .host-status-badge {
    display: inline-flex;
    align-items: center;
    padding: 1px 6px;
    border-radius: 4px;
    background: hsl(var(--muted));
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    line-height: var(--line-height-micro);
    font-weight: 500;
    white-space: nowrap;
  }
  .host-status-badge[data-status="authorized"] {
    background: hsl(var(--success) / 0.14);
    color: hsl(var(--success));
  }
  .host-status-badge[data-status="revoked"] {
    background: hsl(var(--warning) / 0.16);
    color: hsl(var(--warning));
  }
  .remote-hosts-actions-col {
    text-align: right !important;
    white-space: nowrap;
  }
  .remote-host-row-actions {
    display: inline-flex;
    align-items: center;
    justify-content: flex-end;
    gap: 10px;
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
    cursor: pointer;
    white-space: nowrap;
  }
  .remote-text-link:hover:not(:disabled) {
    background: hsl(var(--primary) / 0.1);
  }
  .remote-text-link:disabled {
    opacity: 0.4;
    cursor: not-allowed;
  }
  .remote-text-link-danger {
    color: hsl(var(--destructive));
  }
  .remote-text-link-danger:hover:not(:disabled) {
    background: hsl(var(--destructive) / 0.1);
  }
  @media (hover: none), (pointer: coarse) {
    .remote-text-link {
      min-height: 38px;
      padding: 6px 8px;
      margin-inline: -8px;
    }
  }
  @media (max-width: 720px) {
    .remote-hosts-table,
    .remote-hosts-table tbody {
      display: block;
      width: 100%;
    }
    .remote-hosts-table thead {
      display: none;
    }
    .remote-hosts-table tbody tr {
      display: grid;
      grid-template-columns: minmax(0, 1fr) auto;
      gap: 6px 12px;
      padding: 12px 0;
    }
    .remote-hosts-table td {
      display: block;
      padding: 0;
    }
    .remote-hosts-table td:nth-child(1) {
      grid-column: 1;
      display: flex;
    }
    .remote-hosts-table td:nth-child(2) {
      grid-column: 2;
      justify-self: end;
    }
    .remote-hosts-table td[data-label] {
      grid-column: 1 / -1;
    }
    .remote-hosts-table td[data-label]::before {
      content: attr(data-label) ": ";
      color: hsl(var(--muted-foreground));
    }
    .remote-hosts-actions-col {
      grid-column: 1 / -1;
      text-align: left !important;
      padding-top: 2px;
    }
    .remote-host-row-actions {
      justify-content: flex-start;
      gap: 14px;
    }
  }
</style>
