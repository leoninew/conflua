import {
  computed,
  inject,
  onScopeDispose,
  provide,
  ref,
  watch,
  type ComputedRef,
  type InjectionKey,
  type Ref,
} from "vue";
import { useI18n } from "vue-i18n";
import { useRoute, useRouter } from "vue-router";

import {
  buildUnreachableToastMessage,
  describePeerSwitchError,
  probeGateConnectionRetry,
} from "@/domains/remote/connectionsError";
import {
  useOptionalDesktopPeerSwitcher,
  type DesktopPeerSwitcherState,
} from "@/domains/remote/desktopPeerSwitcher";
import {
  buildAndroidShuttleEntries,
  buildDesktopShuttleEntries,
  buildGateShuttleEntries,
  formatRepositoryShortName,
  hasCrossDeviceShuttleTargets,
  normalizeRepositoryKey,
  readGateProjectIndex,
  writeGateDeviceProjects,
  type GateProjectIndexMap,
  type ShuttleDeviceEntry,
  type ShuttleLiveStatus,
  type ShuttleRoomItem,
} from "@/domains/remote/projectShuttle";
import { applyAccessState, classifyGateAccessError } from "@/domains/remote/remoteNavigation";
import { isWorkspaceRouteName } from "@/domains/remote/workspaceReturn";
import { i18n } from "@/i18n";
import {
  canUseAndroidDeviceProjects,
  connectAndroidDeviceProject,
  getAndroidDeviceProjectsIndex,
  getAndroidShellInfo,
  isAndroidShell,
  onAndroidDeviceProjectSwitchResult,
  onAndroidDeviceStatusesChanged,
  probeAndroidDeviceStatuses,
  syncAndroidDeviceProjects,
  type AndroidDeviceProjectsIndex,
  type AndroidDeviceProjectSummary,
} from "@/services/capacitorShell";
import { activePeer, useRemoteContext } from "@/services/remoteContext";
import {
  checkPeerAccess,
  fetchPeerProjectsIndex,
  type PeerProjectsIndex,
  type RemotePeerTargetView,
} from "@/services/remotePeersApi";
import { fetchRoomsForGateDevice } from "@/services/roomApi";
import { browserStorage, type JSONStorage } from "@/services/storage";
import { useRoomsStore } from "@/stores/rooms";
import { useToastsStore } from "@/stores/toasts";

export type ProjectShuttleSourceMode = "desktop" | "android" | "gate" | "none";

export interface ProjectShuttleState {
  mode: ComputedRef<ProjectShuttleSourceMode>;
  visible: ComputedRef<boolean>;
  loading: ComputedRef<boolean>;
  repositoryKey: ComputedRef<string | null>;
  repositoryShortName: ComputedRef<string>;
  entries: ComputedRef<ShuttleDeviceEntry[]>;
  deviceCount: ComputedRef<number>;
  refreshing: Ref<boolean>;
  switchingKey: Ref<string | null>;
  refreshOnOpen: () => void;
  refreshNow: () => void;
  shuttleTo: (entry: ShuttleDeviceEntry, room: ShuttleRoomItem) => Promise<boolean>;
}

const projectShuttleKey: InjectionKey<ProjectShuttleState> = Symbol.for(
  "conflua:project-device-shuttle",
);
const ANDROID_SWITCH_TIMEOUT_MS = 25_000;
const ANDROID_STATUS_PROBE_TIMEOUT_MS = 10_000;
const INDEX_FRESH_MS = 15_000;

function hasUnknownSiblingStatus(entries: readonly ShuttleDeviceEntry[]): boolean {
  return entries.some((entry) => !entry.isCurrentDevice && entry.liveStatus === "unknown");
}

function safeBrowserStorage(): JSONStorage | null {
  try {
    return browserStorage();
  } catch {
    return null;
  }
}

