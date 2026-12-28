import { inject, provide, type InjectionKey } from "vue";
import type { LocationQuery, RouteLocationRaw } from "vue-router";

import { buildAuthorizedTarget } from "@/domains/remote/remoteNavigation";

export interface WorkspaceRouteSnapshot {
  path: string;
  query: LocationQuery;
  hash: string;
}

export interface ScopedWorkspaceLocation {
  scope: string;
  location: WorkspaceRouteSnapshot;
}

const WORKSPACE_ROUTE_NAMES = new Set<string | symbol | null | undefined>([
  "room",
  "room-entry",
  "channel",
]);

export function isWorkspaceRouteName(name: string | symbol | null | undefined): boolean {
  return WORKSPACE_ROUTE_NAMES.has(name);
}

export function resolveWorkspaceScopeKey(options: {
  activePeerId?: string;
  remoteMode: boolean;
  serverDeviceId?: string;
}): string {
  if (options.activePeerId) {
    return `peer:${options.activePeerId}`;
  }
  if (options.remoteMode) {
    return `remote:${options.serverDeviceId ?? ""}`;
  }
  return "local";
}

export function snapshotWorkspaceLocation(route: {
  path: string;
  query: LocationQuery;
  hash: string;
}): WorkspaceRouteSnapshot {
  return {
    path: route.path,
    query: { ...route.query },
    hash: route.hash,
  };
}

export function resolveSecondaryBackTarget(options: {
  recorded: ScopedWorkspaceLocation | null;
  fallbackLocation?: WorkspaceRouteSnapshot | null;
  currentScope: string;
  remoteMode: boolean;
  canRunWorkspaceSession: boolean;
  accessMode: "local" | "gate" | "lan";
  serverDeviceId?: string;
}): RouteLocationRaw {
  if (
    options.canRunWorkspaceSession &&
    options.recorded &&
    options.recorded.scope === options.currentScope
  ) {
    return {
      path: options.recorded.location.path,
      query: { ...options.recorded.location.query },
      hash: options.recorded.location.hash,
    };
  }
  if (options.remoteMode) {
    if (!options.canRunWorkspaceSession) {
      if (options.fallbackLocation) {
        return {
          path: options.fallbackLocation.path,
          query: { ...options.fallbackLocation.query },
          hash: options.fallbackLocation.hash,
        };
      }
      return { name: options.accessMode === "lan" ? "remote-pair" : "connections" };
    }
    if (options.serverDeviceId) {
      return buildAuthorizedTarget(options.serverDeviceId);
    }
    return { name: options.accessMode === "lan" ? "room" : "connections" };
  }
  return { name: "room" };
}

export type WorkspaceReturnTargetResolver = () => RouteLocationRaw | null;

const WORKSPACE_RETURN_TARGET_KEY: InjectionKey<WorkspaceReturnTargetResolver> = Symbol.for(
  "conflua:workspace-return-target",
);

export function provideWorkspaceReturnTarget(resolver: WorkspaceReturnTargetResolver): void {
  provide(WORKSPACE_RETURN_TARGET_KEY, resolver);
}

export function useWorkspaceReturnTarget(): WorkspaceReturnTargetResolver {
  return inject(WORKSPACE_RETURN_TARGET_KEY, () => null);
}
