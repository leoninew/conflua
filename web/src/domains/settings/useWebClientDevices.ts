import { computed, getCurrentScope, onScopeDispose, ref, type Ref } from "vue";
import { useI18n } from "vue-i18n";
import { useRouter } from "vue-router";

import type { ValidDeviceAddress } from "@/domains/remote/DeviceAddressDialog.vue";
import { resolveLanDeviceLabel } from "@/domains/remote/remoteDeviceLabel";
import {
  buildAuthorizedTarget,
  syncCurrentEndpointToAndroid,
  verifyRemoteAccess,
} from "@/domains/remote/remoteNavigation";
import {
  gatewayPreflightErrorKey,
  probeGatewayReachability,
  type GatewayPreflightResult,
} from "@/domains/settings/gatewayPreflight";
import {
  normalizeEndpointOrigin,
  type DeviceLiveStatus,
  type UnifiedDeviceRow,
} from "@/domains/settings/unifiedDeviceTypes";
import { ApiClientError } from "@/services/api";
import { checkGateAccess, checkLanAccess } from "@/services/pairingApi";
import {
  markAuthorized,
  markUnpaired,
  notifyRemoteRevoked,
  useRemoteContext,
} from "@/services/remoteContext";
import { useToastsStore } from "@/stores/toasts";