export function provideProjectShuttle(options: {
  canRunWorkspaceSession: Readonly<Ref<boolean>>;
  peerSwitcher?: DesktopPeerSwitcherState;
}): ProjectShuttleState {
  const { t } = useI18n();
  const route = useRoute();
  const router = useRouter();
  const remote = useRemoteContext();
  const roomsStore = useRoomsStore();
  const toasts = useToastsStore();
  const peerSwitcher = options.peerSwitcher ?? useOptionalDesktopPeerSwitcher();

  const desktopIndex = ref<PeerProjectsIndex | null>(null);
  const androidIndex = ref<AndroidDeviceProjectsIndex | null>(null);
  const androidLiveStatuses = ref<Record<string, ShuttleLiveStatus>>({});
  const gateProjectIndex = ref<GateProjectIndexMap>(readGateProjectIndex(safeBrowserStorage()));
  const gateLiveStatuses = ref<Record<string, ShuttleLiveStatus>>({});
  const desktopLoading = ref(false);
  const gateLoading = ref(false);
  const gateProbedForScope = ref("");
  const refreshing = ref(false);
  const switchingKey = ref<string | null>(null);

  let desktopFetchController: AbortController | undefined;
  let gateFetchController: AbortController | undefined;
  let desktopFetchedAt = 0;
  let gateFetchedAt = 0;
  let lastPeersRevision = peerSwitcher?.peersRevision.value ?? 0;
  let lastAndroidSyncSignature = "";
  let initialGateFetchedForScope = "";
  let androidProbePending = false;
  let androidProbeTimer: ReturnType<typeof setTimeout> | undefined;
  let pendingAndroidSwitch:
    | { requestId?: string; deviceId: string; label: string; timer: ReturnType<typeof setTimeout> }
    | undefined;

  const isWorkspaceRoute = computed(() => isWorkspaceRouteName(route.name));

  const currentRoomId = computed<string | undefined>(() => {
    if (!options.canRunWorkspaceSession.value || !isWorkspaceRoute.value) {
      return undefined;
    }
    const paramRoomId = typeof route.params.roomId === "string" ? route.params.roomId.trim() : "";
    if (paramRoomId && roomsStore.rooms.some((room) => room.id === paramRoomId)) {
      return paramRoomId;
    }
    return roomsStore.recentRoomId;
  });

  const currentRoom = computed(() =>
    currentRoomId.value
      ? roomsStore.rooms.find((room) => room.id === currentRoomId.value)
      : undefined,
  );

  const repositoryKey = computed(() => normalizeRepositoryKey(currentRoom.value?.repositoryKey));
  const repositoryShortName = computed(() => formatRepositoryShortName(repositoryKey.value));

  const mode = computed<ProjectShuttleSourceMode>(() => {
    if (peerSwitcher?.available.value) {
      return "desktop";
    }
    if (isAndroidShell()) {
      return "android";
    }
    if (remote.accessMode.value === "gate") {
      return "gate";
    }
    return "none";
  });

  const entries = computed<ShuttleDeviceEntry[]>(() => {
    const key = repositoryKey.value;
    if (!key || !options.canRunWorkspaceSession.value || !isWorkspaceRoute.value) {
      return [];
    }
    if (mode.value === "desktop") {
      return buildDesktopShuttleEntries({
        currentRepositoryKey: key,
        currentRoomId: currentRoomId.value,
        activePeerTarget: activePeer.value,
        index: desktopIndex.value,
        targets: peerSwitcher?.targets.value ?? [],
        localFallbackLabel: peerSwitcher?.localLabel.value || t("peers.local"),
        liveStatuses: peerSwitcher?.liveStatuses.value,
        currentRooms: roomsStore.rooms,
      });
    }
    if (mode.value === "android") {
      return buildAndroidShuttleEntries({
        currentRepositoryKey: key,
        currentRoomId: currentRoomId.value,
        index: androidIndex.value,
        shellInfo: getAndroidShellInfo(),
        liveStatuses: androidLiveStatuses.value,
        currentRooms: roomsStore.rooms,
      });
    }
    if (mode.value === "gate") {
      return buildGateShuttleEntries({
        currentRepositoryKey: key,
        currentRoomId: currentRoomId.value,
        currentServerDeviceId: remote.serverDeviceId.value,
        knownInstances: remote.knownInstances.value,
        projectIndex: gateProjectIndex.value,
        liveStatuses: gateLiveStatuses.value,
        currentRooms: roomsStore.rooms,
      });
    }
    return [];
  });

  const hasDesktopCandidatePeers = computed(
    () => mode.value === "desktop" && (peerSwitcher?.targets.value.length ?? 0) > 0,
  );
  const currentGateScopeKey = computed(() => {
    if (mode.value !== "gate" || !remote.serverDeviceId.value) {
      return "";
    }
    const others = remote.knownInstances.value
      .map((item) => item.serverDeviceId)
      .filter((id) => id !== remote.serverDeviceId.value);
    return others.length > 0 ? `${remote.serverDeviceId.value}|${others.join(",")}` : "";
  });
  const hasGateCandidatePeers = computed(() => Boolean(currentGateScopeKey.value));
  const visible = computed(() => {
    if (hasCrossDeviceShuttleTargets(entries.value)) {
      return true;
    }
    return (
      mode.value === "gate" &&
      options.canRunWorkspaceSession.value &&
      isWorkspaceRoute.value &&
      Boolean(repositoryKey.value) &&
      hasGateCandidatePeers.value &&
      gateProbedForScope.value !== currentGateScopeKey.value
    );
  });
  const deviceCount = computed(() => entries.value.length);
  const loading = computed(() => {
    if (
      !options.canRunWorkspaceSession.value ||
      !isWorkspaceRoute.value ||
      !repositoryKey.value ||
      visible.value
    ) {
      return false;
    }
    if (mode.value === "desktop") {
      return desktopLoading.value && hasDesktopCandidatePeers.value;
    }
    if (mode.value === "gate") {
      return gateLoading.value && hasGateCandidatePeers.value;
    }
    return false;
  });

  function clearPendingAndroidSwitch(): void {
    if (pendingAndroidSwitch) {
      clearTimeout(pendingAndroidSwitch.timer);
      pendingAndroidSwitch = undefined;
    }
    if (switchingKey.value?.startsWith("android:")) {
      switchingKey.value = null;
    }
  }

  function showAndroidSwitchFailureToast(deviceLabel: string, errorCode?: string): void {
    if (errorCode === "permission_denied") {
      toasts.error({ key: "shuttle.permissionDenied", params: { name: deviceLabel } });
      return;
    }
    if (errorCode === "ssl_error") {
      toasts.error({ key: "shuttle.sslError", params: { name: deviceLabel } });
      return;
    }
    if (
      errorCode &&
      errorCode !== "device_offline" &&
      errorCode !== "network_error" &&
      errorCode !== "upstream_timeout" &&
      i18n.global.te(`errors.${errorCode}`)
    ) {
      toasts.error({ key: `errors.${errorCode}` });
      return;
    }
    toasts.error(buildUnreachableToastMessage(deviceLabel));
  }

  function clearAndroidProbeState(): void {
    androidProbePending = false;
    if (androidProbeTimer !== undefined) {
      clearTimeout(androidProbeTimer);
      androidProbeTimer = undefined;
    }
    if (mode.value === "android") {
      refreshing.value = false;
    }
  }

  function triggerAndroidStatusProbe(showRefreshState: boolean): void {
    if (mode.value !== "android" || !options.canRunWorkspaceSession.value) {
      return;
    }
    const started = probeAndroidDeviceStatuses();
    if (!started) {
      clearAndroidProbeState();
      return;
    }
    androidProbePending = true;
    if (showRefreshState) {
      refreshing.value = true;
    }
    if (androidProbeTimer !== undefined) {
      clearTimeout(androidProbeTimer);
    }
    androidProbeTimer = setTimeout(() => {
      clearAndroidProbeState();
    }, ANDROID_STATUS_PROBE_TIMEOUT_MS);
  }

  const stopAndroidStatusesListener = onAndroidDeviceStatusesChanged((detail) => {
    const next: Record<string, ShuttleLiveStatus> = { ...androidLiveStatuses.value };
    let changed = false;
    for (const [deviceId, status] of Object.entries(detail.statuses)) {
      if (status === "unknown" && next[deviceId] && next[deviceId] !== "unknown") {
        continue;
      }
      if (next[deviceId] !== status) {
        next[deviceId] = status;
        changed = true;
      }
    }
    if (changed) {
      androidLiveStatuses.value = next;
    }
    if (androidProbePending) {
      const stillChecking = Object.values(detail.statuses).some((status) => status === "checking");
      if (!stillChecking) {
        clearAndroidProbeState();
      }
    }
  });

  const stopAndroidResultListener = onAndroidDeviceProjectSwitchResult((detail) => {
    if (detail.ok) {
      if (detail.deviceId) {
        androidLiveStatuses.value = {
          ...androidLiveStatuses.value,
          [detail.deviceId]: "online",
        };
      }
      clearPendingAndroidSwitch();
      return;
    }
    const pending = pendingAndroidSwitch;
    if (
      pending &&
      detail.requestId &&
      pending.requestId &&
      detail.requestId !== pending.requestId
    ) {
      return;
    }
    if (
      detail.deviceId &&
      (detail.error === "device_offline" ||
        detail.error === "network_error" ||
        detail.error === "upstream_timeout")
    ) {
      androidLiveStatuses.value = {
        ...androidLiveStatuses.value,
        [detail.deviceId]: "offline",
      };
    }
    const matchedEntry = entries.value.find(
      (entry) =>
        entry.switchPayload.kind === "android" && entry.switchPayload.deviceId === detail.deviceId,
    );
    const label = pending?.label || matchedEntry?.label || detail.deviceId;
    clearPendingAndroidSwitch();
    showAndroidSwitchFailureToast(label, detail.error);
  });

  function isDesktopIndexFresh(): boolean {
    return desktopIndex.value !== null && Date.now() - desktopFetchedAt < INDEX_FRESH_MS;
  }

  function isGateIndexFresh(): boolean {
    return gateFetchedAt > 0 && Date.now() - gateFetchedAt < INDEX_FRESH_MS;
  }

  function syncDesktopPeerLiveStatuses(next: PeerProjectsIndex, forceRefresh: boolean): void {
    if (!peerSwitcher) {
      return;
    }
    for (const peer of next.peers) {
      const targetIds = Array.from(
        new Set([...peer.targetIds, ...(peer.preferredTargetId ? [peer.preferredTargetId] : [])]),
      ).filter(Boolean);
      if (targetIds.length === 0) {
        continue;
      }
      if (peer.liveStatus === "offline") {
        for (const targetId of targetIds) {
          const current = peerSwitcher.liveStatuses.value[targetId];
          if (current !== "checking" && (forceRefresh || !current)) {
            peerSwitcher.setLiveStatus(targetId, "offline");
          }
        }
        continue;
      }
      if (peer.liveStatus === "online") {
        if (targetIds.length === 1) {
          const targetId = targetIds[0]!;
          const current = peerSwitcher.liveStatuses.value[targetId];
          if (current !== "checking" && (forceRefresh || !current)) {
            peerSwitcher.setLiveStatus(targetId, "online");
          }
        } else {
          const hasAnyStatus = targetIds.some((id) => Boolean(peerSwitcher.liveStatuses.value[id]));
          const hasOnlineOrChecking = targetIds.some((id) => {
            const status = peerSwitcher.liveStatuses.value[id];
            return status === "online" || status === "checking";
          });
          if ((forceRefresh && !hasOnlineOrChecking) || !hasAnyStatus) {
            const preferredId = peer.preferredTargetId || targetIds[0]!;
            peerSwitcher.setLiveStatus(preferredId, "online");
          }
        }
      }
    }
  }

  async function loadDesktopProjects(optionsArg: {
    forceRefresh: boolean;
    showRefreshState: boolean;
    restartIfInFlight?: boolean;
  }): Promise<void> {
    if (mode.value !== "desktop" || !options.canRunWorkspaceSession.value) {
      return;
    }
    if (!optionsArg.forceRefresh && isDesktopIndexFresh()) {
      return;
    }
    if (!optionsArg.forceRefresh && !optionsArg.restartIfInFlight && desktopLoading.value) {
      return;
    }
    desktopFetchController?.abort();
    const controller = new AbortController();
    desktopFetchController = controller;
    desktopLoading.value = true;
    if (optionsArg.showRefreshState) {
      refreshing.value = true;
    }
    try {
      const next = await fetchPeerProjectsIndex({
        refresh: optionsArg.forceRefresh,
        signal: controller.signal,
      });
      if (!controller.signal.aborted) {
        desktopIndex.value = next;
        desktopFetchedAt = Date.now();
        syncDesktopPeerLiveStatuses(next, optionsArg.forceRefresh);
      }
    } catch {
      // Gracefully degrade if backend is older or temporarily unreachable.
    } finally {
      if (desktopFetchController === controller) {
        desktopFetchController = undefined;
        desktopLoading.value = false;
        refreshing.value = false;
      }
    }
  }

  function syncAndroidProjectsNow(): void {
    if (mode.value !== "android" || !options.canRunWorkspaceSession.value) {
      return;
    }
    if (!canUseAndroidDeviceProjects()) {
      androidIndex.value = null;
      return;
    }
    const shellInfo = getAndroidShellInfo();
    const activeDeviceId = shellInfo?.activeDeviceId || remote.serverDeviceId.value || "";
    if (
      activeDeviceId &&
      !roomsStore.loadFailed &&
      (currentRoomId.value || roomsStore.rooms.length > 0)
    ) {
      const summaries: AndroidDeviceProjectSummary[] = [];
      for (const room of roomsStore.rooms) {
        const key = normalizeRepositoryKey(room.repositoryKey);
        if (!key) {
          continue;
        }
        summaries.push({
          id: room.id,
          name: room.name,
          workspacePath: room.rawWorkspacePath || room.workspacePath,
          repositoryKey: key,
        });
      }
      const signature = `${activeDeviceId}|${JSON.stringify(summaries)}`;
      if (signature !== lastAndroidSyncSignature) {
        const synced = syncAndroidDeviceProjects(activeDeviceId, summaries);
        if (synced.ok) {
          lastAndroidSyncSignature = signature;
        }
      }
    }
    const nextIndex = getAndroidDeviceProjectsIndex();
    androidIndex.value = nextIndex;
    if (nextIndex?.ok) {
      const nextStatuses: Record<string, ShuttleLiveStatus> = { ...androidLiveStatuses.value };
      let changed = false;
      for (const device of nextIndex.devices) {
        if (
          device.liveStatus &&
          device.liveStatus !== "unknown" &&
          nextStatuses[device.deviceId] !== device.liveStatus
        ) {
          nextStatuses[device.deviceId] = device.liveStatus;
          changed = true;
        }
      }
      if (changed) {
        androidLiveStatuses.value = nextStatuses;
      }
    }
  }

  async function refreshGateOtherDevices(optionsArg: {
    force: boolean;
    showRefreshState: boolean;
  }): Promise<void> {
    if (mode.value !== "gate" || !options.canRunWorkspaceSession.value) {
      return;
    }
    const currentId = remote.serverDeviceId.value;
    if (!currentId) {
      return;
    }
    const others = remote.knownInstances.value
      .map((item) => item.serverDeviceId)
      .filter((id) => id !== currentId);
    if (others.length === 0) {
      return;
    }
    const scopeKey = `${currentId}|${others.join(",")}`;
    if (
      !optionsArg.force &&
      initialGateFetchedForScope === scopeKey &&
      (isGateIndexFresh() || gateLoading.value)
    ) {
      return;
    }
    initialGateFetchedForScope = scopeKey;

    gateFetchController?.abort();
    const controller = new AbortController();
    gateFetchController = controller;
    gateLoading.value = true;
    if (optionsArg.showRefreshState) {
      refreshing.value = true;
    }

    try {
      await Promise.all(
        others.map(async (otherId) => {
          gateLiveStatuses.value = {
            ...gateLiveStatuses.value,
            [otherId]: "checking",
          };
          try {
            const rooms = await fetchRoomsForGateDevice(otherId, controller.signal);
            if (controller.signal.aborted) {
              return;
            }
            gateProjectIndex.value = writeGateDeviceProjects(safeBrowserStorage(), otherId, rooms);
            gateLiveStatuses.value = {
              ...gateLiveStatuses.value,
              [otherId]: "online",
            };
          } catch (caught) {
            if (controller.signal.aborted) {
              return;
            }
            const classified = classifyGateAccessError(caught);
            gateLiveStatuses.value = {
              ...gateLiveStatuses.value,
              [otherId]:
                classified.state === "revoked" || classified.state === "unpaired"
                  ? "unauthorized"
                  : "offline",
            };
          }
        }),
      );
      if (!controller.signal.aborted) {
        gateFetchedAt = Date.now();
        gateProbedForScope.value = scopeKey;
      }
    } finally {
      if (gateFetchController === controller) {
        gateFetchController = undefined;
        gateLoading.value = false;
        refreshing.value = false;
      }
    }
  }

  const roomsSyncSignature = computed(() =>
    roomsStore.rooms
      .map(
        (room) =>
          `${room.id}:${room.name}:${room.workspacePath}:${room.rawWorkspacePath}:${room.repositoryKey ?? ""}`,
      )
      .join("|"),
  );

  // Desktop local mode: prefetch peer projects index on workspace entry, peers change, or stale room switch.
  watch(
    [
      mode,
      options.canRunWorkspaceSession,
      isWorkspaceRoute,
      currentRoomId,
      () => activePeer.value?.targetId,
      () => peerSwitcher?.peersRevision.value ?? 0,
    ],
    ([currentMode, allowed, inWorkspace, , , peersRevision]) => {
      if (currentMode !== "desktop" || !allowed || !inWorkspace) {
        if (currentMode !== "desktop") {
          desktopFetchController?.abort();
          desktopLoading.value = false;
          desktopIndex.value = null;
          desktopFetchedAt = 0;
        }
        return;
      }
      const peersChanged = peersRevision !== lastPeersRevision;
      lastPeersRevision = peersRevision;
      if (peersChanged) {
        desktopFetchedAt = 0;
      }
      if (peersChanged || !isDesktopIndexFresh()) {
        void loadDesktopProjects({
          forceRefresh: false,
          showRefreshState: false,
          restartIfInFlight: peersChanged,
        });
      }
    },
    { immediate: true },
  );

  // Android mode: sync current device rooms and read native project index.
  watch(
    [
      mode,
      options.canRunWorkspaceSession,
      () => remote.serverDeviceId.value,
      currentRoomId,
      roomsSyncSignature,
    ],
    ([currentMode, allowed]) => {
      if (currentMode !== "android" || !allowed) {
        if (currentMode !== "android") {
          androidIndex.value = null;
          androidLiveStatuses.value = {};
          lastAndroidSyncSignature = "";
          clearAndroidProbeState();
        }
        return;
      }
      syncAndroidProjectsNow();
    },
    { immediate: true },
  );

  // H5 Gate mode: persist current device rooms & query sibling known instances.
  watch(
    [
      mode,
      options.canRunWorkspaceSession,
      () => remote.serverDeviceId.value,
      currentRoomId,
      roomsSyncSignature,
    ],
    ([currentMode, allowed, serverDeviceId]) => {
      if (currentMode !== "gate" || !allowed || !serverDeviceId) {
        return;
      }
      if (!roomsStore.loadFailed && (currentRoomId.value || roomsStore.rooms.length > 0)) {
        gateProjectIndex.value = writeGateDeviceProjects(
          safeBrowserStorage(),
          serverDeviceId,
          roomsStore.rooms,
        );
      }
    },
    { immediate: true },
  );

  watch(
    [
      mode,
      options.canRunWorkspaceSession,
      isWorkspaceRoute,
      () => remote.serverDeviceId.value,
      () => remote.knownInstances.value.map((item) => item.serverDeviceId).join(","),
    ],
    ([currentMode]) => {
      if (currentMode !== "gate") {
        gateFetchController?.abort();
        gateLoading.value = false;
        gateFetchedAt = 0;
        initialGateFetchedForScope = "";
        gateProbedForScope.value = "";
        return;
      }
      // Keep in-memory index aligned after forgetInstance removes entries from storage;
      // defer sibling Gate /api/rooms probes until the user opens the shuttle menu.
      gateProjectIndex.value = readGateProjectIndex(safeBrowserStorage());
      if (gateProbedForScope.value && gateProbedForScope.value !== currentGateScopeKey.value) {
        gateProbedForScope.value = "";
        gateFetchedAt = 0;
      }
    },
    { immediate: true },
  );

  function refreshOnOpen(): void {
    if (mode.value === "desktop") {
      if (!isDesktopIndexFresh() || hasUnknownSiblingStatus(entries.value)) {
        void loadDesktopProjects({ forceRefresh: true, showRefreshState: true });
      }
    } else if (mode.value === "android") {
      syncAndroidProjectsNow();
      triggerAndroidStatusProbe(true);
    } else if (mode.value === "gate") {
      if (!isGateIndexFresh() || hasUnknownSiblingStatus(entries.value)) {
        void refreshGateOtherDevices({
          force: isGateIndexFresh(),
          showRefreshState: true,
        });
      }
    }
  }

  function refreshNow(): void {
    if (mode.value === "desktop") {
      desktopFetchedAt = 0;
      void loadDesktopProjects({ forceRefresh: true, showRefreshState: true });
    } else if (mode.value === "android") {
      syncAndroidProjectsNow();
      triggerAndroidStatusProbe(true);
    } else if (mode.value === "gate") {
      gateFetchedAt = 0;
      void refreshGateOtherDevices({ force: true, showRefreshState: true });
    }
  }

  function updateDesktopPeerOffline(deviceKey: string): void {
    if (!desktopIndex.value) {
      return;
    }
    desktopIndex.value = {
      ...desktopIndex.value,
      peers: desktopIndex.value.peers.map((peer) =>
        peer.deviceKey === deviceKey ? { ...peer, liveStatus: "offline" } : peer,
      ),
    };
  }

  const PEER_GATE_GRACE_FOR_LAN_MS = 400;

  async function shuttleDesktopPeer(
    entry: ShuttleDeviceEntry,
    room: ShuttleRoomItem,
    repoKey: string,
  ): Promise<boolean> {
    if (!peerSwitcher || entry.switchPayload.kind !== "desktop-peer") {
      return false;
    }
    const candidateIds = Array.from(
      new Set([entry.switchPayload.targetId, ...entry.switchPayload.targetIds].filter(Boolean)),
    );
    if (candidateIds.length === 0) {
      updateDesktopPeerOffline(entry.key);
      toasts.error(buildUnreachableToastMessage(entry.label));
      return false;
    }

    if (candidateIds.length === 1) {
      const targetId = candidateIds[0]!;
      let firstUnauthorized: RemotePeerTargetView | undefined;
      let lastError: unknown;
      try {
        const { state, target: verified } = await checkPeerAccess(targetId);
        if (state === "authorized") {
          peerSwitcher.setLiveStatus(verified.targetId, "online");
          peerSwitcher.select(verified, { roomId: room.id, repositoryKey: repoKey });
          return true;
        }
        if (state === "unpaired" || state === "revoked") {
          peerSwitcher.setLiveStatus(verified.targetId, "online");
          firstUnauthorized = verified;
        } else {
          peerSwitcher.setLiveStatus(targetId, "offline");
        }
      } catch (caught) {
        lastError = caught;
        peerSwitcher.setLiveStatus(targetId, "offline");
      }
      if (firstUnauthorized) {
        peerSwitcher.openPairing(firstUnauthorized, false, {
          navigateOnSuccess: true,
          roomId: room.id,
          repositoryKey: repoKey,
        });
        return true;
      }
      updateDesktopPeerOffline(entry.key);
      toasts.error(
        lastError
          ? describePeerSwitchError(lastError, entry.label)
          : buildUnreachableToastMessage(entry.label),
      );
      return false;
    }

    const knownTargetsById = new Map(
      peerSwitcher.targets.value.map((target) => [target.targetId, target]),
    );
    const candidateIsLan = candidateIds.map(
      (targetId) => knownTargetsById.get(targetId)?.mode !== "gate",
    );

    return await new Promise<boolean>((resolve) => {
      const controllers = candidateIds.map(() => new AbortController());
      const unauthorizedByIndex: Array<RemotePeerTargetView | undefined> = candidateIds.map(
        () => undefined,
      );
      let remaining = candidateIds.length;
      let remainingLan = candidateIsLan.filter(Boolean).length;
      let gateAuthorized: RemotePeerTargetView | undefined;
      let lastError: unknown;
      let settled = false;
      let graceTimer: ReturnType<typeof setTimeout> | null = null;

      const clearGraceTimer = () => {
        if (graceTimer !== null) {
          clearTimeout(graceTimer);
          graceTimer = null;
        }
      };

      const abortAll = () => {
        for (const controller of controllers) {
          if (!controller.signal.aborted) {
            controller.abort();
          }
        }
      };

      const finishAuthorized = (verified: RemotePeerTargetView) => {
        if (settled) {
          return;
        }
        settled = true;
        clearGraceTimer();
        abortAll();
        peerSwitcher.setLiveStatus(verified.targetId, "online");
        peerSwitcher.select(verified, { roomId: room.id, repositoryKey: repoKey });
        resolve(true);
      };

      const finishAllCompleted = () => {
        if (settled) {
          return;
        }
        if (gateAuthorized) {
          finishAuthorized(gateAuthorized);
          return;
        }
        settled = true;
        clearGraceTimer();
        const firstUnauthorized = unauthorizedByIndex.find(Boolean);
        if (firstUnauthorized) {
          peerSwitcher.openPairing(firstUnauthorized, false, {
            navigateOnSuccess: true,
            roomId: room.id,
            repositoryKey: repoKey,
          });
          resolve(true);
          return;
        }
        updateDesktopPeerOffline(entry.key);
        toasts.error(
          lastError
            ? describePeerSwitchError(lastError, entry.label)
            : buildUnreachableToastMessage(entry.label),
        );
        resolve(false);
      };

      candidateIds.forEach((targetId, index) => {
        const controller = controllers[index]!;
        void checkPeerAccess(targetId, controller.signal)
          .then(({ state, target: verified }) => {
            if (settled || controller.signal.aborted) {
              return;
            }
            if (state === "authorized") {
              peerSwitcher.setLiveStatus(verified.targetId, "online");
              if (verified.mode === "lan") {
                finishAuthorized(verified);
                return;
              }
              gateAuthorized ??= verified;
              return;
            }
            if (state === "unpaired" || state === "revoked") {
              peerSwitcher.setLiveStatus(verified.targetId, "online");
              unauthorizedByIndex[index] = verified;
              return;
            }
            peerSwitcher.setLiveStatus(targetId, "offline");
          })
          .catch((caught) => {
            if (settled || controller.signal.aborted) {
              return;
            }
            lastError = caught;
            peerSwitcher.setLiveStatus(targetId, "offline");
          })
          .finally(() => {
            remaining -= 1;
            if (candidateIsLan[index]) {
              remainingLan -= 1;
            }
            if (settled) {
              return;
            }
            if (gateAuthorized) {
              if (remainingLan <= 0) {
                finishAuthorized(gateAuthorized);
                return;
              }
              if (graceTimer === null) {
                graceTimer = setTimeout(() => {
                  if (gateAuthorized) {
                    finishAuthorized(gateAuthorized);
                  }
                }, PEER_GATE_GRACE_FOR_LAN_MS);
              }
            }
            if (remaining <= 0) {
              finishAllCompleted();
            }
          });
      });
    });
  }

  async function shuttleTo(entry: ShuttleDeviceEntry, room: ShuttleRoomItem): Promise<boolean> {
    if (switchingKey.value) {
      return false;
    }
    if (entry.isCurrentDevice && room.isCurrentRoom) {
      return false;
    }
    const repoKey = repositoryKey.value;
    if (!repoKey) {
      return false;
    }

    // Same device, another local checkout/copy of the same repository.
    if (entry.isCurrentDevice) {
      const currentGateDevice =
        remote.accessMode.value === "gate" ? remote.serverDeviceId.value : undefined;
      await router.push({
        name: "room-entry",
        params: { roomId: room.id },
        ...(currentGateDevice ? { query: { device: currentGateDevice } } : {}),
      });
      return true;
    }

    const actionKey = `${entry.key}:${room.id}`;
    switchingKey.value = actionKey;
    try {
      if (entry.switchPayload.kind === "local") {
        peerSwitcher?.select(undefined, { roomId: room.id, repositoryKey: repoKey });
        return true;
      }

      if (entry.switchPayload.kind === "desktop-peer") {
        return await shuttleDesktopPeer(entry, room, repoKey);
      }

      if (entry.switchPayload.kind === "android") {
        const result = connectAndroidDeviceProject(entry.switchPayload.deviceId, room.id, repoKey);
        if (!result.ok) {
          showAndroidSwitchFailureToast(entry.label, result.error);
          return false;
        }
        if (result.pending) {
          const timer = setTimeout(() => {
            clearPendingAndroidSwitch();
          }, ANDROID_SWITCH_TIMEOUT_MS);
          pendingAndroidSwitch = {
            requestId: result.requestId,
            deviceId: entry.switchPayload.deviceId,
            label: entry.label,
            timer,
          };
          switchingKey.value = `android:${entry.switchPayload.deviceId}`;
          return true;
        }
        return true;
      }

      if (entry.switchPayload.kind === "gate") {
        const otherId = entry.switchPayload.serverDeviceId;
        const probe = await probeGateConnectionRetry(otherId);
        if (probe.outcome === "failed") {
          gateLiveStatuses.value = {
            ...gateLiveStatuses.value,
            [otherId]: "offline",
          };
          toasts.error(buildUnreachableToastMessage(entry.label));
          return false;
        }
        if (probe.outcome === "authorized") {
          gateLiveStatuses.value = {
            ...gateLiveStatuses.value,
            [otherId]: "online",
          };
          remote.enableRemoteMode(otherId);
          remote.selectInstance(otherId);
          applyAccessState(
            "authorized",
            { serverDeviceId: otherId },
            { mode: "gate", label: entry.label },
          );
          await router.push({
            name: "room-entry",
            params: { roomId: room.id },
            query: { device: otherId, repo: repoKey },
          });
          return true;
        }
        gateLiveStatuses.value = {
          ...gateLiveStatuses.value,
          [otherId]: "unauthorized",
        };
        const redirect = `/room/${encodeURIComponent(room.id)}?repo=${encodeURIComponent(repoKey)}`;
        await router.push({
          name: "remote-pair",
          query: { device: otherId, redirect },
        });
        return true;
      }

      return false;
    } finally {
      if (switchingKey.value === actionKey) {
        switchingKey.value = null;
      }
    }
  }

  onScopeDispose(() => {
    desktopFetchController?.abort();
    gateFetchController?.abort();
    stopAndroidStatusesListener();
    stopAndroidResultListener();
    clearAndroidProbeState();
    clearPendingAndroidSwitch();
  });

  const state: ProjectShuttleState = {
    mode,
    visible,
    loading,
    repositoryKey,
    repositoryShortName,
    entries,
    deviceCount,
    refreshing,
    switchingKey,
    refreshOnOpen,
    refreshNow,
    shuttleTo,
  };
  provide(projectShuttleKey, state);
  return state;
}

export function useOptionalProjectShuttle(): ProjectShuttleState | undefined {
  return inject(projectShuttleKey, undefined);
}

export function useProjectShuttle(): ProjectShuttleState {
  const state = inject(projectShuttleKey);
  if (!state) {
    throw new Error("Missing project device shuttle provider");
  }
  return state;
}
