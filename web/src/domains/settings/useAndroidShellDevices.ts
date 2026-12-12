import { computed, ref, type Ref } from "vue";
import { useI18n } from "vue-i18n";

import { buildUnreachableToastMessage } from "@/domains/remote/connectionsError";
import {
  formatEndpointTitle,
  normalizeEndpointOrigin,
  summarizeAndroidAuthState,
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
        if (detail.error === "local_network_permission_denied") {
          const message = detail.message || t(errorKey ?? "peers.failed");
          actionError.value = message;
          toasts.error({ key: errorKey ?? "peers.failed" });
          return;
        }
        const unreachableToast = buildUnreachableToastMessage(detail.device?.label);
        toasts.error(unreachableToast);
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
    const flatRows: UnifiedDeviceRow[] = [];
    for (const device of devices) {
      const sortedEndpoints = [...device.endpoints].sort(
        (left, right) => (left.mode === "lan" ? 0 : 1) - (right.mode === "lan" ? 0 : 1),
      );
      for (const endpoint of sortedEndpoints) {
        const isCurrent = Boolean(
          info?.activeDeviceId &&
          info.activeDeviceId === device.id &&
          info.activeEndpointId === endpoint.id,
        );
        const title = formatEndpointTitle(endpoint.origin, endpoint.mode, endpoint.serverDeviceId);
        flatRows.push({
          id: `${device.id}:${endpoint.id}`,
          label: device.label,
          icon: "monitor-cloud",
          isLocalSelf: false,
          channels: [
            {
              id: endpoint.id,
              mode: endpoint.mode,
              origin: normalizeEndpointOrigin(endpoint.origin),
              title,
              active: isCurrent,
              authorized: endpoint.authState === "authorized",
              androidEndpoint: endpoint,
            },
          ],
          address: title,
          isCurrent,
          canSwitch: options.standalone.value ? true : !isCurrent,
          canRefresh: true,
          canRename: true,
          canRemove: true,
          removeDisabled: isCurrent,
          statusBadge: summarizeAndroidAuthState([endpoint], isCurrent ? endpoint.id : null),
          source: "android-device",
          androidDevice: device,
          androidEndpoint: endpoint,
          serverDeviceId: endpoint.serverDeviceId || device.serverDeviceId || undefined,
        });
      }
    }
    return flatRows;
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
    const endpoint = device.androidEndpoint;
    if (!target || switchingDeviceId.value || pendingAction.value) {
      return;
    }
    switchingDeviceId.value = device.id;
    actionError.value = null;
    if (endpoint) {
      handleConnectResult(
        target.id,
        endpoint.id,
        connectAndroidDeviceEndpoint(target.id, endpoint.id),
      );
      return;
    }
    handleConnectResult(target.id, undefined, connectAndroidDevice(target.id));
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
    if (device.serverDeviceId && remote.accessMode.value === "gate") {
      remote.rememberInstance(device.serverDeviceId, nextLabel);
    } else if (device.isCurrent && remote.accessMode.value === "lan") {
      remote.renameLanLabel(nextLabel);
    }
    return null;
  }

  function removeDevice(device: UnifiedDeviceRow): string | null {
    if (!device.androidDevice) {
      return null;
    }
    const useEndpointRemoval =
      Boolean(device.androidEndpoint) && device.androidDevice.endpoints.length > 1;
    const result = useEndpointRemoval
      ? removeAndroidDeviceEndpoint(device.androidDevice.id, device.androidEndpoint!.id)
      : removeAndroidDevice(device.androidDevice.id);
    if (!result.ok) {
      return result.message || t(mapAndroidDeviceErrorKey(result.error));
    }
    refreshShellInfo(result.shellInfo);
    if (!useEndpointRemoval && device.serverDeviceId) {
      remote.forgetInstance(device.serverDeviceId);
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
    refreshActiveDevice,
    submitAdd,
    renameDevice,
    removeDevice,
  };
}