export function useWebClientDevices(options: { standalone: Ref<boolean> }) {
  const { t } = useI18n();
  const router = useRouter();
  const remote = useRemoteContext();
  const toasts = useToastsStore();

  const switchingDeviceId = ref<string | null>(null);
  const liveStatuses = ref<Record<string, DeviceLiveStatus>>({});
  const addBusy = ref(false);
  const addError = ref<string | null>(null);
  let probeController: AbortController | undefined;

  if (getCurrentScope()) {
    onScopeDispose(() => {
      probeController?.abort();
    });
  }

  function setLiveStatus(rowId: string, status: DeviceLiveStatus): void {
    liveStatuses.value = {
      ...liveStatuses.value,
      [rowId]: status,
    };
  }

  async function probeGateRow(instanceId: string, signal?: AbortSignal): Promise<void> {
    setLiveStatus(instanceId, "checking");
    try {
      const result = await checkGateAccess(instanceId, signal);
      if (signal?.aborted) {
        return;
      }
      setLiveStatus(instanceId, result.state === "offline" ? "offline" : "online");
    } catch (caught) {
      if (signal?.aborted) {
        return;
      }
      if (
        caught instanceof ApiClientError &&
        caught.kind === "http_error" &&
        (caught.code === "grant_revoked" || caught.code === "grant_missing")
      ) {
        setLiveStatus(instanceId, "online");
      } else {
        setLiveStatus(instanceId, "offline");
      }
    }
  }

  async function probeLanRow(rowId: string, signal?: AbortSignal): Promise<void> {
    setLiveStatus(rowId, "checking");
    try {
      const result = await checkLanAccess(signal);
      if (signal?.aborted) {
        return;
      }
      setLiveStatus(rowId, result && result.state !== "offline" ? "online" : "offline");
    } catch {
      if (!signal?.aborted) {
        setLiveStatus(rowId, "offline");
      }
    }
  }

  function probeAll(): void {
    probeController?.abort();
    const controller = new AbortController();
    probeController = controller;
    if (remote.accessMode.value === "gate") {
      for (const item of remote.knownInstances.value) {
        void probeGateRow(item.instanceId, controller.signal);
      }
      return;
    }
    if (remote.accessMode.value === "lan") {
      const lanRowId = remote.instanceId.value || "lan-current";
      void probeLanRow(lanRowId, controller.signal);
    }
  }

  async function probeRow(device: UnifiedDeviceRow): Promise<void> {
    if (device.source === "web-gate" && device.instanceId) {
      await probeGateRow(device.instanceId);
    } else if (device.source === "web-lan") {
      await probeLanRow(device.id);
    }
  }

  const rows = computed<UnifiedDeviceRow[]>(() => {
    const origin = typeof window !== "undefined" ? window.location.origin.replace(/\/+$/, "") : "";
    if (remote.accessMode.value === "gate") {
      return remote.knownInstances.value.map((item) => {
        const isCurrent = item.instanceId === remote.instanceId.value;
        const address = origin ? `${origin} · ${item.instanceId}` : item.instanceId;
        return {
          id: item.instanceId,
          label: item.label || item.instanceId,
          icon: "monitor-cloud",
          isLocalSelf: false,
          channels: [
            {
              id: `gate:${item.instanceId}`,
              mode: "gate",
              origin: normalizeEndpointOrigin(origin),
              title: address,
              active: isCurrent,
              authorized: isCurrent && remote.authState.value === "authorized",
            },
          ],
          address,
          isCurrent,
          canSwitch: options.standalone.value ? true : !isCurrent,
          canRefresh: true,
          canRename: true,
          canRemove: true,
          removeDisabled: isCurrent,
          liveStatus: liveStatuses.value[item.instanceId],
          source: "web-gate",
          instanceId: item.instanceId,
        };
      });
    }

    const lanLabel = resolveLanDeviceLabel({
      lanLabel: remote.lanLabel.value,
      hostname: typeof window !== "undefined" ? window.location.hostname : "",
      fallback: t("remoteAccess.lanTitle"),
    });

    return [
      {
        id: remote.instanceId.value || "lan-current",
        label: lanLabel,
        icon: "monitor-cloud",
        isLocalSelf: false,
        channels: [
          {
            id: "lan:current",
            mode: "lan",
            origin: normalizeEndpointOrigin(origin),
            title: origin,
            active: true,
            authorized: remote.authState.value === "authorized",
          },
        ],
        address: origin,
        isCurrent: true,
        canSwitch: options.standalone.value,
        canRefresh: true,
        canRename: true,
        canRemove: true,
        removeDisabled: true,
        liveStatus: liveStatuses.value[remote.instanceId.value || "lan-current"],
        source: "web-lan",
      },
    ];
  });

  async function switchGateInstance(
    instanceId: string,
    label?: string,
    rowId = instanceId,
    switchOptions?: { fromAdd?: boolean },
  ): Promise<void> {
    switchingDeviceId.value = rowId;
    const displayName = label?.trim() || instanceId;
    try {
      let state: "authorized" | "unpaired" | "revoked" | "offline" | "not_found";
      try {
        const result = await checkGateAccess(instanceId);
        state = result.state;
      } catch (caught) {
        if (caught instanceof ApiClientError && caught.kind === "http_error") {
          if (caught.code === "grant_revoked") {
            state = "revoked";
          } else if (caught.code === "grant_missing") {
            state = "unpaired";
          } else if (caught.code === "instance_not_found") {
            state = "not_found";
          } else {
            state = "offline";
          }
        } else {
          state = "offline";
        }
      }

      if (state === "offline" || state === "not_found") {
        setLiveStatus(rowId, "offline");
        if (switchOptions?.fromAdd) {
          toasts.info({ key: "peers.addedOffline" });
        } else if (state === "not_found") {
          toasts.error({
            key: "remote.instanceNotFoundNotice",
            params: { instanceId: displayName },
          });
        } else {
          toasts.error({
            key: "remote.offlineNotice",
            params: { instanceId: displayName },
          });
        }
        return;
      }

      setLiveStatus(rowId, "online");
      remote.enableRemoteMode(instanceId);
      remote.selectInstance(instanceId);
      if (state === "authorized") {
        markAuthorized(instanceId);
        syncCurrentEndpointToAndroid("authorized", { mode: "gate", instanceId, label });
        if (label) {
          remote.rememberInstance(instanceId, label);
        }
        await router.push(buildAuthorizedTarget(instanceId));
      } else {
        if (state === "revoked") {
          notifyRemoteRevoked("grant_revoked", { instanceId });
          syncCurrentEndpointToAndroid("revoked", { mode: "gate", instanceId, label });
        } else {
          markUnpaired();
          syncCurrentEndpointToAndroid("unpaired", { mode: "gate", instanceId, label });
        }
        await router.push({
          name: "remote-pair",
          query: { instance: instanceId },
        });
      }
    } finally {
      if (switchingDeviceId.value === rowId) {
        switchingDeviceId.value = null;
      }
    }
  }

  async function enterCurrentLanDevice(deviceId: string): Promise<void> {
    switchingDeviceId.value = deviceId;
    try {
      const instanceId = remote.instanceId.value;
      const access = instanceId ? await verifyRemoteAccess(instanceId) : "unpaired";
      if (access === "authorized") {
        setLiveStatus(deviceId, "online");
        await router.push({ name: "room" });
      } else if (access === "offline" || access === "not_found" || access === "error") {
        setLiveStatus(deviceId, "offline");
        const lanLabel = resolveLanDeviceLabel({
          lanLabel: remote.lanLabel.value,
          hostname: typeof window !== "undefined" ? window.location.hostname : "",
          fallback: t("remoteAccess.lanTitle"),
        });
        toasts.error({
          key: "remote.offlineNotice",
          params: { instanceId: lanLabel },
        });
      } else {
        setLiveStatus(deviceId, "online");
        await router.push({ name: "remote-pair" });
      }
    } finally {
      if (switchingDeviceId.value === deviceId) {
        switchingDeviceId.value = null;
      }
    }
  }

  async function navigateWithReachabilityCheck(
    probeOrigin: string,
    targetUrl: string,
  ): Promise<GatewayPreflightResult> {
    const check = await probeGatewayReachability(probeOrigin);
    if (!check.ok) {
      return check;
    }
    if (typeof window !== "undefined") {
      window.location.assign(targetUrl);
    }
    return check;
  }

  async function submitAdd(parsed: ValidDeviceAddress, label: string): Promise<boolean> {
    addError.value = null;
    const currentOrigin =
      typeof window !== "undefined" ? window.location.origin.replace(/\/+$/, "") : "";
    const normalizedOrigin = parsed.origin.replace(/\/+$/, "");

    if (parsed.mode === "gate") {
      if (remote.accessMode.value === "gate" && normalizedOrigin === currentOrigin) {
        remote.rememberInstance(parsed.instanceId, label || undefined);
        await switchGateInstance(parsed.instanceId, label || undefined, parsed.instanceId, {
          fromAdd: true,
        });
        return true;
      }
      addBusy.value = true;
      try {
        const probe = await navigateWithReachabilityCheck(normalizedOrigin, parsed.url);
        if (probe.ok) {
          return true;
        }
        addError.value = t(gatewayPreflightErrorKey(probe.reason));
        return false;
      } finally {
        addBusy.value = false;
      }
    }

    if (normalizedOrigin === currentOrigin) {
      if (label) {
        remote.renameLanLabel(label);
      }
      return true;
    }

    addBusy.value = true;
    try {
      const probe = await navigateWithReachabilityCheck(normalizedOrigin, normalizedOrigin);
      if (probe.ok) {
        return true;
      }
      addError.value = t(gatewayPreflightErrorKey(probe.reason));
      return false;
    } finally {
      addBusy.value = false;
    }
  }

  function renameDevice(device: UnifiedDeviceRow, nextLabel: string): void {
    if (device.source === "web-gate" && device.instanceId) {
      remote.rememberInstance(device.instanceId, nextLabel);
    } else if (device.source === "web-lan") {
      remote.renameLanLabel(nextLabel);
    }
  }

  function removeDevice(device: UnifiedDeviceRow): void {
    if (device.source === "web-gate" && device.instanceId) {
      remote.forgetInstance(device.instanceId);
    }
  }

  return {
    rows,
    switchingDeviceId,
    addBusy,
    addError,
    switchGateInstance,
    enterCurrentLanDevice,
    probeAll,
    probeRow,
    submitAdd,
    renameDevice,
    removeDevice,
  };
}
