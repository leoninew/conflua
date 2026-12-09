import { computed, readonly, ref } from "vue";

import { browserStorage, readJSON, writeJSON } from "@/services/storage";
import type { RemotePeerTargetView } from "@/services/remotePeersApi";

export const INSTANCE_HEADER = "X-Conflua-Instance";
export const INSTANCE_QUERY_PARAM = "instance";
export const INSTANCE_ID_PATTERN = /^[a-zA-Z0-9_-]{4,32}$/;

export const GATE_ERROR_CODES = new Set([
  "invalid_instance_routing",
  "grant_missing",
  "grant_revoked",
  "origin_forbidden",
  "instance_not_found",
  "pairing_expired",
  "pairing_rate_limited",
  "instance_offline",
  "upstream_timeout",
]);

export type RemoteAuthState = "unknown" | "authorized" | "unpaired" | "revoked" | "offline";
export type RemoteRevocationCode = "grant_revoked" | "grant_missing";
export type RemoteRevocationTarget = {
  peerId?: string;
  instanceId?: string;
  generation?: number;
};

export type RemoteInstanceRecord = {
  instanceId: string;
  label?: string;
  lastUsedAt: string;
};

export type SavedClientConnection = {
  id: string;
  label: string;
  mode: "lan" | "gate";
  url: string;
  origin: string;
  instanceId?: string;
  lastUsedAt: string;
};

type InstanceChangeListener = (nextId: string | undefined, prevId: string | undefined) => void;
type RevokedListener = (code: RemoteRevocationCode) => void;

const KNOWN_INSTANCES_STORAGE_KEY = "conflua:remote:instances";
const CURRENT_INSTANCE_STORAGE_KEY = "conflua:remote:current-instance";
const LAN_LABEL_STORAGE_KEY = "conflua:remote:lan-label";
const SAVED_CONNECTIONS_STORAGE_KEY = "conflua:remote:saved-connections";
const MAX_KNOWN_INSTANCES = 20;

export type AccessMode = "local" | "gate" | "lan";
const accessMode = ref<AccessMode>("local");
const desktopPeer = ref<RemotePeerTargetView>();
export const activePeer = readonly(desktopPeer);
export const activePeerId = computed(() => desktopPeer.value?.targetId);
const remoteMode = computed(() => accessMode.value !== "local");
const lanLabel = ref<string>();
const instanceId = ref<string | undefined>(undefined);
const authState = ref<RemoteAuthState>("unknown");
const lastErrorCode = ref<string | undefined>(undefined);
const knownInstances = ref<RemoteInstanceRecord[]>([]);
const savedConnections = ref<SavedClientConnection[]>([]);
const gateAvailable = ref<boolean | undefined>(undefined);
let sessionGeneration = 0;

const instanceChangeListeners = new Set<InstanceChangeListener>();
const revokedListeners = new Set<RevokedListener>();

export function getRemoteSessionGeneration(): number {
  return sessionGeneration;
}

export function isValidInstanceId(value: unknown): value is string {
  return typeof value === "string" && INSTANCE_ID_PATTERN.test(value);
}

export function normalizeInstanceId(value: unknown): string | undefined {
  if (typeof value !== "string") {
    return undefined;
  }
  const trimmed = value.trim();
  return INSTANCE_ID_PATTERN.test(trimmed) ? trimmed : undefined;
}

export function isDesktopShell(): boolean {
  return typeof window !== "undefined" && Boolean(window.pywebview);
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
  if (previous?.targetId !== target?.targetId || previous?.status !== target?.status) {
    sessionGeneration++;
    for (const listener of instanceChangeListeners) {
      listener(target?.targetId, previous?.targetId);
    }
  }
}

