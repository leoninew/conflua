import {
  createMemoryHistory,
  createRouter,
  createWebHistory,
  type RouteLocationRaw,
  type Router,
  type RouteRecordRaw,
  type RouterHistory,
} from "vue-router";

import ClientSettingsPage from "@/domains/remote/ClientSettingsPage.vue";
import ConnectionsPage from "@/domains/remote/ConnectionsPage.vue";
import PairingView from "@/domains/remote/PairingView.vue";
import {
  buildAuthorizedTarget,
  ensureRemoteModeDetected,
  isMobileClient,
  sanitizeRedirectTarget,
  shouldLandOnEmptyConnectionsForAndroid,
  syncCurrentEndpointToAndroid,
  trySilentAndroidDeviceAuth,
  verifyRemoteAccess,
} from "@/domains/remote/remoteNavigation";
import RoomPage from "@/domains/room/RoomPage.vue";
import SettingsPage from "@/domains/settings/SettingsPage.vue";
import { i18n } from "@/i18n";
import {
  canOpenAndroidLocalHub,
  openAndroidClientSettings,
  openAndroidConnections,
  openAndroidConnectionsWithNotice,
} from "@/services/capacitorShell";
import {
  DEVICE_QUERY_PARAM,
  activePeerId,
  getActiveServerDeviceId,
  isDesktopShell,
  isRemotePath,
  isValidServerDeviceId,
  onRemoteRevoked,
  useRemoteContext,
} from "@/services/remoteContext";

export const routes: RouteRecordRaw[] = [
  {
    path: "/remote",
    name: "remote-picker",
    component: ConnectionsPage,
  },
  {
    path: "/remote/pair",
    name: "remote-pair",
    component: PairingView,
  },
  {
    path: "/preferences",
    name: "preferences",
    component: SettingsPage,
  },
  {
    path: "/connections",
    name: "connections",
    component: ConnectionsPage,
  },
  {
    path: "/client-settings",
    name: "client-settings",
    component: ClientSettingsPage,
  },
  {
    path: "/",
    name: "room",
    component: RoomPage,
  },
  {
    path: "/room/:roomId",
    name: "room-entry",
    component: RoomPage,
    props: true,
  },
  {
    path: "/channel/:channelId",
    name: "channel",
    component: RoomPage,
    props: true,
  },
];

function resolveAccessFailureErrorCode(
  access: "offline" | "not_found" | "error",
  lastErrorCode: string | undefined,
): string {
  if (access === "not_found") {
    return "device_not_found";
  }
  if (access === "offline") {
    if (
      lastErrorCode === "device_offline" ||
      lastErrorCode === "upstream_timeout" ||
      lastErrorCode === "network_error"
    ) {
      return lastErrorCode;
    }
    return "device_offline";
  }
  if (
    lastErrorCode === "invalid_device_routing" ||
    lastErrorCode === "device_offline" ||
    lastErrorCode === "device_not_found" ||
    lastErrorCode === "upstream_timeout" ||
    lastErrorCode === "network_error"
  ) {
    return lastErrorCode;
  }
  return lastErrorCode || "network_error";
}

function resolveConnectionErrorMessage(errorCode: string): string {
  const key = `errors.${errorCode}`;
  return i18n.global.te(key) ? i18n.global.t(key) : i18n.global.t("errors.device_offline");
}

function fallbackToConnectionsOrAndroidHub(options: {
  errorCode?: string;
  failedInstance?: string;
}): false | RouteLocationRaw {
  const errorCode = options.errorCode?.trim() || undefined;
  const failedInstance = options.failedInstance?.trim() || undefined;
  if (canOpenAndroidLocalHub()) {
    if (errorCode) {
      openAndroidConnectionsWithNotice(
        failedInstance ?? "",
        errorCode,
        resolveConnectionErrorMessage(errorCode),
      );
    } else {
      openAndroidConnections();
    }
    return false;
  }
  const query: Record<string, string> = {};
  if (errorCode) {
    query.error = errorCode;
  }
  if (failedInstance) {
    query.failedInstance = failedInstance;
  }
  return {
    name: "connections",
    ...(Object.keys(query).length > 0 ? { query } : {}),
    replace: true,
  };
}

