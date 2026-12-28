import { computed, getCurrentScope, onScopeDispose, ref, type Ref } from "vue";
import { useI18n } from "vue-i18n";
import { useRouter, type RouteLocationRaw } from "vue-router";

import {
  checkEntryAssetsChanged,
  triggerServiceWorkerUpdate,
} from "@/domains/remote/assetVersionProbe";
import { buildUnreachableToastMessage } from "@/domains/remote/connectionsError";
import type { ValidDeviceAddress } from "@/domains/remote/DeviceAddressDialog.vue";
import { resolveLanDeviceLabel } from "@/domains/remote/remoteDeviceLabel";
import {
  applyAccessState,
  buildAuthorizedTarget,
  classifyGateAccessError,
  markSkipMobileWebColdSplash,
  trySilentAndroidDeviceAuth,
  verifyRemoteAccess,
  type RemoteAccessVerificationResult,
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
import { checkGateAccess, checkLanAccess } from "@/services/pairingApi";
import { enableLanMode, setPendingDeviceLabel, useRemoteContext } from "@/services/remoteContext";
import { resetInstanceStores } from "@/stores/remoteSession";
import { useToastsStore } from "@/stores/toasts";

export function useWebClientDevices(options: { standalone: Ref<boolean> }) {
  const { t } = useI18n();
  const router = useRouter();
  const remote = useRemoteContext();
  const toasts = useToastsStore();

  const switchingDeviceId = ref<string | null>(null);
  const refreshingDeviceId = ref<string | null>(null);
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

  async function probeGateRow(serverDeviceId: string, signal?: AbortSignal): Promise<void> {
    setLiveStatus(serverDeviceId, "checking");
    try {
      const result = await checkGateAccess(serverDeviceId, signal);
      if (signal?.aborted) {
        return;
      }
      setLiveStatus(serverDeviceId, result.state === "offline" ? "offline" : "online");
    } catch (caught) {
      if (signal?.aborted) {
        return;
      }
      const classified = classifyGateAccessError(caught);
      setLiveStatus(
        serverDeviceId,
        classified.state === "revoked" || classified.state === "unpaired" ? "online" : "offline",
      );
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
        void probeGateRow(item.serverDeviceId, controller.signal);
      }
      return;
    }
    if (remote.accessMode.value === "lan") {
      const lanRowId = remote.serverDeviceId.value || "lan-current";
      void probeLanRow(lanRowId, controller.signal);
    }
  }

  async function probeRow(device: UnifiedDeviceRow): Promise<void> {
    if (device.source === "web-gate" && device.serverDeviceId) {
      await probeGateRow(device.serverDeviceId);
    } else if (device.source === "web-lan") {
      await probeLanRow(device.id);
    }
  }

  const rows = computed<UnifiedDeviceRow[]>(() => {
    const origin =
      typeof window !== "undefined" ? normalizeEndpointOrigin(window.location.origin) : "";
    if (remote.accessMode.value === "gate") {
      return remote.knownInstances.value.map((item) => {
        const isCurrent = item.serverDeviceId === remote.serverDeviceId.value;
        const address = origin ? `${origin} · ${item.serverDeviceId}` : item.serverDeviceId;
        return {
          id: item.serverDeviceId,
          label: item.label || item.serverDeviceId,
          icon: "monitor-cloud",
          isLocalSelf: false,
          channels: [
            {
              id: `gate:${item.serverDeviceId}`,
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
          liveStatus: liveStatuses.value[item.serverDeviceId],
          source: "web-gate",
          serverDeviceId: item.serverDeviceId,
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
        id: remote.serverDeviceId.value || "lan-current",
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
        liveStatus: liveStatuses.value[remote.serverDeviceId.value || "lan-current"],
        source: "web-lan",
      },
    ];
  });

  type GateProbeState = "authorized" | "unpaired" | "revoked" | "offline" | "not_found";

  async function probeGateTarget(serverDeviceId: string): Promise<GateProbeState> {
    try {
      const result = await checkGateAccess(serverDeviceId);
      return result.state;
    } catch (caught) {
      const classified = classifyGateAccessError(caught);
      if (
        classified.state === "revoked" ||
        classified.state === "unpaired" ||
        classified.state === "not_found"
      ) {
        return classified.state;
      }
      return "offline";
    }
  }

  async function switchGateInstance(
    serverDeviceId: string,
    label?: string,
    rowId = serverDeviceId,
  ): Promise<void> {
    switchingDeviceId.value = rowId;
    const displayName = label?.trim() || serverDeviceId;
    try {
      const state = await probeGateTarget(serverDeviceId);

      if (state === "offline" || state === "not_found") {
        setLiveStatus(rowId, "offline");
        toasts.error(buildUnreachableToastMessage(displayName));
        return;
      }

      setLiveStatus(rowId, "online");
      remote.enableRemoteMode(serverDeviceId);
      remote.selectInstance(serverDeviceId);
      applyAccessState(state, { serverDeviceId }, { mode: "gate", label });
      if (state === "authorized") {
        await router.push(buildAuthorizedTarget(serverDeviceId));
      } else {
        await router.push({
          name: "remote-pair",
          query: { device: serverDeviceId },
        });
      }
    } finally {
      if (switchingDeviceId.value === rowId) {
        switchingDeviceId.value = null;
      }
    }
  }

  async function probeLanActiveAccess(): Promise<RemoteAccessVerificationResult> {
    const serverDeviceId = remote.serverDeviceId.value;
    if (serverDeviceId) {
      return verifyRemoteAccess(serverDeviceId);
    }
    try {
      const lan = await checkLanAccess();
      if (!lan) {
        return "offline";
      }
      enableLanMode(lan.serverDeviceId, lan.label);
      applyAccessState(
        lan.state,
        { serverDeviceId: lan.serverDeviceId },
        { mode: "lan", label: lan.label },
      );
      return lan.state;
    } catch {
      return "offline";
    }
  }

  async function refreshActiveDevice(
    device: UnifiedDeviceRow,
    returnTarget?: RouteLocationRaw | null,
  ): Promise<void> {
    if (refreshingDeviceId.value || switchingDeviceId.value) {
      return;
    }
    refreshingDeviceId.value = device.id;
    try {
      triggerServiceWorkerUpdate();
      const assetsChangedPromise = checkEntryAssetsChanged("/");
      if (device.source === "web-gate" && device.serverDeviceId) {
        const serverDeviceId = device.serverDeviceId;
        const [state, assetsChanged] = await Promise.all([
          probeGateTarget(serverDeviceId),
          assetsChangedPromise,
        ]);
        if (state === "offline" || state === "not_found") {
          setLiveStatus(device.id, "offline");
          toasts.error(buildUnreachableToastMessage(device.label));
          return;
        }
        setLiveStatus(device.id, "online");
        remote.enableRemoteMode(serverDeviceId);
        remote.selectInstance(serverDeviceId);
        applyAccessState(state, { serverDeviceId }, { mode: "gate", label: device.label });
        if (state !== "authorized") {
          await router.push({
            name: "remote-pair",
            query: { device: serverDeviceId },
          });
          return;
        }
        const target = returnTarget ?? buildAuthorizedTarget(serverDeviceId);
        if (assetsChanged && typeof window !== "undefined") {
          markSkipMobileWebColdSplash();
          window.location.assign(router.resolve(target).href);
          return;
        }
        resetInstanceStores();
        await router.push(target);
        return;
      }

      if (device.source === "web-lan") {
        const [access, assetsChanged] = await Promise.all([
          probeLanActiveAccess(),
          assetsChangedPromise,
        ]);
        if (access === "offline" || access === "not_found" || access === "error") {
          setLiveStatus(device.id, "offline");
          const lanLabel = resolveLanDeviceLabel({
            lanLabel: remote.lanLabel.value,
            hostname: typeof window !== "undefined" ? window.location.hostname : "",
            fallback: t("remoteAccess.lanTitle"),
          });
          toasts.error(buildUnreachableToastMessage(lanLabel));
          return;
        }
        setLiveStatus(device.id, "online");
        if (access !== "authorized") {
          await router.push({ name: "remote-pair" });
          return;
        }
        const target = returnTarget ?? { name: "room" };
        if (assetsChanged && typeof window !== "undefined") {
          markSkipMobileWebColdSplash();
          window.location.assign(router.resolve(target).href);
          return;
        }
        resetInstanceStores();
        await router.push(target);
      }
    } finally {
      if (refreshingDeviceId.value === device.id) {
        refreshingDeviceId.value = null;
      }
    }
  }

  async function enterCurrentLanDevice(deviceId: string): Promise<void> {
    switchingDeviceId.value = deviceId;
    try {
      const serverDeviceId = remote.serverDeviceId.value;
      const access = serverDeviceId ? await verifyRemoteAccess(serverDeviceId) : "unpaired";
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
        toasts.error(buildUnreachableToastMessage(lanLabel));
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
      typeof window !== "undefined" ? normalizeEndpointOrigin(window.location.origin) : "";
    const normalizedOrigin = normalizeEndpointOrigin(parsed.origin);

    if (parsed.mode === "gate") {
      if (remote.accessMode.value === "gate" && normalizedOrigin === currentOrigin) {
        addBusy.value = true;
        try {
          const state = await probeGateTarget(parsed.serverDeviceId);
          if (state === "offline") {
            addError.value = t("remote.offlineNotice", { serverDeviceId: parsed.serverDeviceId });
            return false;
          }
          if (state === "not_found") {
            addError.value = t("remote.instanceNotFoundNotice", {
              serverDeviceId: parsed.serverDeviceId,
            });
            return false;
          }
          const trimmedLabel = label.trim() || undefined;
          setLiveStatus(parsed.serverDeviceId, "online");
          if (state === "authorized") {
            if (options.standalone.value) {
              remote.enableRemoteMode(parsed.serverDeviceId);
              remote.selectInstance(parsed.serverDeviceId);
              applyAccessState(
                "authorized",
                { serverDeviceId: parsed.serverDeviceId },
                { mode: "gate", label: trimmedLabel },
              );
              await router.push(buildAuthorizedTarget(parsed.serverDeviceId));
            } else {
              remote.rememberInstance(parsed.serverDeviceId, trimmedLabel);
              toasts.success({ key: "peers.saved" });
            }
            return true;
          }
          if (trimmedLabel) {
            setPendingDeviceLabel(parsed.serverDeviceId, trimmedLabel);
          }
          remote.enableRemoteMode(parsed.serverDeviceId);
          remote.selectInstance(parsed.serverDeviceId);
          if (await trySilentAndroidDeviceAuth(parsed.serverDeviceId)) {
            if (options.standalone.value) {
              await router.push(buildAuthorizedTarget(parsed.serverDeviceId));
            } else {
              toasts.success({ key: "peers.saved" });
            }
            return true;
          }
          applyAccessState(
            state,
            { serverDeviceId: parsed.serverDeviceId },
            { mode: "gate", label: trimmedLabel },
          );
          await router.push({
            name: "remote-pair",
            query: { device: parsed.serverDeviceId },
          });
          return true;
        } finally {
          addBusy.value = false;
        }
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
    if (device.source === "web-gate" && device.serverDeviceId) {
      remote.rememberInstance(device.serverDeviceId, nextLabel);
    } else if (device.source === "web-lan") {
      remote.renameLanLabel(nextLabel);
    }
  }

  function removeDevice(device: UnifiedDeviceRow): void {
    if (device.source === "web-gate" && device.serverDeviceId) {
      remote.forgetInstance(device.serverDeviceId);
    }
  }

  return {
    rows,
    switchingDeviceId,
    refreshingDeviceId,
    addBusy,
    addError,
    switchGateInstance,
    refreshActiveDevice,
    enterCurrentLanDevice,
    probeAll,
    probeRow,
    submitAdd,
    renameDevice,
    removeDevice,
  };
}
