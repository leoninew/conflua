import { computed, readonly, ref } from "vue";

import {
  SERVER_DEVICE_ID_PATTERN,
  isValidServerDeviceId,
} from "@/domains/remote/deviceIdentityPolicy";
import { remoteCacheKey } from "@/services/cacheKeys";
import { removeDeviceCacheStorage } from "@/services/cacheStorage";
import { browserStorage, readJSON, writeJSON } from "@/services/storage";
import type { RemotePeerTargetView } from "@/services/remotePeersApi";
import { shellKind } from "@/services/shell/shellKind";

export const DEVICE_HEADER = "X-Conflua-Device";
export const DEVICE_QUERY_PARAM = "device";
export { SERVER_DEVICE_ID_PATTERN, isValidServerDeviceId };

export const GATE_ERROR_CODES = new Set([
  "invalid_device_routing",
  "grant_missing",
  "grant_revoked",
  "origin_forbidden",
  "device_not_found",
  "pairing_expired",
  "pairing_rate_limited",
  "device_offline",
  "upstream_timeout",
]);

export type RemoteAuthState = "unknown" | "authorized" | "unpaired" | "revoked" | "offline";
export type RemoteRevocationCode = "grant_revoked" | "grant_missing";
export type RemoteRevocationTarget = {
  peerId?: string;
  serverDeviceId?: string;
  generation?: number;
};

export type RemoteInstanceRecord = {
  serverDeviceId: string;
  label?: string;
  lastUsedAt: string;
};

type InstanceChangeListener = (nextId: string | undefined, prevId: string | undefined) => void;
type RevokedListener = (code: RemoteRevocationCode) => void;

const MAX_KNOWN_INSTANCES = 20;

export type AccessMode = "local" | "gate" | "lan";
const accessMode = ref<AccessMode>("local");
const desktopPeer = ref<RemotePeerTargetView>();
export const activePeer = readonly(desktopPeer);
export const activePeerId = computed(() => desktopPeer.value?.targetId);
const remoteMode = computed(() => accessMode.value !== "local");
const lanLabel = ref<string>();
const serverDeviceId = ref<string | undefined>(undefined);
const authState = ref<RemoteAuthState>("unknown");
const lastErrorCode = ref<string | undefined>(undefined);
const knownInstances = ref<RemoteInstanceRecord[]>([]);
const gateAvailable = ref<boolean | undefined>(undefined);
let sessionGeneration = 0;

const instanceChangeListeners = new Set<InstanceChangeListener>();
const revokedListeners = new Set<RevokedListener>();
const pendingDeviceLabels = new Map<string, string>();

export function getRemoteSessionGeneration(): number {
  return sessionGeneration;
}

export function normalizeServerDeviceId(value: unknown): string | undefined {
  if (typeof value !== "string") {
    return undefined;
  }
  const trimmed = value.trim();
  return SERVER_DEVICE_ID_PATTERN.test(trimmed) ? trimmed : undefined;
}

export function isDesktopShell(): boolean {
  return shellKind() === "desktop";
}

export function isLocalTarget(): boolean {
  return !activePeerId.value && !isRemoteMode();
}

export function selectDesktopPeer(target: RemotePeerTargetView | undefined): void {
  if (target && isRemoteMode()) {
    return;
  }
  const previous = desktopPeer.value;
  desktopPeer.value = target;
  writeCurrentPeerToStorage(target?.status === "authorized" ? target.targetId : undefined);
  if (previous?.targetId !== target?.targetId || previous?.status !== target?.status) {
    sessionGeneration++;
    for (const listener of instanceChangeListeners) {
      listener(target?.targetId, previous?.targetId);
    }
  }
}

export function syncActiveDesktopPeer(target: RemotePeerTargetView): boolean {
  const current = desktopPeer.value;
  if (!current || current.targetId !== target.targetId) {
    return false;
  }
  if (
    current.label === target.label &&
    current.mode === target.mode &&
    current.baseUrl === target.baseUrl &&
    current.serverDeviceId === target.serverDeviceId &&
    current.grantId === target.grantId &&
    current.hasGrant === target.hasGrant &&
    current.status === target.status &&
    current.createdAt === target.createdAt &&
    current.updatedAt === target.updatedAt &&
    current.lastUsedAt === target.lastUsedAt
  ) {
    return false;
  }
  if (current.status !== target.status) {
    selectDesktopPeer(target);
    return true;
  }
  desktopPeer.value = target;
  return true;
}

