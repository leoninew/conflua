<template>
  <SettingsCard :title="t('peers.hostsTitle')" :section-id="sectionId">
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
        <button type="button" class="remote-text-link" @click="localPeers.loadPeers">
          {{ t("common.retry") }}
        </button>
      </div>
      <p v-else-if="unifiedDevices.length === 0" class="remote-hosts-empty">
        {{ t("peers.noSavedHosts") }}
      </p>
      <ul v-else class="entity-card-list" :aria-label="t('peers.hostsTitle')">
        <DeviceRowCard
          v-for="device in unifiedDevices"
          :key="device.id"
          :device="device"
          :busy="isSwitchingBusy"
          :switching="activeSwitchingId === device.id"
          :menu-disabled="
            activeSwitchingId === device.id || Boolean(androidDevices.pendingAction.value)
          "
          @select="handleDeviceRowClick"
          @refresh="androidDevices.refreshActiveDevice"
          @connect-channel="handleConnectChannel"
          @rename="startRename"
          @remove-channel="startRemoveChannel"
          @remove-device="startRemoveDevice"
        />
      </ul>
      <p v-if="deviceActionError" class="field-error" role="alert">{{ deviceActionError }}</p>
    </div>
  </SettingsCard>

  <DeviceManageDialogs
    :renaming-device="renamingDevice"
    :renaming="renaming"
    :rename-error="renameError"
    :removal-request="removalRequest"
    :removing-busy="removingBusy"
    :remove-error="removeError"
    @close-rename="closeRename"
    @clear-rename-error="renameError = null"
    @submit-rename="commitRename"
    @close-remove="closeRemove"
    @confirm-remove="confirmRemove"
  />

  <DeviceAddressDialog
    :open="clientAddOpen"
    :busy="clientAddBusy"
    :error="clientAddError"
    :address-label="t('peers.clientAddInputLabel')"
    :hint="showH5CrossOriginHint ? t('peers.h5CrossOriginHint') : undefined"
    input-id-prefix="client-add-host"
    @close="closeClientAdd"
    @clear-error="clearClientAddError"
    @submit="submitClientAdd"
  />
</template>

