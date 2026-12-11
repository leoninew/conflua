import { computed, ref, type Ref } from "vue";
import { useI18n } from "vue-i18n";

import {
  formatEndpointTitle,
  summarizeAndroidAuthState,
  type DeviceChannelBadge,
  type UnifiedDeviceRow,
} from "@/domains/settings/unifiedDeviceTypes";
import {
  mapAndroidDeviceErrorKey,
  useAndroidDeviceAction,
} from "@/domains/settings/useAndroidDeviceAction";
import type { MessageDescriptor } from "@/i18n";
import {
  addAndroidDeviceAddress,
  connectAndroidDevice,
  connectAndroidDeviceEndpoint,
  getAndroidShellInfo,
  reloadAndroidActiveDevice,
  removeAndroidDevice,
  removeAndroidDeviceEndpoint,
  renameAndroidDevice,
  type AndroidShellDeviceItem,
  type AndroidShellEndpointItem,
  type AndroidShellInfo,
} from "@/services/capacitorShell";
import { useRemoteContext } from "@/services/remoteContext";
import { useToastsStore } from "@/stores/toasts";

export function useAndroidShellDevices(options: {
  standalone: Ref<boolean>;
  enterSameOriginEndpoint: (
    endpoint: AndroidShellEndpointItem,
    device?: AndroidShellDeviceItem | null,
  ) => Promise<void>;
  onAddDialogClose: () => void;
}) {
  const { t } = useI18n();
  const remote = useRemoteContext();
  const toasts = useToastsStore();

  const shellInfo = ref<AndroidShellInfo | null>(getAndroidShellInfo());
  const switchingDeviceId = ref<string | null>(null);
  const actionError = ref<string | null>(null);
  const addBusy = ref(false);
  const addError = ref<string | null>(null);

  function refreshShellInfo(next?: AndroidShellInfo | null): void {
    shellInfo.value = next ?? getAndroidShellInfo();
  }

  function showOfflineAddNotice(errorCode?: string): void {
    if (errorCode === "local_network_permission_denied") {
      toasts.error({ key: "gateways.localNetworkPermissionDenied" });
    } else {
      toasts.info({ key: "peers.addedOffline" });
    }
  }

  const deviceAction = useAndroidDeviceAction<"add" | "connect">({
    onResult(current, detail, errorKey) {
      refreshShellInfo(detail.shellInfo);
      if (current.meta === "add") {
        addBusy.value = false;
        if (!detail.ok) {
          addError.value = detail.message || t(errorKey ?? "peers.failed");
          return;
        }
        options.onAddDialogClose();
        if (detail.sameOrigin && detail.endpoint) {
          void options.enterSameOriginEndpoint(detail.endpoint, detail.device);
          return;
        }
        if (detail.reachable === false) {
          showOfflineAddNotice(detail.error);
          return;
        }
        toasts.success({ key: "peers.saved" });
        return;
      }

      switchingDeviceId.value = null;
      if (!detail.ok) {
        if (detail.error === "device_offline") {
          const name = detail.device?.label || t("peers.hostsTitle");
          toasts.error({ key: "remote.offlineNotice", params: { instanceId: name } });
          return;
        }
        const message = detail.message || t(errorKey ?? "peers.failed");
        actionError.value = message;
        toasts.error({ key: errorKey ?? "peers.failed" });
        return;
      }
      if (detail.sameOrigin && detail.endpoint) {
        void options.enterSameOriginEndpoint(detail.endpoint, detail.device);
      }
    },
    onTimeout(current, errorKey) {
      const message = t(errorKey);
      if (current.meta === "add") {
        addBusy.value = false;
        addError.value = message;
      } else {
        switchingDeviceId.value = null;
        actionError.value = message;
      }
      toasts.error({ key: errorKey });
    },
  });

  const pendingAction = deviceAction.pending;

  const rows = computed<UnifiedDeviceRow[]>(() => {
    const info = shellInfo.value;
    const devices = info?.devices ?? [];
    return devices.map((device) => {
      const isCurrent = Boolean(info?.activeDeviceId && info.activeDeviceId === device.id);
      const sortedEndpoints = [...device.endpoints].sort(
        (left, right) => (left.mode === "lan" ? 0 : 1) - (right.mode === "lan" ? 0 : 1),
      );
      return {
        id: device.id,
        label: device.label,
        icon: "monitor-cloud",
        isLocalSelf: false,
        channels: sortedEndpoints.map((endpoint) => ({
          id: endpoint.id,
          mode: endpoint.mode,
          title: formatEndpointTitle(endpoint.origin, endpoint.mode, endpoint.instanceId),
          active: isCurrent && info?.activeEndpointId === endpoint.id,
          authorized: endpoint.authState === "authorized",
          androidEndpoint: endpoint,
        })),
        address: sortedEndpoints
          .map((endpoint) =>
            formatEndpointTitle(endpoint.origin, endpoint.mode, endpoint.instanceId),
          )
          .join(" / "),
        isCurrent,
        canSwitch: options.standalone.value ? true : !isCurrent,
        canRefresh: isCurrent,
        canRename: true,
        canRemove: true,
        removeDisabled: isCurrent,
        statusBadge: summarizeAndroidAuthState(sortedEndpoints, info?.activeEndpointId),
        source: "android-device",
        androidDevice: device,
        instanceId: device.instanceId || undefined,
      };
    });
  });

  function handleConnectResult(
    deviceId: string,
    endpointId: string | undefined,
    result: ReturnType<typeof connectAndroidDevice>,
  ): void {
    refreshShellInfo(result.shellInfo);
    if (!result.ok) {
      switchingDeviceId.value = null;
      const errorKey = mapAndroidDeviceErrorKey(result.error);
      actionError.value = result.message || t(errorKey);
      toasts.error({ key: errorKey });
      return;
    }
    if (result.pending) {
      deviceAction.start({
        requestId: result.requestId,
        deviceId,
        endpointId,
        action: "connect",
        meta: "connect",
      });
      return;
    }
    switchingDeviceId.value = null;
    if (result.sameOrigin && result.endpoint) {
      void options.enterSameOriginEndpoint(result.endpoint, result.device);
    }
  }

  function connectDevice(device: UnifiedDeviceRow): void {
    const target = device.androidDevice;
    if (!target || switchingDeviceId.value || pendingAction.value) {
      return;
    }
    switchingDeviceId.value = device.id;
    actionError.value = null;
    handleConnectResult(target.id, undefined, connectAndroidDevice(target.id));
  }

  function connectChannel(device: UnifiedDeviceRow, channel: DeviceChannelBadge): void {
    const target = device.androidDevice;
    const endpoint = channel.androidEndpoint;
    if (!target || !endpoint || switchingDeviceId.value || pendingAction.value) {
      return;
    }
    switchingDeviceId.value = device.id;
    actionError.value = null;
    handleConnectResult(
      target.id,
      endpoint.id,
      connectAndroidDeviceEndpoint(target.id, endpoint.id),
    );
  }

  function refreshActiveDevice(): void {
    if (switchingDeviceId.value || pendingAction.value) {
      return;
    }
    reloadAndroidActiveDevice();
  }

  function submitAdd(rawAddress: string, label: string): void {
    addError.value = null;
    const result = addAndroidDeviceAddress(rawAddress, label, true);
    refreshShellInfo(result.shellInfo);
    if (!result.ok) {
      addError.value = result.message || t(mapAndroidDeviceErrorKey(result.error));
      return;
    }
    if (result.pending) {
      addBusy.value = true;
      deviceAction.start({
        requestId: result.requestId,
        deviceId: result.device?.id,
        endpointId: result.endpoint?.id,
        action: "add",
        meta: "add",
      });
      return;
    }
    options.onAddDialogClose();
    if (result.sameOrigin && result.endpoint) {
      void options.enterSameOriginEndpoint(result.endpoint, result.device);
      return;
    }
    if (result.reachable === false) {
      showOfflineAddNotice(result.error);
      return;
    }
    toasts.success({ key: "peers.saved" });
  }

  function renameDevice(device: UnifiedDeviceRow, nextLabel: string): MessageDescriptor | null {
    if (!device.androidDevice) {
      return null;
    }
    const result = renameAndroidDevice(device.androidDevice.id, nextLabel);
    if (!result.ok) {
      return { key: mapAndroidDeviceErrorKey(result.error) };
    }
    refreshShellInfo(result.shellInfo);
    if (device.instanceId && remote.accessMode.value === "gate") {
      remote.rememberInstance(device.instanceId, nextLabel);
    } else if (device.isCurrent && remote.accessMode.value === "lan") {
      remote.renameLanLabel(nextLabel);
    }
    return null;
  }

  function removeChannel(device: UnifiedDeviceRow, channel: DeviceChannelBadge): string | null {
    if (!device.androidDevice || !channel.androidEndpoint) {
      return null;
    }
    const result = removeAndroidDeviceEndpoint(device.androidDevice.id, channel.androidEndpoint.id);
    if (!result.ok) {
      return result.message || t(mapAndroidDeviceErrorKey(result.error));
    }
    refreshShellInfo(result.shellInfo);
    return null;
  }

  function removeDevice(device: UnifiedDeviceRow): string | null {
    if (!device.androidDevice) {
      return null;
    }
    const result = removeAndroidDevice(device.androidDevice.id);
    if (!result.ok) {
      return result.message || t(mapAndroidDeviceErrorKey(result.error));
    }
    refreshShellInfo(result.shellInfo);
    if (device.instanceId) {
      remote.forgetInstance(device.instanceId);
    }
    return null;
  }

  return {
    rows,
    switchingDeviceId,
    actionError,
    pendingAction,
    addBusy,
    addError,
    refreshShellInfo,
    connectDevice,
    connectChannel,
    refreshActiveDevice,
    submitAdd,
    renameDevice,
    removeChannel,
    removeDevice,
  };
}