export function captureRemoteTarget(): RemoteRevocationTarget {
  return {
    peerId: activePeerId.value,
    serverDeviceId: getActiveServerDeviceId(),
    generation: sessionGeneration,
  };
}

function stripBasePath(pathname: string): string {
  const baseUrl = import.meta.env.BASE_URL || "/";
  const normalizedBase = baseUrl.endsWith("/") ? baseUrl.slice(0, -1) : baseUrl;
  if (normalizedBase && normalizedBase !== "/" && pathname.startsWith(normalizedBase)) {
    const rest = pathname.slice(normalizedBase.length);
    return rest.startsWith("/") ? rest : `/${rest}`;
  }
  return pathname;
}

export function isRemotePath(pathname: string): boolean {
  const relative = stripBasePath(pathname);
  return relative === "/remote" || relative.startsWith("/remote/");
}

export function isClientRoutePath(pathname: string): boolean {
  const relative = stripBasePath(pathname).replace(/\/+$/, "") || "/";
  return (
    relative === "/remote" ||
    relative.startsWith("/remote/") ||
    relative === "/connections" ||
    relative === "/client-settings"
  );
}

export function isRemoteEntryLocation(
  location: { pathname?: string; search?: string } | undefined = typeof window !== "undefined"
    ? window.location
    : undefined,
): boolean {
  if (!location || isDesktopShell()) {
    return false;
  }
  if (location.pathname && stripBasePath(location.pathname).replace(/\/$/, "") === "/remote") {
    return true;
  }
  if (location.search) {
    const params = new URLSearchParams(location.search);
    if (params.has(DEVICE_QUERY_PARAM)) {
      return true;
    }
  }
  return false;
}

function safeStorage() {
  try {
    return browserStorage();
  } catch {
    return null;
  }
}

function safeSessionStorage(): Storage | null {
  try {
    return typeof window !== "undefined" && window.sessionStorage ? window.sessionStorage : null;
  } catch {
    return null;
  }
}

export function readCurrentPeerFromStorage(): string | undefined {
  const storage = safeSessionStorage();
  if (!storage) {
    return undefined;
  }
  try {
    const raw = storage.getItem(remoteCacheKey("current-peer"));
    const trimmed = typeof raw === "string" ? raw.trim() : "";
    return trimmed || undefined;
  } catch {
    return undefined;
  }
}

export function writeCurrentPeerToStorage(id: string | undefined): void {
  const storage = safeSessionStorage();
  if (!storage) {
    return;
  }
  try {
    const key = remoteCacheKey("current-peer");
    const trimmed = id?.trim();
    if (trimmed) {
      storage.setItem(key, trimmed);
    } else {
      storage.removeItem(key);
    }
  } catch {
    // Ignore storage quota or private-mode errors.
  }
}

function normalizeKnownRecord(value: unknown): RemoteInstanceRecord | undefined {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    return undefined;
  }
  const raw = value as Record<string, unknown>;
  const id = normalizeServerDeviceId(raw.serverDeviceId);
  if (!id) {
    return undefined;
  }
  const label = typeof raw.label === "string" && raw.label.trim() ? raw.label.trim() : undefined;
  const lastUsedAt =
    typeof raw.lastUsedAt === "string" && raw.lastUsedAt.trim()
      ? raw.lastUsedAt
      : new Date(0).toISOString();
  return {
    serverDeviceId: id,
    ...(label ? { label } : {}),
    lastUsedAt,
  };
}

function readKnownInstancesFromStorage(): RemoteInstanceRecord[] {
  const storage = safeStorage();
  if (!storage) {
    return [];
  }
  try {
    const raw = readJSON<unknown>(storage, remoteCacheKey("instances"), []);
    if (!Array.isArray(raw)) {
      return [];
    }
    const deduped = new Map<string, RemoteInstanceRecord>();
    for (const entry of raw) {
      const normalized = normalizeKnownRecord(entry);
      if (normalized && !deduped.has(normalized.serverDeviceId)) {
        deduped.set(normalized.serverDeviceId, normalized);
      }
    }
    return [...deduped.values()].slice(-MAX_KNOWN_INSTANCES);
  } catch {
    return [];
  }
}

function writeKnownInstancesToStorage(records: readonly RemoteInstanceRecord[]): void {
  const storage = safeStorage();
  if (!storage) {
    return;
  }
  try {
    writeJSON(storage, remoteCacheKey("instances"), records);
  } catch {
    // Ignore storage quota or private-mode errors.
  }
}