export function attachRemoteRouterGuard(appRouter: Router): () => void {
  const remote = useRemoteContext();

  appRouter.beforeEach(async (to) => {
    if (isDesktopShell()) {
      if (to.name === "connections") {
        return { name: "preferences", hash: "#settings-remote-hosts", replace: true };
      }
      if (to.name === "client-settings") {
        return { name: "preferences", replace: true };
      }
      if (to.name === "remote-picker" || to.name === "remote-pair") {
        return { name: "room", replace: true };
      }
      return true;
    }

    if (canOpenAndroidLocalHub()) {
      if (to.name === "client-settings") {
        openAndroidClientSettings();
        return false;
      }
      if (to.name === "connections") {
        const errorCode = typeof to.query.error === "string" ? to.query.error.trim() : "";
        const failedInstance =
          typeof to.query.failedInstance === "string" ? to.query.failedInstance.trim() : "";
        return fallbackToConnectionsOrAndroidHub({
          ...(errorCode ? { errorCode } : {}),
          ...(failedInstance ? { failedInstance } : {}),
        });
      }
    }

    const remoteActive = await ensureRemoteModeDetected(to);
    if (!remoteActive) {
      if (to.name === "preferences" && isMobileClient()) {
        return { name: "room", replace: true };
      }
      return true;
    }

    if (shouldLandOnEmptyConnectionsForAndroid(to)) {
      return fallbackToConnectionsOrAndroidHub({});
    }

    const hasInstanceParam = DEVICE_QUERY_PARAM in to.query;
    const rawInstance = Array.isArray(to.query[DEVICE_QUERY_PARAM])
      ? to.query[DEVICE_QUERY_PARAM][0]
      : to.query[DEVICE_QUERY_PARAM];

    const isLan = remote.accessMode.value === "lan";
    if (isLan) {
      if (hasInstanceParam || to.name === "remote-picker") {
        const query = { ...to.query };
        delete query[DEVICE_QUERY_PARAM];
        return {
          path: to.name === "remote-picker" ? "/remote/pair" : to.path,
          query,
          hash: to.hash,
          replace: true,
        };
      }
    } else if (hasInstanceParam) {
      if (!isValidServerDeviceId(rawInstance)) {
        remote.setErrorCode("invalid_device_routing");
        return fallbackToConnectionsOrAndroidHub({ errorCode: "invalid_device_routing" });
      }
      if (remote.serverDeviceId.value !== rawInstance) {
        remote.selectInstance(rawInstance);
      }
    } else {
      if (to.name === "remote-picker") {
        const error = typeof to.query.error === "string" ? to.query.error : undefined;
        const failedInstance =
          typeof to.query.failedInstance === "string" ? to.query.failedInstance : undefined;
        return fallbackToConnectionsOrAndroidHub({ errorCode: error, failedInstance });
      }
      if (to.name === "connections" || to.name === "client-settings") {
        return true;
      }
      const activeId = remote.serverDeviceId.value;
      if (!activeId) {
        return fallbackToConnectionsOrAndroidHub({});
      }
      if (to.name === "preferences") {
        return {
          ...buildAuthorizedTarget(activeId),
          replace: true,
        };
      }
      return {
        path: to.path,
        query: { ...to.query, [DEVICE_QUERY_PARAM]: activeId },
        hash: to.hash,
        replace: true,
      };
    }

    const targetServerDeviceId = remote.serverDeviceId.value!;

    if (to.name === "remote-picker") {
      const error = typeof to.query.error === "string" ? to.query.error : undefined;
      const failedInstance =
        typeof to.query.failedInstance === "string" ? to.query.failedInstance : undefined;
      return fallbackToConnectionsOrAndroidHub({ errorCode: error, failedInstance });
    }

    if (to.name === "connections" || to.name === "client-settings") {
      return true;
    }

    if (to.name === "preferences") {
      return {
        ...buildAuthorizedTarget(targetServerDeviceId),
        replace: true,
      };
    }

    if (to.name === "remote-pair") {
      if (remote.authState.value === "authorized") {
        return {
          ...buildAuthorizedTarget(targetServerDeviceId, to.query.redirect),
          replace: true,
        };
      }
      if (remote.authState.value === "unpaired" || remote.authState.value === "revoked") {
        if (await trySilentAndroidDeviceAuth(targetServerDeviceId)) {
          return {
            ...buildAuthorizedTarget(targetServerDeviceId, to.query.redirect),
            replace: true,
          };
        }
        return true;
      }
      const access = await verifyRemoteAccess(targetServerDeviceId);
      if (access === "authorized") {
        return {
          ...buildAuthorizedTarget(targetServerDeviceId, to.query.redirect),
          replace: true,
        };
      }
      if (access === "unpaired" || access === "revoked") {
        if (await trySilentAndroidDeviceAuth(targetServerDeviceId)) {
          return {
            ...buildAuthorizedTarget(targetServerDeviceId, to.query.redirect),
            replace: true,
          };
        }
        return true;
      }
      return fallbackToConnectionsOrAndroidHub({
        errorCode: resolveAccessFailureErrorCode(access, remote.lastErrorCode.value),
        failedInstance: targetServerDeviceId,
      });
    }

    if (remote.authState.value !== "authorized") {
      const access =
        isLan && (remote.authState.value === "unpaired" || remote.authState.value === "revoked")
          ? remote.authState.value
          : await verifyRemoteAccess(targetServerDeviceId);
      if (access === "unpaired" || access === "revoked") {
        if (await trySilentAndroidDeviceAuth(targetServerDeviceId)) {
          return true;
        }
        const redirect = sanitizeRedirectTarget(to.fullPath);
        return {
          name: "remote-pair",
          query: {
            ...(isLan ? {} : { [DEVICE_QUERY_PARAM]: targetServerDeviceId }),
            ...(redirect ? { redirect } : {}),
          },
          replace: true,
        };
      }
      if (access !== "authorized") {
        return fallbackToConnectionsOrAndroidHub({
          errorCode: resolveAccessFailureErrorCode(access, remote.lastErrorCode.value),
          failedInstance: targetServerDeviceId,
        });
      }
    }

    return true;
  });

  const stopRevoked = onRemoteRevoked((code) => {
    if (activePeerId.value) {
      return;
    }
    const activeId = getActiveServerDeviceId();
    syncCurrentEndpointToAndroid(code === "grant_missing" ? "unpaired" : "revoked", {
      serverDeviceId: activeId,
    });
    const current = appRouter.currentRoute.value;
    if (
      !current.name ||
      current.name === "remote-pair" ||
      current.name === "remote-picker" ||
      current.name === "connections" ||
      current.name === "client-settings"
    ) {
      return;
    }
    if (!activeId) {
      void appRouter.replace({ name: "connections" });
      return;
    }
    const redirect = !isRemotePath(current.path)
      ? sanitizeRedirectTarget(current.fullPath)
      : undefined;
    void appRouter.replace({
      name: "remote-pair",
      query: {
        ...(remote.accessMode.value === "lan" ? {} : { [DEVICE_QUERY_PARAM]: activeId }),
        ...(redirect ? { redirect } : {}),
      },
    });
  });

  return () => {
    stopRevoked();
  };
}

export function createAppRouter(
  history: RouterHistory = typeof window === "undefined"
    ? createMemoryHistory(import.meta.env.BASE_URL)
    : createWebHistory(import.meta.env.BASE_URL),
): Router {
  const appRouter = createRouter({
    history,
    routes,
  });
  attachRemoteRouterGuard(appRouter);
  return appRouter;
}

export const router = createAppRouter();