<script setup lang="ts">
  import { computed, onActivated, ref, toRef } from "vue";
  import { useI18n } from "vue-i18n";

  import AppIcon from "@/components/AppIcon.vue";
  import AppLoading from "@/components/AppLoading.vue";
  import { useDesktopPeerSwitcher } from "@/domains/remote/desktopPeerSwitcher";
  import DeviceAddressDialog, {
    type ValidDeviceAddress,
  } from "@/domains/remote/DeviceAddressDialog.vue";
  import DeviceManageDialogs from "@/domains/settings/DeviceManageDialogs.vue";
  import DeviceRowCard from "@/domains/settings/DeviceRowCard.vue";
  import SettingsCard from "@/domains/settings/SettingsCard.vue";
  import type {
    DeviceChannelBadge,
    RemovalRequest,
    UnifiedDeviceRow,
  } from "@/domains/settings/unifiedDeviceTypes";
  import { useAndroidShellDevices } from "@/domains/settings/useAndroidShellDevices";
  import { useLocalPeerDevices } from "@/domains/settings/useLocalPeerDevices";
  import { useWebClientDevices } from "@/domains/settings/useWebClientDevices";
  import { translateMessage, type MessageDescriptor } from "@/i18n";
  import { describeApiError } from "@/services/api";
  import { canManageAndroidDevices } from "@/services/capacitorShell";
  import { useToastsStore } from "@/stores/toasts";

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
  const toasts = useToastsStore();
  const peerSwitcher = useDesktopPeerSwitcher();
  const standaloneRef = toRef(props, "standalone");

  const isLocalHostManager = computed(() => peerSwitcher.available.value);
  const androidV4 = computed(() => !isLocalHostManager.value && canManageAndroidDevices());
  const showH5CrossOriginHint = computed(() => !isLocalHostManager.value && !androidV4.value);

  const clientAddOpen = ref(false);
  const renamingDevice = ref<UnifiedDeviceRow | null>(null);
  const renaming = ref(false);
  const renameError = ref<MessageDescriptor | null>(null);
  const removalRequest = ref<RemovalRequest | null>(null);
  const removingBusy = ref(false);
  const removeError = ref<string | null>(null);

  const localPeers = useLocalPeerDevices({
    enabled: isLocalHostManager,
    standalone: standaloneRef,
  });
  const webClient = useWebClientDevices({ standalone: standaloneRef });
  const androidDevices = useAndroidShellDevices({
    standalone: standaloneRef,
    enterSameOriginEndpoint: async (endpoint, device) => {
      if (endpoint.mode === "gate" && endpoint.instanceId) {
        await webClient.switchGateInstance(endpoint.instanceId, device?.label, device?.id);
        return;
      }
      await webClient.enterCurrentLanDevice(device?.id ?? endpoint.id);
    },
    onAddDialogClose: () => {
      clientAddOpen.value = false;
    },
  });

  const unifiedDevices = computed<UnifiedDeviceRow[]>(() => {
    if (isLocalHostManager.value) {
      return localPeers.rows.value;
    }
    return androidV4.value ? androidDevices.rows.value : webClient.rows.value;
  });

  const loading = computed(() => isLocalHostManager.value && localPeers.loading.value);
  const loadError = computed(() => (isLocalHostManager.value ? localPeers.loadError.value : null));
  const activeSwitchingId = computed(
    () =>
      localPeers.switchingDeviceId.value ||
      androidDevices.switchingDeviceId.value ||
      webClient.switchingDeviceId.value,
  );
  const isSwitchingBusy = computed(() =>
    Boolean(activeSwitchingId.value || androidDevices.pendingAction.value),
  );
  const deviceActionError = computed(
    () => localPeers.actionError.value || androidDevices.actionError.value,
  );
  const clientAddBusy = computed(() => androidDevices.addBusy.value || webClient.addBusy.value);
  const clientAddError = computed(() =>
    androidV4.value ? androidDevices.addError.value : webClient.addError.value,
  );

  function openAddDevice(): void {
    if (isLocalHostManager.value) {
      localPeers.openAddDialog();
      return;
    }
    clearClientAddError();
    clientAddOpen.value = true;
  }

  function clearClientAddError(): void {
    androidDevices.addError.value = null;
    webClient.addError.value = null;
  }

  function closeClientAdd(): void {
    if (clientAddBusy.value) {
      return;
    }
    clientAddOpen.value = false;
    clearClientAddError();
  }

  async function submitClientAdd(parsed: ValidDeviceAddress, label: string): Promise<void> {
    if (clientAddBusy.value || androidDevices.pendingAction.value) {
      return;
    }
    if (androidV4.value) {
      androidDevices.submitAdd(parsed.url, label);
      return;
    }
    if (await webClient.submitAdd(parsed, label)) {
      clientAddOpen.value = false;
    }
  }

  async function handleDeviceRowClick(device: UnifiedDeviceRow): Promise<void> {
    if (!device.canSwitch || isSwitchingBusy.value) {
      return;
    }
    localPeers.actionError.value = null;
    androidDevices.actionError.value = null;
    if (device.source === "local-self") {
      localPeers.selectLocalSelf();
    } else if (device.source === "local-peer") {
      await localPeers.switchDevice(device);
    } else if (device.source === "android-device") {
      androidDevices.connectDevice(device);
    } else if (device.source === "web-gate" && device.instanceId) {
      await webClient.switchGateInstance(device.instanceId, device.label);
    } else if (device.source === "web-lan" && props.standalone) {
      await webClient.enterCurrentLanDevice(device.id);
    }
  }

  function handleConnectChannel(device: UnifiedDeviceRow, channel: DeviceChannelBadge): void {
    if (device.source === "local-peer") {
      void localPeers.connectChannel(device, channel);
    } else if (device.source === "android-device") {
      androidDevices.connectChannel(device, channel);
    }
  }

  function startRename(device: UnifiedDeviceRow): void {
    renamingDevice.value = device;
    renameError.value = null;
  }

  function closeRename(): void {
    if (!renaming.value) {
      renamingDevice.value = null;
      renameError.value = null;
    }
  }

  async function commitRename(nextLabel: string): Promise<void> {
    const target = renamingDevice.value;
    if (!target || renaming.value) {
      return;
    }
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
      if (target.source === "local-peer") {
        await localPeers.renameDevice(target, nextLabel);
      } else if (target.source === "android-device") {
        const err = androidDevices.renameDevice(target, nextLabel);
        if (err) {
          renameError.value = err;
          return;
        }
      } else {
        webClient.renameDevice(target, nextLabel);
      }
      renamingDevice.value = null;
      toasts.success({ key: "peers.renamed" });
    } catch (caught) {
      renameError.value = describeApiError(caught, "peers.failed");
    } finally {
      renaming.value = false;
    }
  }

  function startRemoveDevice(device: UnifiedDeviceRow): void {
    if (!device.removeDisabled) {
      removalRequest.value = { kind: "device", device };
      removeError.value = null;
    }
  }

  function startRemoveChannel(device: UnifiedDeviceRow, channel: DeviceChannelBadge): void {
    if (!channel.active) {
      removalRequest.value = { kind: "channel", device, channel };
      removeError.value = null;
    }
  }

  function closeRemove(): void {
    if (!removingBusy.value) {
      removalRequest.value = null;
      removeError.value = null;
    }
  }

  async function confirmRemove(): Promise<void> {
    const req = removalRequest.value;
    if (!req || removingBusy.value) {
      return;
    }
    removingBusy.value = true;
    removeError.value = null;
    try {
      if (req.kind === "channel") {
        if (req.device.source === "local-peer") {
          await localPeers.removeChannel(req.channel);
        } else if (req.device.source === "android-device") {
          const err = androidDevices.removeChannel(req.device, req.channel);
          if (err) {
            removeError.value = err;
            return;
          }
        }
      } else if (req.device.source === "local-peer") {
        await localPeers.removeDevice(req.device);
      } else if (req.device.source === "android-device") {
        const err = androidDevices.removeDevice(req.device);
        if (err) {
          removeError.value = err;
          return;
        }
      } else {
        webClient.removeDevice(req.device);
      }
      removalRequest.value = null;
    } catch (caught) {
      removeError.value = translateMessage(describeApiError(caught, "peers.failed"));
    } finally {
      removingBusy.value = false;
    }
  }

  onActivated(() => {
    if (isLocalHostManager.value) {
      void localPeers.loadPeers();
    } else {
      androidDevices.refreshShellInfo();
    }
  });
</script>

<style scoped>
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