function readCurrentInstanceFromStorage(): string | undefined {
  const storage = safeStorage();
  if (!storage) {
    return undefined;
  }
  try {
    return normalizeServerDeviceId(storage.getItem(remoteCacheKey("current-instance")));
  } catch {
    return undefined;
  }
}

function writeCurrentInstanceToStorage(id: string | undefined): void {
  const storage = safeStorage();
  if (!storage) {
    return;
  }
  try {
    if (id) {
      storage.setItem(remoteCacheKey("current-instance"), id);
    } else {
      storage.removeItem(remoteCacheKey("current-instance"));
    }
  } catch {
    // Ignore storage quota or private-mode errors.
  }
}

function readStoredLanLabel(): string | undefined {
  const storage = safeStorage();
  if (!storage) {
    return undefined;
  }
  try {
    const raw = storage.getItem(remoteCacheKey("lan-label"));
    return typeof raw === "string" && raw.trim() ? raw.trim() : undefined;
  } catch {
    return undefined;
  }
}

function writeStoredLanLabel(label: string): void {
  const storage = safeStorage();
  if (!storage) {
    return;
  }
  try {
    storage.setItem(remoteCacheKey("lan-label"), label);
  } catch {
    // Ignore storage quota or private-mode errors.
  }
}

export function setPendingDeviceLabel(serverDeviceId: string, label: string): void {
  const normalized = normalizeServerDeviceId(serverDeviceId);
  if (!normalized) {
    return;
  }
  const trimmed = label.trim();
  if (trimmed) {
    pendingDeviceLabels.set(normalized, trimmed);
  } else {
    pendingDeviceLabels.delete(normalized);
  }
}

export function consumePendingDeviceLabel(serverDeviceId: string): string | undefined {
  const normalized = normalizeServerDeviceId(serverDeviceId);
  if (!normalized) {
    return undefined;
  }
  const label = pendingDeviceLabels.get(normalized);
  if (label !== undefined) {
    pendingDeviceLabels.delete(normalized);
  }
  return label;
}

export function rememberInstance(id: string, label?: string): boolean {
  const normalized = normalizeServerDeviceId(id);
  if (!normalized) {
    return false;
  }
  const existingIndex = knownInstances.value.findIndex(
    (entry) => entry.serverDeviceId === normalized,
  );
  const existing = existingIndex >= 0 ? knownInstances.value[existingIndex] : undefined;
  const trimmedLabel = label?.trim();
  const nextRecord: RemoteInstanceRecord = {
    serverDeviceId: normalized,
    ...(trimmedLabel ? { label: trimmedLabel } : existing?.label ? { label: existing.label } : {}),
    lastUsedAt: new Date().toISOString(),
  };
  const next =
    existingIndex >= 0
      ? knownInstances.value.map((entry, index) => (index === existingIndex ? nextRecord : entry))
      : [...knownInstances.value, nextRecord].slice(-MAX_KNOWN_INSTANCES);
  knownInstances.value = next;
  writeKnownInstancesToStorage(next);
  return true;
}

export function forgetInstance(id: string): void {
  const normalized = normalizeServerDeviceId(id);
  if (!normalized) {
    return;
  }
  const next = knownInstances.value.filter((entry) => entry.serverDeviceId !== normalized);
  knownInstances.value = next;
  writeKnownInstancesToStorage(next);
  removeDeviceCacheStorage({ kind: "instance", id: normalized });
  if (serverDeviceId.value === normalized) {
    selectInstance(undefined);
  }
}

export function selectInstance(nextId: string | undefined): boolean {
  if (accessMode.value === "lan") {
    return false;
  }
  if (nextId !== undefined && !isValidServerDeviceId(nextId)) {
    return false;
  }
  const previous = serverDeviceId.value;
  serverDeviceId.value = nextId;
  writeCurrentInstanceToStorage(nextId);
  if (previous !== nextId) {
    sessionGeneration++;
    authState.value = "unknown";
    lastErrorCode.value = undefined;
    for (const listener of instanceChangeListeners) {
      listener(nextId, previous);
    }
  }
  return true;
}

export function isRemoteMode(): boolean {
  return remoteMode.value && !isDesktopShell();
}

export function getActiveServerDeviceId(): string | undefined {
  return isRemoteMode() ? serverDeviceId.value : undefined;
}

export function getGateServerDeviceId(): string | undefined {
  return accessMode.value === "gate" ? getActiveServerDeviceId() : undefined;
}

