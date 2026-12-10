import {
  createMemoryHistory,
  createRouter,
  createWebHistory,
  type Router,
  type RouteRecordRaw,
  type RouterHistory,
} from "vue-router";

import ConnectionsPage from "@/domains/remote/ConnectionsPage.vue";
import InstancePickerView from "@/domains/remote/InstancePickerView.vue";
import PairingView from "@/domains/remote/PairingView.vue";
import {
  buildAuthorizedTarget,
  clearInitialDeviceSelectionLanding,
  ensureRemoteModeDetected,
  markInitialDeviceSelectionLanding,
  sanitizeRedirectTarget,
  shouldRedirectStartupToDevicePicker,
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
    component: InstancePickerView,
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
      if (to.name === "remote-picker" || to.name === "remote-pair") {
        return { name: "room", replace: true };
      }
      return true;
    }

    const remoteActive = await ensureRemoteModeDetected(to);
    if (!remoteActive) {
      return true;
    }

    if (shouldRedirectStartupToDevicePicker(to)) {
      markInitialDeviceSelectionLanding();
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
          name: "remote-picker",
          query: { error: "invalid_instance_routing" },
          replace: true,
        };
      }
      if (remote.instanceId.value !== rawInstance) {
        remote.selectInstance(rawInstance);
      }
    } else {
      if (to.name === "remote-picker" || to.name === "connections") {
        return true;
      }
      const activeId = remote.instanceId.value;
      if (!activeId) {
        const redirect = sanitizeRedirectTarget(to.fullPath);
        return {
          name: "remote-picker",
          ...(redirect ? { query: { redirect } } : {}),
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

    if (to.name === "remote-picker" || to.name === "connections") {
      return true;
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

  const stopAfterEach = appRouter.afterEach((to) => {
    if (to.name && to.name !== "connections") {
      clearInitialDeviceSelectionLanding();
    }
  });

  const stopRevoked = onRemoteRevoked(() => {
    if (activePeerId.value) {
      return;
    }
    const current = appRouter.currentRoute.value;
    if (
      !current.name ||
      current.name === "remote-pair" ||
      current.name === "remote-picker" ||
      current.name === "connections"
    ) {
      return;
    }
    const activeId = getActiveInstanceId();
    if (!activeId) {
      void appRouter.replace({ name: "remote-picker" });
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
    stopAfterEach();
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
