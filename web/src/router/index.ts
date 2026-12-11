import {
  createMemoryHistory,
  createRouter,
  createWebHistory,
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
  verifyRemoteAccess,
} from "@/domains/remote/remoteNavigation";
import RoomPage from "@/domains/room/RoomPage.vue";
import SettingsPage from "@/domains/settings/SettingsPage.vue";
import {
  INSTANCE_QUERY_PARAM,
  activePeerId,
  getActiveInstanceId,
  isDesktopShell,
  isRemotePath,
  isValidInstanceId,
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

export function attachRemoteRouterGuard(appRouter: Router): () => void {
  const remote = useRemoteContext();

  appRouter.beforeEach(async (to) => {
    if (isDesktopShell()) {
      if (to.name === "client-settings") {
        return { name: activePeerId.value ? "connections" : "preferences", replace: true };
      }
      if (
        to.name === "remote-picker" ||
        to.name === "remote-pair" ||
        (to.name === "preferences" && Boolean(activePeerId.value))
      ) {
        return { name: "room", replace: true };
      }
      return true;
    }

    const remoteActive = await ensureRemoteModeDetected(to);
    if (!remoteActive) {
      if (to.name === "preferences" && (Boolean(activePeerId.value) || isMobileClient())) {
        return { name: "room", replace: true };
      }
      return true;
    }

    if (shouldLandOnEmptyConnectionsForAndroid(to)) {
      return {
        name: "connections",
        replace: true,
      };
    }

    const hasInstanceParam = INSTANCE_QUERY_PARAM in to.query;
    const rawInstance = Array.isArray(to.query[INSTANCE_QUERY_PARAM])
      ? to.query[INSTANCE_QUERY_PARAM][0]
      : to.query[INSTANCE_QUERY_PARAM];

    const isLan = remote.accessMode.value === "lan";
    if (isLan) {
      if (hasInstanceParam || to.name === "remote-picker") {
        const query = { ...to.query };
        delete query[INSTANCE_QUERY_PARAM];
        return {
          path: to.name === "remote-picker" ? "/remote/pair" : to.path,
          query,
          hash: to.hash,
          replace: true,
        };
      }
    } else if (hasInstanceParam) {
      if (!isValidInstanceId(rawInstance)) {
        remote.setErrorCode("invalid_instance_routing");
        return {
          name: "connections",
          query: { error: "invalid_instance_routing" },
          replace: true,
        };
      }
      if (remote.instanceId.value !== rawInstance) {
        remote.selectInstance(rawInstance);
      }
    } else {
      if (to.name === "remote-picker") {
        const error = typeof to.query.error === "string" ? to.query.error : undefined;
        return {
          name: "connections",
          ...(error ? { query: { error } } : {}),
          replace: true,
        };
      }
      if (to.name === "connections" || to.name === "client-settings") {
        return true;
      }
      const activeId = remote.instanceId.value;
      if (!activeId) {
        return {
          name: "connections",
          replace: true,
        };
      }
      if (to.name === "preferences") {
        return {
          ...buildAuthorizedTarget(activeId),
          replace: true,
        };
      }
      return {
        path: to.path,
        query: { ...to.query, [INSTANCE_QUERY_PARAM]: activeId },
        hash: to.hash,
        replace: true,
      };
    }

    const targetInstanceId = remote.instanceId.value!;

    if (to.name === "remote-picker") {
      return {
        name: "connections",
        replace: true,
      };
    }

    if (to.name === "connections" || to.name === "client-settings") {
      return true;
    }

    if (to.name === "preferences") {
      return {
        ...buildAuthorizedTarget(targetInstanceId),
        replace: true,
      };
    }

    if (to.name === "remote-pair") {
      if (remote.authState.value === "unknown") {
        const access = await verifyRemoteAccess(targetInstanceId);
        if (access === "authorized") {
          return {
            ...buildAuthorizedTarget(targetInstanceId, to.query.redirect),
            replace: true,
          };
        }
      } else if (remote.authState.value === "authorized") {
        return {
          ...buildAuthorizedTarget(targetInstanceId, to.query.redirect),
          replace: true,
        };
      }
      return true;
    }

    if (remote.authState.value !== "authorized") {
      const access =
        isLan && remote.authState.value !== "unknown"
          ? remote.authState.value
          : await verifyRemoteAccess(targetInstanceId);
      if (access !== "authorized") {
        const redirect = sanitizeRedirectTarget(to.fullPath);
        return {
          name: "remote-pair",
          query: {
            ...(isLan ? {} : { [INSTANCE_QUERY_PARAM]: targetInstanceId }),
            ...(redirect ? { redirect } : {}),
          },
          replace: true,
        };
      }
    }

    return true;
  });

  const stopRevoked = onRemoteRevoked((code) => {
    if (activePeerId.value) {
      return;
    }
    const activeId = getActiveInstanceId();
    syncCurrentEndpointToAndroid(code === "grant_missing" ? "unpaired" : "revoked", {
      instanceId: activeId,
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
        ...(remote.accessMode.value === "lan" ? {} : { [INSTANCE_QUERY_PARAM]: activeId }),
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