export function enableLanMode(id: string, label?: string): void {
  if (isDesktopShell()) {
    return;
  }
  selectDesktopPeer(undefined);
  accessMode.value = "lan";
  serverDeviceId.value = id;
  lanLabel.value = readStoredLanLabel() || label;
  sessionGeneration++;
  authState.value = "unknown";
}

export function renameLanLabel(label: string): boolean {
  const trimmed = label.trim();
  if (!trimmed) {
    return false;
  }
  lanLabel.value = trimmed;
  writeStoredLanLabel(trimmed);
  return true;
}

export function isRemoteAuthorized(): boolean {
  return isRemoteMode() && Boolean(serverDeviceId.value) && authState.value === "authorized";
}

export function enableRemoteMode(preferredServerDeviceId?: string): void {
  if (isDesktopShell() || accessMode.value === "lan") {
    return;
  }
  if (!knownInstances.value.length) {
    knownInstances.value = readKnownInstancesFromStorage();
  }
  selectDesktopPeer(undefined);
  accessMode.value = "gate";
  if (preferredServerDeviceId && isValidServerDeviceId(preferredServerDeviceId)) {
    selectInstance(preferredServerDeviceId);
  } else if (!serverDeviceId.value) {
    const stored = readCurrentInstanceFromStorage();
    if (stored) {
      serverDeviceId.value = stored;
      for (const listener of instanceChangeListeners) {
        listener(stored, undefined);
      }
    }
  }
}

export function setGateAvailable(available: boolean): void {
  if (isDesktopShell()) {
    gateAvailable.value = false;
    accessMode.value = "local";
    return;
  }
  gateAvailable.value = available;
  if (available) {
    enableRemoteMode();
  }
}

export function markAuthorized(targetServerDeviceId?: string, label?: string): void {
  if (accessMode.value !== "lan") {
    const resolvedId =
      targetServerDeviceId && isValidServerDeviceId(targetServerDeviceId)
        ? targetServerDeviceId
        : serverDeviceId.value;
    if (resolvedId) {
      if (serverDeviceId.value !== resolvedId) {
        selectInstance(resolvedId);
      }
      const pendingLabel = consumePendingDeviceLabel(resolvedId);
      const effectiveLabel = label?.trim() || pendingLabel;
      rememberInstance(resolvedId, effectiveLabel);
    }
  }
  authState.value = "authorized";
  lastErrorCode.value = undefined;
}

export function markUnpaired(errorCode?: string): void {
  authState.value = "unpaired";
  lastErrorCode.value = errorCode;
}

export function markOffline(errorCode = "device_offline"): void {
  authState.value = "offline";
  lastErrorCode.value = errorCode;
}

export function notifyRemoteRevoked(
  code: RemoteRevocationCode = "grant_revoked",
  target?: RemoteRevocationTarget,
): boolean {
  if (target?.peerId || activePeerId.value) {
    const peer = desktopPeer.value;
    if (!peer || target?.peerId !== peer.targetId || target.generation !== sessionGeneration) {
      return false;
    }
    selectDesktopPeer({
      ...peer,
      status: code === "grant_missing" ? "unpaired" : "revoked",
      hasGrant: false,
    });
    for (const listener of revokedListeners) {
      listener(code);
    }
    return true;
  }
  if (!isRemoteMode()) {
    return false;
  }
  if (target?.serverDeviceId !== undefined && target.serverDeviceId !== serverDeviceId.value) {
    return false;
  }
  if (target?.generation !== undefined && target.generation !== sessionGeneration) {
    return false;
  }
  authState.value = code === "grant_missing" ? "unpaired" : "revoked";
  lastErrorCode.value = code;
  for (const listener of revokedListeners) {
    listener(code);
  }
  return true;
}

export function onRemoteRevoked(listener: RevokedListener): () => void {
  revokedListeners.add(listener);
  return () => {
    revokedListeners.delete(listener);
  };
}

export function onRemoteInstanceChange(listener: InstanceChangeListener): () => void {
  instanceChangeListeners.add(listener);
  return () => {
    instanceChangeListeners.delete(listener);
  };
}

export function isRemoteRevocationError(
  caught: unknown,
): caught is { status: number; code: RemoteRevocationCode } {
  if (!caught || typeof caught !== "object") {
    return false;
  }
  const error = caught as { status?: unknown; code?: unknown };
  return error.status === 401 && (error.code === "grant_revoked" || error.code === "grant_missing");
}