export function captureRemoteTarget(): RemoteRevocationTarget {
  return {
    peerId: activePeerId.value,
    instanceId: getActiveInstanceId(),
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
    if (params.has(INSTANCE_QUERY_PARAM)) {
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

function normalizeKnownRecord(value: unknown): RemoteInstanceRecord | undefined {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    return undefined;
  }
  const raw = value as Record<string, unknown>;
  const id = normalizeInstanceId(raw.instanceId);
  if (!id) {
    return undefined;
  }
  const label = typeof raw.label === "string" && raw.label.trim() ? raw.label.trim() : undefined;
  const lastUsedAt =
    typeof raw.lastUsedAt === "string" && raw.lastUsedAt.trim()
      ? raw.lastUsedAt
      : new Date(0).toISOString();
  return {
    instanceId: id,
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
    const raw = readJSON<unknown>(storage, KNOWN_INSTANCES_STORAGE_KEY, []);
    if (!Array.isArray(raw)) {
      return [];
    }
    const deduped = new Map<string, RemoteInstanceRecord>();
    for (const entry of raw) {
      const normalized = normalizeKnownRecord(entry);
      if (normalized && !deduped.has(normalized.instanceId)) {
        deduped.set(normalized.instanceId, normalized);
      }
    }
    return [...deduped.values()]
      .sort((left, right) => right.lastUsedAt.localeCompare(left.lastUsedAt))
      .slice(0, MAX_KNOWN_INSTANCES);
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
    writeJSON(storage, KNOWN_INSTANCES_STORAGE_KEY, records);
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
    return normalizeInstanceId(storage.getItem(CURRENT_INSTANCE_STORAGE_KEY));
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
      storage.setItem(CURRENT_INSTANCE_STORAGE_KEY, id);
    } else {
      storage.removeItem(CURRENT_INSTANCE_STORAGE_KEY);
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
    const raw = storage.getItem(LAN_LABEL_STORAGE_KEY);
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
    storage.setItem(LAN_LABEL_STORAGE_KEY, label);
  } catch {
    // Ignore storage quota or private-mode errors.
  }
}

function readSavedConnectionsFromStorage(): SavedClientConnection[] {
  const storage = safeStorage();
  if (!storage) {
    return [];
  }
  const raw = readJSON<unknown>(storage, SAVED_CONNECTIONS_STORAGE_KEY, []);
  if (!Array.isArray(raw)) {
    return [];
  }
  const seen = new Set<string>();
  const records: SavedClientConnection[] = [];
  for (const item of raw) {
    if (!item || typeof item !== "object" || Array.isArray(item)) {
      continue;
    }
    const entry = item as Record<string, unknown>;
    const id = typeof entry.id === "string" ? entry.id.trim() : "";
    const url = typeof entry.url === "string" ? entry.url.trim() : "";
    const origin = typeof entry.origin === "string" ? entry.origin.trim() : "";
    const mode = entry.mode === "lan" || entry.mode === "gate" ? entry.mode : null;
    if (!id || !url || !origin || !mode || seen.has(id)) {
      continue;
    }
    seen.add(id);
    const label =
      typeof entry.label === "string" && entry.label.trim() ? entry.label.trim() : origin;
    const instanceIdValue =
      typeof entry.instanceId === "string" && isValidInstanceId(entry.instanceId.trim())
        ? entry.instanceId.trim()
        : undefined;
    const lastUsedAt =
      typeof entry.lastUsedAt === "string" && entry.lastUsedAt
        ? entry.lastUsedAt
        : new Date(0).toISOString();
    records.push({
      id,
      label,
      mode,
      url,
      origin,
      ...(instanceIdValue ? { instanceId: instanceIdValue } : {}),
      lastUsedAt,
    });
    if (records.length >= MAX_KNOWN_INSTANCES) {
      break;
    }
  }
  return records;
}

function writeSavedConnectionsToStorage(records: SavedClientConnection[]): void {
  const storage = safeStorage();
  if (!storage) {
    return;
  }
  writeJSON(storage, SAVED_CONNECTIONS_STORAGE_KEY, records.slice(0, MAX_KNOWN_INSTANCES));
}

function defaultSavedConnectionLabel(
  origin: string,
  mode: "lan" | "gate",
  instanceIdValue?: string,
): string {
  if (mode === "gate" && instanceIdValue) {
    return instanceIdValue;
  }
  try {
    return new URL(origin).host || origin;
  } catch {
    return origin;
  }
}

export function rememberSavedConnection(input: {
  mode: "lan" | "gate";
  url: string;
  origin: string;
  instanceId?: string;
  label?: string;
}): SavedClientConnection | null {
  const url = input.url.trim();
  const origin = input.origin.trim().replace(/\/+$/, "");
  if (!url || !origin) {
    return null;
  }
  const normalizedInstanceId =
    input.mode === "gate" && input.instanceId ? normalizeInstanceId(input.instanceId) : undefined;
  const id =
    input.mode === "gate" && normalizedInstanceId
      ? `gate:${origin}:${normalizedInstanceId}`
      : `lan:${origin}`;
  const current = savedConnections.value.length
    ? savedConnections.value
    : readSavedConnectionsFromStorage();
  const existing = current.find((entry) => entry.id === id);
  const trimmedLabel = input.label?.trim();
  const nextRecord: SavedClientConnection = {
    id,
    label:
      trimmedLabel ||
      existing?.label ||
      defaultSavedConnectionLabel(origin, input.mode, normalizedInstanceId),
    mode: input.mode,
    url,
    origin,
    ...(normalizedInstanceId ? { instanceId: normalizedInstanceId } : {}),
    lastUsedAt: new Date().toISOString(),
  };
  const next = [nextRecord, ...current.filter((entry) => entry.id !== id)].slice(
    0,
    MAX_KNOWN_INSTANCES,
  );
  savedConnections.value = next;
  writeSavedConnectionsToStorage(next);
  return nextRecord;
}

export function renameSavedConnection(id: string, label: string): boolean {
  const trimmed = label.trim();
  if (!trimmed) {
    return false;
  }
  const current = savedConnections.value.length
    ? savedConnections.value
    : readSavedConnectionsFromStorage();
  if (!current.some((entry) => entry.id === id)) {
    return false;
  }
  const next = current.map((entry) => (entry.id === id ? { ...entry, label: trimmed } : entry));
  savedConnections.value = next;
  writeSavedConnectionsToStorage(next);
  return true;
}

export function forgetSavedConnection(id: string): void {
  const current = savedConnections.value.length
    ? savedConnections.value
    : readSavedConnectionsFromStorage();
  const next = current.filter((entry) => entry.id !== id);
  savedConnections.value = next;
  writeSavedConnectionsToStorage(next);
}

export function rememberInstance(id: string, label?: string): boolean {
  const normalized = normalizeInstanceId(id);
  if (!normalized) {
    return false;
  }
  const existing = knownInstances.value.find((entry) => entry.instanceId === normalized);
  const trimmedLabel = label?.trim();
  const nextRecord: RemoteInstanceRecord = {
    instanceId: normalized,
    ...(trimmedLabel ? { label: trimmedLabel } : existing?.label ? { label: existing.label } : {}),
    lastUsedAt: new Date().toISOString(),
  };
  const next = [
    nextRecord,
    ...knownInstances.value.filter((entry) => entry.instanceId !== normalized),
  ].slice(0, MAX_KNOWN_INSTANCES);
  knownInstances.value = next;
  writeKnownInstancesToStorage(next);
  return true;
}

export function forgetInstance(id: string): void {
  const normalized = normalizeInstanceId(id);
  if (!normalized) {
    return;
  }
  const next = knownInstances.value.filter((entry) => entry.instanceId !== normalized);
  knownInstances.value = next;
  writeKnownInstancesToStorage(next);
  if (instanceId.value === normalized) {
    selectInstance(undefined);
  }
}

export function selectInstance(nextId: string | undefined, label?: string): boolean {
  if (accessMode.value === "lan") {
    return false;
  }
  if (nextId !== undefined && !isValidInstanceId(nextId)) {
    return false;
  }
  const previous = instanceId.value;
  instanceId.value = nextId;
  writeCurrentInstanceToStorage(nextId);
  if (nextId) {
    rememberInstance(nextId, label);
  }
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

export function getActiveInstanceId(): string | undefined {
  return isRemoteMode() ? instanceId.value : undefined;
}

export function getGateInstanceId(): string | undefined {
  return accessMode.value === "gate" ? getActiveInstanceId() : undefined;
}

export function enableLanMode(id: string, label?: string): void {
  if (isDesktopShell()) {
    return;
  }
  selectDesktopPeer(undefined);
  accessMode.value = "lan";
  instanceId.value = id;
  lanLabel.value = readStoredLanLabel() || label;
  savedConnections.value = readSavedConnectionsFromStorage();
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
  return isRemoteMode() && Boolean(instanceId.value) && authState.value === "authorized";
}

export function readStoredCurrentInstanceId(): string | undefined {
  return readCurrentInstanceFromStorage();
}

export function enableRemoteMode(preferredInstanceId?: string): void {
  if (isDesktopShell() || accessMode.value === "lan") {
    return;
  }
  if (!knownInstances.value.length) {
    knownInstances.value = readKnownInstancesFromStorage();
  }
  selectDesktopPeer(undefined);
  accessMode.value = "gate";
  if (preferredInstanceId && isValidInstanceId(preferredInstanceId)) {
    selectInstance(preferredInstanceId);
  } else if (!instanceId.value) {
    const stored = readCurrentInstanceFromStorage();
    if (stored) {
      instanceId.value = stored;
      rememberInstance(stored);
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

export function markAuthorized(targetInstanceId?: string): void {
  if (accessMode.value !== "lan" && targetInstanceId && isValidInstanceId(targetInstanceId)) {
    if (instanceId.value !== targetInstanceId) {
      selectInstance(targetInstanceId);
    } else {
      rememberInstance(targetInstanceId);
    }
  }
  authState.value = "authorized";
  lastErrorCode.value = undefined;
}

export function markUnpaired(errorCode?: string): void {
  authState.value = "unpaired";
  lastErrorCode.value = errorCode;
}

export function markOffline(errorCode = "instance_offline"): void {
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
  if (target?.instanceId !== undefined && target.instanceId !== instanceId.value) {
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
  const activeId = getGateInstanceId();
  if (activeId) {
    url.searchParams.set(INSTANCE_QUERY_PARAM, activeId);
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
  const activeId = getGateInstanceId();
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
    instanceId.value = undefined;
    authState.value = "unknown";
    lastErrorCode.value = undefined;
    knownInstances.value = [];
    savedConnections.value = [];
    gateAvailable.value = false;
    return;
  }
  knownInstances.value = readKnownInstancesFromStorage();
  savedConnections.value = readSavedConnectionsFromStorage();
  if (!isRemoteEntryLocation(location)) {
    return;
  }
  accessMode.value = "gate";
  const params = new URLSearchParams(location?.search ?? "");
  const queryId = normalizeInstanceId(params.get(INSTANCE_QUERY_PARAM));
  if (queryId) {
    selectInstance(queryId);
    return;
  }
  if (params.has(INSTANCE_QUERY_PARAM)) {
    lastErrorCode.value = "invalid_instance_routing";
    return;
  }
  const stored = readCurrentInstanceFromStorage();
  if (stored && !isRemotePath(location?.pathname ?? "")) {
    instanceId.value = stored;
    rememberInstance(stored);
  } else if (stored && location?.pathname?.includes("/remote/pair")) {
    instanceId.value = stored;
    rememberInstance(stored);
  }
}

export function resetRemoteContextForTest(): void {
  desktopPeer.value = undefined;
  accessMode.value = "local";
  lanLabel.value = undefined;
  instanceId.value = undefined;
  authState.value = "unknown";
  lastErrorCode.value = undefined;
  knownInstances.value = [];
  savedConnections.value = [];
  gateAvailable.value = undefined;
  sessionGeneration = 0;
  instanceChangeListeners.clear();
  revokedListeners.clear();
}

export function useRemoteContext() {
  return {
    accessMode: readonly(accessMode),
    lanLabel: readonly(lanLabel),
    remoteMode: readonly(remoteMode),
    instanceId: readonly(instanceId),
    authState: readonly(authState),
    lastErrorCode: readonly(lastErrorCode),
    knownInstances: readonly(knownInstances),
    savedConnections: readonly(savedConnections),
    gateAvailable: readonly(gateAvailable),
    isAuthorized: computed(() => isRemoteAuthorized()),
    selectInstance,
    rememberInstance,
    forgetInstance,
    rememberSavedConnection,
    renameSavedConnection,
    forgetSavedConnection,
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
