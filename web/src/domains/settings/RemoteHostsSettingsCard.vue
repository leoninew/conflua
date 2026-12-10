<template>
  <section v-if="standalone" :id="sectionId" class="remote-hosts-standalone" tabindex="-1">
    <header class="entity-section-header">
      <h2 class="entity-section-title">{{ t("peers.savedDevices") }}</h2>
      <button type="button" class="remote-text-link" :disabled="loading" @click="openAddDevice">
        <AppIcon name="plus" />
        <span>{{ t("peers.add") }}</span>
      </button>
    </header>

    <div class="remote-hosts-body">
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
      <ul v-else class="entity-card-list" :aria-label="t('peers.connectionsTitle')">
        <li
          v-for="device in unifiedDevices"
          :key="device.id"
          class="entity-card"
          :class="{ 'is-active': device.isCurrent }"
          :aria-current="device.isCurrent ? 'true' : undefined"
        >
          <button
            type="button"
            class="entity-card-select"
            :class="{ 'is-static': !device.canSwitch }"
            :disabled="Boolean(switchingDeviceId)"
            @click="handleDeviceRowClick(device)"
          >
            <AppIcon
              :name="device.mode === 'local' ? 'monitor' : 'monitor-cloud'"
              class="entity-card-icon"
            />
            <span class="entity-card-meta">
              <span class="entity-card-name-row">
                <span class="entity-card-name" :title="device.label">{{ device.label }}</span>
                <span v-if="showModeBadge" class="entity-mode-badge">{{
                  modeLabel(device.mode)
                }}</span>
                <span
                  v-if="isLocalHostManager && device.peer"
                  class="host-status-badge"
                  :data-status="device.peer.status"
                >
                  {{ t(`peers.${device.peer.status}`) }}
                </span>
              </span>
              <span class="entity-card-sub" :title="device.address">{{ device.address }}</span>
            </span>
          </button>
          <div class="entity-card-actions">
            <AppSpinner v-if="switchingDeviceId === device.id" class="entity-card-spinner" />
            <DropdownMenuRoot v-if="hasRowMenu(device)" :modal="false">
              <DropdownMenuTrigger as-child>
                <button
                  type="button"
                  class="icon-button entity-card-more"
                  :disabled="switchingDeviceId === device.id"
                  :aria-label="t('peers.manageDevice', { name: device.label })"
                  :title="t('peers.manageDevice', { name: device.label })"
                  @click.stop
                >
                  <AppIcon name="more" />
                </button>
              </DropdownMenuTrigger>
              <DropdownMenuPortal>
                <DropdownMenuContent
                  class="room-switcher-menu"
                  :aria-label="t('peers.manageDevice', { name: device.label })"
                  side="bottom"
                  align="end"
                  :side-offset="4"
                  :collision-padding="12"
                >
                  <DropdownMenuItem
                    v-if="device.peer && device.peer.status !== 'authorized'"
                    class="room-menu-action"
                    @select="peerSwitcher.openPairing(device.peer, false)"
                  >
                    <AppIcon name="refresh" />{{ t("peers.rePair") }}
                  </DropdownMenuItem>
                  <DropdownMenuItem
                    v-if="device.canRename"
                    class="room-menu-action"
                    @select="startRename(device)"
                  >
                    <AppIcon name="edit" />{{ t("peers.renameShort") }}
                  </DropdownMenuItem>
                  <DropdownMenuItem
                    v-if="device.canRemove"
                    class="room-menu-action room-menu-danger"
                    :disabled="device.removeDisabled"
                    @select="startRemove(device)"
                  >
                    <AppIcon name="trash" />{{ t("peers.removeShort") }}
                  </DropdownMenuItem>
                </DropdownMenuContent>
              </DropdownMenuPortal>
            </DropdownMenuRoot>
          </div>
        </li>
      </ul>
      <p v-if="deviceActionError" class="field-error" role="alert">{{ deviceActionError }}</p>
    </div>
  </section>

  <SettingsCard v-else :title="t('peers.hostsTitle')" :section-id="sectionId">
    <template #actions>
      <button type="button" class="remote-text-link" :disabled="loading" @click="openAddDevice">
        <AppIcon name="plus" />
        <span>{{ t("peers.add") }}</span>
      </button>
    </template>

    <div class="remote-hosts-body">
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
      <ul v-else class="entity-card-list" :aria-label="t('peers.hostsTitle')">
        <li
          v-for="device in unifiedDevices"
          :key="device.id"
          class="entity-card"
          :class="{ 'is-active': device.isCurrent }"
          :aria-current="device.isCurrent ? 'true' : undefined"
        >
          <button
            type="button"
            class="entity-card-select"
            :class="{ 'is-static': !device.canSwitch }"
            :disabled="Boolean(switchingDeviceId)"
            @click="handleDeviceRowClick(device)"
          >
            <AppIcon
              :name="device.mode === 'local' ? 'monitor' : 'monitor-cloud'"
              class="entity-card-icon"
            />
            <span class="entity-card-meta">
              <span class="entity-card-name-row">
                <span class="entity-card-name" :title="device.label">{{ device.label }}</span>
                <span v-if="showModeBadge" class="entity-mode-badge">{{
                  modeLabel(device.mode)
                }}</span>
                <span
                  v-if="isLocalHostManager && device.peer"
                  class="host-status-badge"
                  :data-status="device.peer.status"
                >
                  {{ t(`peers.${device.peer.status}`) }}
                </span>
              </span>
              <span class="entity-card-sub" :title="device.address">{{ device.address }}</span>
            </span>
          </button>
          <div class="entity-card-actions">
            <AppSpinner v-if="switchingDeviceId === device.id" class="entity-card-spinner" />
            <DropdownMenuRoot v-if="hasRowMenu(device)" :modal="false">
              <DropdownMenuTrigger as-child>
                <button
                  type="button"
                  class="icon-button entity-card-more"
                  :disabled="switchingDeviceId === device.id"
                  :aria-label="t('peers.manageDevice', { name: device.label })"
                  :title="t('peers.manageDevice', { name: device.label })"
                  @click.stop
                >
                  <AppIcon name="more" />
                </button>
              </DropdownMenuTrigger>
              <DropdownMenuPortal>
                <DropdownMenuContent
                  class="room-switcher-menu"
                  :aria-label="t('peers.manageDevice', { name: device.label })"
                  side="bottom"
                  align="end"
                  :side-offset="4"
                  :collision-padding="12"
                >
                  <DropdownMenuItem
                    v-if="device.peer && device.peer.status !== 'authorized'"
                    class="room-menu-action"
                    @select="peerSwitcher.openPairing(device.peer, false)"
                  >
                    <AppIcon name="refresh" />{{ t("peers.rePair") }}
                  </DropdownMenuItem>
                  <DropdownMenuItem
                    v-if="device.canRename"
                    class="room-menu-action"
                    @select="startRename(device)"
                  >
                    <AppIcon name="edit" />{{ t("peers.renameShort") }}
                  </DropdownMenuItem>
                  <DropdownMenuItem
                    v-if="device.canRemove"
                    class="room-menu-action room-menu-danger"
                    :disabled="device.removeDisabled"
                    @select="startRemove(device)"
                  >
                    <AppIcon name="trash" />{{ t("peers.removeShort") }}
                  </DropdownMenuItem>
                </DropdownMenuContent>
              </DropdownMenuPortal>
            </DropdownMenuRoot>
          </div>
        </li>
      </ul>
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
    <form class="setup-form" novalidate @submit.prevent="submitClientAdd(true)">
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
          type="button"
          variant="secondary"
          :disabled="clientAddBusy"
          @click="submitClientAdd(false)"
        >
          {{ t("peers.save") }}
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
  import {
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuPortal,
    DropdownMenuRoot,
    DropdownMenuTrigger,
  } from "reka-ui";
  import { computed, onScopeDispose, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";
  import { useRouter } from "vue-router";

  import AppButton from "@/components/AppButton.vue";
  import AppDialog from "@/components/AppDialog.vue";
  import AppIcon from "@/components/AppIcon.vue";
  import AppInput from "@/components/AppInput.vue";
  import AppLoading from "@/components/AppLoading.vue";
  import AppSpinner from "@/components/AppSpinner.vue";
  import { useDesktopPeerSwitcher } from "@/domains/remote/desktopPeerSwitcher";
  import { resolveLanDeviceLabel } from "@/domains/remote/remoteDeviceLabel";
  import { buildAuthorizedTarget, verifyRemoteAccess } from "@/domains/remote/remoteNavigation";
  import { probeGatewayReachability } from "@/domains/settings/gatewayPreflight";
  import { parseClientHostInput } from "@/domains/settings/remoteHostValidation";
  import SettingsCard from "@/domains/settings/SettingsCard.vue";
  import { translateMessage, type MessageDescriptor } from "@/i18n";
  import { describeApiError } from "@/services/api";
  import {
    addAndroidGateway,
    canManageAndroidGatewaysInline,
    getAndroidShellInfo,
    removeAndroidGateway,
    renameAndroidGateway,
    selectAndroidGateway,
    subscribeAndroidGatewaySwitchResult,
    type AndroidGatewaySwitchResultDetail,
  } from "@/services/capacitorShell";
  import { activePeer, useRemoteContext } from "@/services/remoteContext";
  import {
    checkPeerAccess,
    listPeerDirectory,
    renamePeer,
    type RemotePeerTargetView,
  } from "@/services/remotePeersApi";
  import { useToastsStore } from "@/stores/toasts";

  interface UnifiedDeviceRow {
    id: string;
    label: string;
    mode: "local" | "lan" | "gate";
    address: string;
    isCurrent: boolean;
    canSwitch: boolean;
    canRename: boolean;
    canRemove: boolean;
    removeDisabled: boolean;
    source: "local-self" | "local-peer" | "web-gate" | "web-lan" | "android-lan" | "saved-link";
    peer?: RemotePeerTargetView;
    instanceId?: string;
    androidGatewayId?: string;
    targetUrl?: string;
    targetOrigin?: string;
  }

  const props = withDefaults(
    defineProps<{
      sectionId?: string;
      standalone?: boolean;
    }>(),
    {
      sectionId: "settings-remote-hosts",
      standalone: false,
    },
  );
  const { t } = useI18n();
  const router = useRouter();
  const remote = useRemoteContext();
  const peerSwitcher = useDesktopPeerSwitcher();
  const toasts = useToastsStore();

  const isLocalHostManager = computed(() => peerSwitcher.available.value);
  const androidInline = computed(
    () => !isLocalHostManager.value && canManageAndroidGatewaysInline(),
  );

  const targets = ref<RemotePeerTargetView[]>([]);
  const loading = ref(false);
  const loadError = ref<MessageDescriptor | null>(null);
  const deviceActionError = ref<string | null>(null);
  const switchingDeviceId = ref<string | null>(null);
  const androidShellVersion = ref(0);

  interface PendingAndroidSwitch {
    requestId?: string;
    deviceId?: string;
    source: "select" | "add";
  }

  const pendingAndroidSwitch = ref<PendingAndroidSwitch | null>(null);
  let pendingAndroidSwitchTimer: ReturnType<typeof setTimeout> | undefined;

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
  const switchController = new AbortController();

  function clearPendingAndroidSwitch(): void {
    pendingAndroidSwitch.value = null;
    if (pendingAndroidSwitchTimer !== undefined) {
      clearTimeout(pendingAndroidSwitchTimer);
      pendingAndroidSwitchTimer = undefined;
    }
  }

  function mapAndroidError(code: string | undefined): string {
    if (code === "cannot_remove_active") {
      return t("peers.cannotRemoveActive");
    }
    if (code === "gateway_timeout") {
      return t("gateways.timeout");
    }
    if (code === "gateway_ssl_error") {
      return t("gateways.sslError");
    }
    if (code === "local_network_permission_denied") {
      return t("gateways.localNetworkPermissionDenied");
    }
    if (code === "gateway_unreachable" || code === "gateway_http_error") {
      return t("gateways.unreachable");
    }
    return t("peers.failed");
  }

  function startPendingAndroidSwitch(next: PendingAndroidSwitch): void {
    clearPendingAndroidSwitch();
    pendingAndroidSwitch.value = next;
    pendingAndroidSwitchTimer = setTimeout(() => {
      const current = pendingAndroidSwitch.value;
      clearPendingAndroidSwitch();
      if (current?.source === "add") {
        clientAddBusy.value = false;
        clientAddError.value = t("gateways.unreachable");
      } else if (current) {
        switchingDeviceId.value = null;
        deviceActionError.value = t("gateways.unreachable");
      }
    }, 15_000);
  }

  function handleAndroidSwitchResult(detail: AndroidGatewaySwitchResultDetail): void {
    const current = pendingAndroidSwitch.value;
    if (!current) {
      return;
    }
    if (current.requestId && detail.requestId && detail.requestId !== current.requestId) {
      return;
    }
    clearPendingAndroidSwitch();
    androidShellVersion.value++;
    if (detail.ok) {
      clientAddBusy.value = false;
      clientAddOpen.value = false;
      switchingDeviceId.value = null;
      return;
    }
    const message = detail.message || mapAndroidError(detail.error);
    if (current.source === "add") {
      clientAddBusy.value = false;
      clientAddError.value = message;
    } else {
      switchingDeviceId.value = null;
      deviceActionError.value = message;
    }
  }

  const unsubscribeAndroidSwitch = subscribeAndroidGatewaySwitchResult(handleAndroidSwitchResult);

  function formatPeerAddress(peer: RemotePeerTargetView): string {
    if (peer.mode === "gate" && peer.instanceId) {
      return `${peer.baseUrl} · ${peer.instanceId}`;
    }
    return peer.baseUrl;
  }

  function modeLabel(mode: UnifiedDeviceRow["mode"]): string {
    return mode === "local" ? t("peers.localTag") : t(`remoteAccess.source.${mode}`);
  }

  function hasRowMenu(device: UnifiedDeviceRow): boolean {
    return (
      device.canRename ||
      device.canRemove ||
      Boolean(device.peer && device.peer.status !== "authorized")
    );
  }

  const unifiedDevices = computed<UnifiedDeviceRow[]>(() => {
    void androidShellVersion.value;
    if (isLocalHostManager.value) {
      const peerRows: UnifiedDeviceRow[] = targets.value.map((peer) => {
        const isCurrent = peer.targetId === activePeer.value?.targetId;
        return {
          id: peer.targetId,
          label: peer.label,
          mode: peer.mode,
          address: formatPeerAddress(peer),
          isCurrent,
          canSwitch: !isCurrent,
          canRename: true,
          canRemove: true,
          removeDisabled: isCurrent,
          source: "local-peer",
          peer,
        };
      });
      if (!props.standalone) {
        return peerRows;
      }
      const localSelf: UnifiedDeviceRow = {
        id: "__local__",
        label: peerSwitcher.localLabel.value || t("peers.local"),
        mode: "local",
        address: t("peers.local"),
        isCurrent: !activePeer.value,
        canSwitch: Boolean(activePeer.value),
        canRename: false,
        canRemove: false,
        removeDisabled: true,
        source: "local-self",
      };
      return [localSelf, ...peerRows];
    }

    function toSavedLinkRow(
      item: (typeof remote.savedConnections.value)[number],
    ): UnifiedDeviceRow {
      return {
        id: item.id,
        label: item.label,
        mode: item.mode,
        address:
          item.mode === "gate" && item.instanceId
            ? `${item.origin} · ${item.instanceId}`
            : item.origin,
        isCurrent: false,
        canSwitch: true,
        canRename: true,
        canRemove: true,
        removeDisabled: false,
        source: "saved-link",
        targetUrl: item.url,
        targetOrigin: item.origin,
      };
    }

    function toAndroidLanRow(
      gw: NonNullable<NonNullable<ReturnType<typeof getAndroidShellInfo>>["gateways"]>[number],
      label: string,
      isCurrent: boolean,
    ): UnifiedDeviceRow {
      const normalizedOrigin = gw.origin.replace(/\/+$/, "");
      return {
        id: gw.id,
        label,
        mode: "lan",
        address: gw.origin,
        isCurrent,
        canSwitch: props.standalone ? true : !isCurrent,
        canRename: true,
        canRemove: true,
        removeDisabled: isCurrent,
        source: "android-lan",
        androidGatewayId: gw.id,
        targetOrigin: normalizedOrigin,
        targetUrl: normalizedOrigin,
      };
    }

    const origin = typeof window !== "undefined" ? window.location.origin.replace(/\/+$/, "") : "";
    const shellInfo = getAndroidShellInfo();
    if (remote.accessMode.value === "gate") {
      const gateRows: UnifiedDeviceRow[] = remote.knownInstances.value.map((item) => {
        const isCurrent = item.instanceId === remote.instanceId.value;
        return {
          id: item.instanceId,
          label: item.label || item.instanceId,
          mode: "gate",
          address: origin ? `${origin} · ${item.instanceId}` : item.instanceId,
          isCurrent,
          canSwitch: props.standalone ? true : !isCurrent,
          canRename: true,
          canRemove: true,
          removeDisabled: isCurrent,
          source: "web-gate",
          instanceId: item.instanceId,
        };
      });
      const extraSaved: UnifiedDeviceRow[] = remote.savedConnections.value
        .filter((item) => !(item.mode === "gate" && item.origin === origin))
        .map(toSavedLinkRow);
      if (androidInline.value && shellInfo?.gateways?.length) {
        const savedOrigins = new Set(extraSaved.map((row) => row.targetOrigin).filter(Boolean));
        const androidLanRows = shellInfo.gateways
          .filter(
            (gw) =>
              gw.origin.startsWith("http://") && !savedOrigins.has(gw.origin.replace(/\/+$/, "")),
          )
          .map((gw) => toAndroidLanRow(gw, gw.label || gw.origin, false));
        return [...gateRows, ...extraSaved, ...androidLanRows];
      }
      return [...gateRows, ...extraSaved];
    }

    const shellGateway = shellInfo?.activeGateway;
    const lanLabel = resolveLanDeviceLabel({
      lanLabel: remote.lanLabel.value,
      gatewayLabel: shellGateway?.label,
      hostname: typeof window !== "undefined" ? window.location.hostname : "",
      fallback: t("remoteAccess.lanTitle"),
    });

    if (androidInline.value && shellInfo?.gateways?.length) {
      const lanGateways = shellInfo.gateways.filter((gw) => gw.origin.startsWith("http://"));
      const rows: UnifiedDeviceRow[] = lanGateways.map((gw) => {
        const normalizedOrigin = gw.origin.replace(/\/+$/, "");
        const isCurrent = gw.id === shellGateway?.id || normalizedOrigin === origin;
        return toAndroidLanRow(gw, isCurrent ? lanLabel : gw.label || gw.origin, isCurrent);
      });
      if (!rows.some((row) => row.isCurrent)) {
        rows.unshift({
          id: remote.instanceId.value || "lan-current",
          label: lanLabel,
          mode: "lan",
          address: origin,
          isCurrent: true,
          canSwitch: props.standalone,
          canRename: true,
          canRemove: true,
          removeDisabled: true,
          source: "web-lan",
          androidGatewayId: shellGateway?.id,
        });
      }
      const rowOrigins = new Set(rows.map((row) => row.targetOrigin).filter(Boolean));
      const extraSaved = remote.savedConnections.value
        .filter(
          (item) =>
            !(item.mode === "lan" && item.origin === origin) && !rowOrigins.has(item.origin),
        )
        .map(toSavedLinkRow);
      return [...rows, ...extraSaved];
    }

    const currentLanRow: UnifiedDeviceRow = {
      id: remote.instanceId.value || "lan-current",
      label: lanLabel,
      mode: "lan",
      address: origin,
      isCurrent: true,
      canSwitch: props.standalone,
      canRename: true,
      canRemove: true,
      removeDisabled: true,
      source: "web-lan",
      androidGatewayId: shellGateway?.id,
    };
    const savedRows: UnifiedDeviceRow[] = remote.savedConnections.value
      .filter((item) => !(item.mode === "lan" && item.origin === origin))
      .map(toSavedLinkRow);
    return [currentLanRow, ...savedRows];
  });

  const showModeBadge = computed(() => {
    if (isLocalHostManager.value) {
      return true;
    }
    const modes = new Set(unifiedDevices.value.map((device) => device.mode));
    return modes.size > 1;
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

  async function switchLocalPeer(peer: RemotePeerTargetView): Promise<void> {
    switchingDeviceId.value = peer.targetId;
    deviceActionError.value = null;
    const { signal } = switchController;
    try {
      const { state, target } = await checkPeerAccess(peer.targetId, signal);
      if (signal.aborted) {
        return;
      }
      if (state === "offline") {
        toasts.error({ key: "remote.offlineNotice", params: { instanceId: peer.label } });
        return;
      }
      if (state === "authorized") {
        peerSwitcher.select(target);
      } else {
        peerSwitcher.openPairing(target, false);
      }
    } catch (caught) {
      if (!signal.aborted) {
        const described = describeApiError(caught, "peers.failed");
        deviceActionError.value = translateMessage(described);
        toasts.error(described);
      }
    } finally {
      if (switchingDeviceId.value === peer.targetId) {
        switchingDeviceId.value = null;
      }
    }
  }

  async function navigateWithReachabilityCheck(
    probeOrigin: string,
    targetUrl: string,
  ): Promise<boolean> {
    const check = await probeGatewayReachability(probeOrigin);
    if (!check.ok) {
      return false;
    }
    if (typeof window !== "undefined") {
      window.location.assign(targetUrl);
    }
    return true;
  }

  async function switchExternalUrl(
    deviceId: string,
    targetOrigin: string,
    targetUrl: string,
  ): Promise<void> {
    switchingDeviceId.value = deviceId;
    deviceActionError.value = null;
    try {
      if (!(await navigateWithReachabilityCheck(targetOrigin, targetUrl))) {
        deviceActionError.value = t("gateways.unreachable");
      }
    } finally {
      if (switchingDeviceId.value === deviceId) {
        switchingDeviceId.value = null;
      }
    }
  }

  async function enterCurrentLanDevice(deviceId: string): Promise<void> {
    switchingDeviceId.value = deviceId;
    deviceActionError.value = null;
    try {
      const instanceId = remote.instanceId.value;
      const access = instanceId ? await verifyRemoteAccess(instanceId) : "unpaired";
      if (access === "authorized") {
        await router.push({ name: "room" });
      } else {
        await router.push({ name: "remote-pair" });
      }
    } finally {
      if (switchingDeviceId.value === deviceId) {
        switchingDeviceId.value = null;
      }
    }
  }

  async function switchToDevice(device: UnifiedDeviceRow): Promise<void> {
    if (!device.canSwitch || switchingDeviceId.value || pendingAndroidSwitch.value) {
      return;
    }
    deviceActionError.value = null;
    if (device.source === "local-self") {
      peerSwitcher.select(undefined);
      return;
    }
    if (device.source === "local-peer" && device.peer) {
      await switchLocalPeer(device.peer);
      return;
    }
    if (device.source === "web-gate" && device.instanceId) {
      await switchWebGateInstance(device.instanceId, device.label);
      return;
    }
    if (device.source === "web-lan" && props.standalone) {
      await enterCurrentLanDevice(device.id);
      return;
    }
    if (device.source === "android-lan" && device.androidGatewayId) {
      if (device.isCurrent && props.standalone) {
        await enterCurrentLanDevice(device.id);
        return;
      }
      switchingDeviceId.value = device.id;
      const result = selectAndroidGateway(device.androidGatewayId);
      if (!result.ok) {
        switchingDeviceId.value = null;
        deviceActionError.value = result.message || mapAndroidError(result.error);
        return;
      }
      androidShellVersion.value++;
      if (result.pending) {
        startPendingAndroidSwitch({
          requestId: result.requestId,
          deviceId: device.id,
          source: "select",
        });
        return;
      }
      switchingDeviceId.value = null;
      return;
    }
    if (device.source === "saved-link" && device.targetOrigin && device.targetUrl) {
      if (androidInline.value) {
        switchingDeviceId.value = device.id;
        const result = addAndroidGateway(device.targetOrigin, device.label, true);
        if (!result.ok) {
          switchingDeviceId.value = null;
          deviceActionError.value = result.message || mapAndroidError(result.error);
          return;
        }
        androidShellVersion.value++;
        if (result.pending) {
          startPendingAndroidSwitch({
            requestId: result.requestId,
            deviceId: device.id,
            source: "select",
          });
          return;
        }
        switchingDeviceId.value = null;
        return;
      }
      await switchExternalUrl(device.id, device.targetOrigin, device.targetUrl);
    }
  }

  function handleDeviceRowClick(device: UnifiedDeviceRow): void {
    if (!device.canSwitch || switchingDeviceId.value || pendingAndroidSwitch.value) {
      return;
    }
    void switchToDevice(device);
  }

  async function saveOrSwitchGateInstance(
    instanceId: string,
    label: string | undefined,
    connectNow: boolean,
  ): Promise<void> {
    remote.rememberInstance(instanceId, label);
    if (!connectNow) {
      clientAddOpen.value = false;
      toasts.success({ key: "peers.saved" });
      return;
    }
    clientAddBusy.value = true;
    try {
      clientAddOpen.value = false;
      await switchWebGateInstance(instanceId, label);
    } finally {
      clientAddBusy.value = false;
    }
  }

  function submitAndroidGatewayAdd(origin: string, label: string, connectNow: boolean): void {
    const result = addAndroidGateway(origin, label, connectNow);
    if (!result.ok) {
      clientAddError.value = result.message || mapAndroidError(result.error);
      return;
    }
    androidShellVersion.value++;
    if (connectNow && result.pending) {
      clientAddBusy.value = true;
      startPendingAndroidSwitch({
        requestId: result.requestId,
        deviceId: result.gateway?.id,
        source: "add",
      });
      return;
    }
    clientAddOpen.value = false;
    toasts.success({ key: "peers.saved" });
  }

  async function submitClientAdd(connectNow: boolean): Promise<void> {
    if (clientAddBusy.value || pendingAndroidSwitch.value) {
      return;
    }
    clientAddError.value = null;
    const raw = clientAddInput.value.trim();
    const label = clientAddLabel.value.trim();
    const parsed = parseClientHostInput(raw);
    if (!parsed) {
      clientAddError.value = t("peers.clientAddInvalid");
      return;
    }

    const currentOrigin =
      typeof window !== "undefined" ? window.location.origin.replace(/\/+$/, "") : "";

    if (parsed.kind === "instance-id") {
      if (remote.accessMode.value !== "gate") {
        clientAddError.value = t("peers.clientAddLanNeedsFullUrl");
        return;
      }
      await saveOrSwitchGateInstance(parsed.instanceId, label || undefined, connectNow);
      return;
    }

    if (parsed.kind === "gate-link") {
      const normalizedOrigin = parsed.origin.replace(/\/+$/, "");
      if (remote.accessMode.value === "gate" && normalizedOrigin === currentOrigin) {
        await saveOrSwitchGateInstance(parsed.instanceId, label || undefined, connectNow);
        return;
      }

      if (androidInline.value) {
        submitAndroidGatewayAdd(normalizedOrigin, label, connectNow);
        return;
      }

      remote.rememberSavedConnection({
        mode: "gate",
        url: parsed.url,
        origin: normalizedOrigin,
        instanceId: parsed.instanceId,
        label: label || undefined,
      });
      if (!connectNow) {
        clientAddOpen.value = false;
        toasts.success({ key: "peers.saved" });
        return;
      }
      clientAddBusy.value = true;
      try {
        if (await navigateWithReachabilityCheck(normalizedOrigin, parsed.url)) {
          clientAddOpen.value = false;
        } else {
          clientAddError.value = t("gateways.unreachable");
        }
      } finally {
        clientAddBusy.value = false;
      }
      return;
    }

    const normalizedLanOrigin = parsed.url.replace(/\/+$/, "");
    if (androidInline.value) {
      submitAndroidGatewayAdd(normalizedLanOrigin, label, connectNow);
      return;
    }

    if (normalizedLanOrigin === currentOrigin) {
      if (label) {
        remote.renameLanLabel(label);
      }
      clientAddOpen.value = false;
      toasts.success({ key: "peers.saved" });
      return;
    }

    remote.rememberSavedConnection({
      mode: "lan",
      url: normalizedLanOrigin,
      origin: normalizedLanOrigin,
      label: label || undefined,
    });
    if (!connectNow) {
      clientAddOpen.value = false;
      toasts.success({ key: "peers.saved" });
      return;
    }
    clientAddBusy.value = true;
    try {
      if (await navigateWithReachabilityCheck(normalizedLanOrigin, normalizedLanOrigin)) {
        clientAddOpen.value = false;
      } else {
        clientAddError.value = t("gateways.unreachable");
      }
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
      } else if (target.source === "android-lan" && target.androidGatewayId) {
        const result = renameAndroidGateway(target.androidGatewayId, nextLabel);
        if (!result.ok) {
          renameError.value = { key: "peers.failed" };
          return;
        }
        androidShellVersion.value++;
        if (target.isCurrent) {
          remote.renameLanLabel(nextLabel);
        }
      } else if (target.source === "web-lan") {
        if (target.androidGatewayId && canManageAndroidGatewaysInline()) {
          const result = renameAndroidGateway(target.androidGatewayId, nextLabel);
          if (!result.ok) {
            renameError.value = { key: "peers.failed" };
            return;
          }
          androidShellVersion.value++;
        }
        remote.renameLanLabel(nextLabel);
      } else if (target.source === "saved-link") {
        remote.renameSavedConnection(target.id, nextLabel);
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
      } else if (target.source === "android-lan" && target.androidGatewayId) {
        const result = removeAndroidGateway(target.androidGatewayId);
        if (!result.ok) {
          removeError.value = result.message || mapAndroidError(result.error);
          return;
        }
        androidShellVersion.value++;
      } else if (target.source === "saved-link") {
        remote.forgetSavedConnection(target.id);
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
    unsubscribeAndroidSwitch();
    clearPendingAndroidSwitch();
    activeRequest?.abort();
    switchController.abort();
  });
</script>

<style scoped>
  .remote-hosts-standalone {
    display: grid;
    gap: 12px;
    outline: none;
  }
  .entity-section-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }
  .entity-section-title {
    margin: 0;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 600;
    color: hsl(var(--muted-foreground));
  }
  .remote-hosts-body {
    display: grid;
    gap: 10px;
  }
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
  .entity-card-list {
    display: grid;
    gap: 8px;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .entity-card {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 8px;
    border: 1px solid hsl(var(--border));
    border-radius: 10px;
    background: hsl(var(--card));
    box-shadow: 0 1px 2px rgb(15 23 42 / 0.05);
    transition:
      border-color 120ms ease,
      background-color 120ms ease;
  }
  .entity-card:hover {
    border-color: hsl(var(--muted-foreground) / 0.4);
  }
  .entity-card.is-active {
    border-color: hsl(var(--primary) / 0.6);
    background: var(--selection-background);
  }
  .entity-card-select {
    flex: 1 1 auto;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 46px;
    padding: 4px;
    border: 0;
    border-radius: 6px;
    background: transparent;
    text-align: left;
    cursor: pointer;
  }
  .entity-card-select.is-static {
    cursor: default;
  }
  .entity-card-select:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: 1px;
  }
  .entity-card-icon {
    flex: none;
    width: 18px;
    height: 18px;
    color: hsl(var(--muted-foreground));
  }
  .entity-card.is-active .entity-card-icon {
    color: hsl(var(--primary));
  }
  .entity-card-meta {
    flex: 1 1 auto;
    min-width: 0;
    display: grid;
    gap: 2px;
  }
  .entity-card-name-row {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
    min-width: 0;
  }
  .entity-card-name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 600;
    color: hsl(var(--foreground));
  }
  .entity-card.is-active .entity-card-name {
    color: hsl(var(--primary));
  }
  .entity-card-sub {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-family: ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;
    color: hsl(var(--muted-foreground));
  }
  .entity-mode-badge {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
    min-width: 40px;
    padding: 1px 6px;
    border-radius: 4px;
    background: hsl(var(--primary) / 0.1);
    color: hsl(var(--primary));
    font-size: var(--font-size-micro);
    line-height: var(--line-height-micro);
    font-weight: 500;
    white-space: nowrap;
  }
  .host-status-badge {
    display: inline-flex;
    align-items: center;
    flex: none;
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
  .entity-card-actions {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    flex: none;
  }
  .entity-card-spinner {
    width: 14px;
    height: 14px;
  }
  .entity-card-more {
    width: 34px;
    height: 34px;
    color: hsl(var(--muted-foreground));
  }
  .entity-card-more :deep(svg) {
    width: 17px;
    height: 17px;
  }
  .remote-text-link {
    display: inline-flex;
    align-items: center;
    gap: 4px;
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
  .remote-text-link :deep(svg) {
    width: 14px;
    height: 14px;
    flex: none;
  }
  .remote-text-link:hover:not(:disabled) {
    background: hsl(var(--primary) / 0.1);
  }
  .remote-text-link:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: 1px;
  }
  .remote-text-link:disabled {
    opacity: 0.4;
    cursor: not-allowed;
  }
  @media (hover: none), (pointer: coarse) {
    .remote-text-link {
      min-height: 38px;
      padding: 6px 8px;
      margin-inline: -8px;
    }
  }
</style>