export function appendRemoteInstanceQuery(url: URL): URL {
  const activeId = getGateServerDeviceId();
  if (activeId) {
    url.searchParams.set(DEVICE_QUERY_PARAM, activeId);
  }
  return url;
}

export function resolveTargetApiUrl(path: string): string {
  return activePeerId.value && path.startsWith("/api/")
    ? `/local/remote-proxy/${encodeURIComponent(activePeerId.value)}${path}`
    : path;
}

export function resolveTargetWsUrl(url: URL): URL {
  url.pathname = resolveTargetApiUrl(url.pathname);
  return appendRemoteInstanceQuery(url);
}

export function resolveRemoteApiUrl(rawUrl: string): string {
  const activeId = getGateServerDeviceId();
  if ((!activeId && !activePeerId.value) || !rawUrl) {
    return rawUrl;
  }
  if (rawUrl.startsWith("/api/")) {
    const parsed = new URL(rawUrl, "http://conflua.local");
    if (parsed.origin === "http://conflua.local" && parsed.pathname.startsWith("/api/")) {
      appendRemoteInstanceQuery(parsed);
      parsed.pathname = resolveTargetApiUrl(parsed.pathname);
      return `${parsed.pathname}${parsed.search}${parsed.hash}`;
    }
    return rawUrl;
  }
  if (typeof window !== "undefined" && /^https?:\/\//i.test(rawUrl)) {
    try {
      const parsed = new URL(rawUrl);
      if (parsed.origin === window.location.origin && parsed.pathname.startsWith("/api/")) {
        appendRemoteInstanceQuery(parsed);
        parsed.pathname = resolveTargetApiUrl(parsed.pathname);
        return parsed.toString();
      }
    } catch {
      return rawUrl;
    }
  }
  return rawUrl;
}

export function initializeRemoteContextFromLocation(
  location: { pathname?: string; search?: string } | undefined = typeof window !== "undefined"
    ? window.location
    : undefined,
): void {
  if (isDesktopShell()) {
    accessMode.value = "local";
    serverDeviceId.value = undefined;
    authState.value = "unknown";
    lastErrorCode.value = undefined;
    knownInstances.value = [];
    gateAvailable.value = false;
    return;
  }
  knownInstances.value = readKnownInstancesFromStorage();
  if (!isRemoteEntryLocation(location)) {
    return;
  }
  accessMode.value = "gate";
  const params = new URLSearchParams(location?.search ?? "");
  const queryId = normalizeServerDeviceId(params.get(DEVICE_QUERY_PARAM));
  if (queryId) {
    selectInstance(queryId);
    return;
  }
  if (params.has(DEVICE_QUERY_PARAM)) {
    lastErrorCode.value = "invalid_device_routing";
    return;
  }
  const stored = readCurrentInstanceFromStorage();
  if (stored && !isRemotePath(location?.pathname ?? "")) {
    serverDeviceId.value = stored;
  } else if (stored && location?.pathname?.includes("/remote/pair")) {
    serverDeviceId.value = stored;
  }
}

export function resetRemoteContextForTest(): void {
  desktopPeer.value = undefined;
  writeCurrentPeerToStorage(undefined);
  accessMode.value = "local";
  lanLabel.value = undefined;
  serverDeviceId.value = undefined;
  authState.value = "unknown";
  lastErrorCode.value = undefined;
  knownInstances.value = [];
  gateAvailable.value = undefined;
  sessionGeneration = 0;
  instanceChangeListeners.clear();
  revokedListeners.clear();
  pendingDeviceLabels.clear();
}

export function useRemoteContext() {
  return {
    accessMode: readonly(accessMode),
    lanLabel: readonly(lanLabel),
    remoteMode: readonly(remoteMode),
    serverDeviceId: readonly(serverDeviceId),
    authState: readonly(authState),
    lastErrorCode: readonly(lastErrorCode),
    knownInstances: readonly(knownInstances),
    gateAvailable: readonly(gateAvailable),
    isAuthorized: computed(() => isRemoteAuthorized()),
    selectInstance,
    rememberInstance,
    forgetInstance,
    setPendingDeviceLabel,
    consumePendingDeviceLabel,
    renameLanLabel,
    markAuthorized,
    markUnpaired,
    markOffline,
    markRevoked: notifyRemoteRevoked,
    setGateAvailable,
    enableRemoteMode,
    setErrorCode: (code: string | undefined) => {
      lastErrorCode.value = code;
    },
    onInstanceChange: onRemoteInstanceChange,
    onRevoked: onRemoteRevoked,
  };
}

initializeRemoteContextFromLocation();
