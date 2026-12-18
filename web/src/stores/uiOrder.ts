import { defineStore } from "pinia";
import { ref } from "vue";

import {
  fetchUiOrder,
  updateUiOrder,
  type UiOrder,
  type UiOrderPatch,
} from "@/services/uiOrderApi";

const UI_ORDER_VERSION = 1;

function hasControlChars(value: string): boolean {
  for (let index = 0; index < value.length; index += 1) {
    if (value.charCodeAt(index) < 32) {
      return true;
    }
  }
  return false;
}

export function memberTreeOrderKey(roomId: string, channelId: string): string {
  return `${encodeURIComponent(roomId)}:${encodeURIComponent(channelId)}`;
}

export function normalizeUiOrderIds(raw: unknown): string[] {
  if (!Array.isArray(raw)) {
    return [];
  }
  const result: string[] = [];
  const seen = new Set<string>();
  for (const entry of raw) {
    if (typeof entry !== "string" || hasControlChars(entry)) {
      continue;
    }
    const id = entry.trim();
    if (!id || seen.has(id)) {
      continue;
    }
    seen.add(id);
    result.push(id);
  }
  return result;
}

export function normalizeUiOrderMap(raw: unknown): Record<string, string[]> {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) {
    return {};
  }
  const result: Record<string, string[]> = {};
  for (const [rawKey, rawValue] of Object.entries(raw as Record<string, unknown>)) {
    if (hasControlChars(rawKey)) {
      continue;
    }
    const key = rawKey.trim();
    if (!key) {
      continue;
    }
    const ids = normalizeUiOrderIds(rawValue);
    if (ids.length > 0) {
      result[key] = ids;
    }
  }
  return result;
}

export function normalizeUiOrder(raw: unknown): Required<UiOrder> {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) {
    return {
      version: UI_ORDER_VERSION,
      rooms: [],
      collapsedRooms: [],
      channels: {},
      memberTrees: {},
    };
  }
  const payload = raw as Record<string, unknown>;
  return {
    version: UI_ORDER_VERSION,
    rooms: normalizeUiOrderIds(payload.rooms),
    collapsedRooms: normalizeUiOrderIds(payload.collapsedRooms ?? payload.collapsed_rooms),
    channels: normalizeUiOrderMap(payload.channels),
    memberTrees: normalizeUiOrderMap(payload.memberTrees ?? payload.member_trees),
  };
}

export const useUiOrderStore = defineStore("uiOrder", () => {
  const rooms = ref<string[]>([]);
  const collapsedRooms = ref<string[]>([]);
  const channels = ref<Record<string, string[]>>({});
  const memberTrees = ref<Record<string, string[]>>({});
  const loaded = ref(false);
  const loading = ref(false);

  let generation = 0;
  let pendingLoad: Promise<boolean> | undefined;
  let flushPromise: Promise<void> | undefined;

  let roomsRevision = 0;
  let collapsedRoomsRevision = 0;
  const channelRevisions = new Map<string, number>();
  const memberTreeRevisions = new Map<string, number>();

  let queuedRooms: string[] | undefined;
  let queuedCollapsedRooms: string[] | undefined;
  const queuedChannels = new Map<string, string[] | null>();
  const queuedMemberTrees = new Map<string, string[] | null>();

  function applyRemoteOrder(
    remote: Required<UiOrder>,
    snapshot: {
      roomsRev: number;
      collapsedRoomsRev: number;
      channelRevs: Map<string, number>;
      treeRevs: Map<string, number>;
    },
  ): void {
    if (roomsRevision === snapshot.roomsRev) {
      rooms.value = remote.rooms;
    }
    if (collapsedRoomsRevision === snapshot.collapsedRoomsRev) {
      collapsedRooms.value = remote.collapsedRooms;
    }

    const nextChannels: Record<string, string[]> = { ...remote.channels };
    for (const [roomId, rev] of channelRevisions.entries()) {
      if (rev !== (snapshot.channelRevs.get(roomId) ?? 0)) {
        const localValue = channels.value[roomId];
        if (localValue && localValue.length > 0) {
          nextChannels[roomId] = localValue;
        } else {
          delete nextChannels[roomId];
        }
      }
    }
    channels.value = nextChannels;

    const nextTrees: Record<string, string[]> = { ...remote.memberTrees };
    for (const [scopeKey, rev] of memberTreeRevisions.entries()) {
      if (rev !== (snapshot.treeRevs.get(scopeKey) ?? 0)) {
        const localValue = memberTrees.value[scopeKey];
        if (localValue && localValue.length > 0) {
          nextTrees[scopeKey] = localValue;
        } else {
          delete nextTrees[scopeKey];
        }
      }
    }
    memberTrees.value = nextTrees;
  }

  async function load(options?: { force?: boolean }): Promise<boolean> {
    if (!options?.force && pendingLoad) {
      return pendingLoad;
    }
    const version = generation;
    const snapshot = {
      roomsRev: roomsRevision,
      collapsedRoomsRev: collapsedRoomsRevision,
      channelRevs: new Map(channelRevisions),
      treeRevs: new Map(memberTreeRevisions),
    };
    loading.value = true;
    const request = (async () => {
      try {
        const raw = await fetchUiOrder();
        if (version !== generation) {
          return false;
        }
        applyRemoteOrder(normalizeUiOrder(raw), snapshot);
        loaded.value = true;
        return true;
      } catch {
        return false;
      }
    })().finally(() => {
      if (version === generation) {
        loading.value = false;
        if (pendingLoad === request) {
          pendingLoad = undefined;
        }
      }
    });
    pendingLoad = request;
    return request;
  }

  function ensureLoaded(): Promise<boolean> {
    if (loaded.value) {
      return Promise.resolve(true);
    }
    return load();
  }

  function hasQueuedUpdates(): boolean {
    return (
      queuedRooms !== undefined ||
      queuedCollapsedRooms !== undefined ||
      queuedChannels.size > 0 ||
      queuedMemberTrees.size > 0
    );
  }

  function scheduleFlush(): Promise<void> {
    if (flushPromise) {
      return flushPromise;
    }
    const version = generation;
    const task = (async () => {
      while (version === generation && hasQueuedUpdates()) {
        const patch: UiOrderPatch = {};
        if (queuedRooms !== undefined) {
          patch.rooms = queuedRooms;
          queuedRooms = undefined;
        }
        if (queuedCollapsedRooms !== undefined) {
          patch.collapsedRooms = queuedCollapsedRooms;
          queuedCollapsedRooms = undefined;
        }
        if (queuedChannels.size > 0) {
          patch.channels = Object.fromEntries(queuedChannels.entries());
          queuedChannels.clear();
        }
        if (queuedMemberTrees.size > 0) {
          patch.memberTrees = Object.fromEntries(queuedMemberTrees.entries());
          queuedMemberTrees.clear();
        }
        const snapshot = {
          roomsRev: roomsRevision,
          collapsedRoomsRev: collapsedRoomsRevision,
          channelRevs: new Map(channelRevisions),
          treeRevs: new Map(memberTreeRevisions),
        };
        try {
          const updated = await updateUiOrder(patch);
          if (version !== generation) {
            return;
          }
          applyRemoteOrder(normalizeUiOrder(updated), snapshot);
          loaded.value = true;
        } catch {
          // Keep optimistic order interactive; do not disrupt business workflows on save failure.
          return;
        }
      }
    })().finally(() => {
      if (flushPromise === task) {
        flushPromise = undefined;
      }
      if (version === generation && hasQueuedUpdates()) {
        void scheduleFlush();
      }
    });
    flushPromise = task;
    return task;
  }

  function flush(): Promise<void> {
    return flushPromise ?? Promise.resolve();
  }

  function setRoomOrder(ids: readonly string[]): void {
    const cleaned = normalizeUiOrderIds(ids);
    rooms.value = cleaned;
    roomsRevision += 1;
    queuedRooms = cleaned;
    void scheduleFlush();
  }

  function setCollapsedRooms(ids: readonly string[]): void {
    const cleaned = normalizeUiOrderIds(ids);
    collapsedRooms.value = cleaned;
    collapsedRoomsRevision += 1;
    queuedCollapsedRooms = cleaned;
    void scheduleFlush();
  }

  function collapseRoom(roomId: string): void {
    const cleanedId = roomId.trim();
    if (!cleanedId || collapsedRooms.value.includes(cleanedId)) {
      return;
    }
    setCollapsedRooms([...collapsedRooms.value, cleanedId]);
  }

  function uncollapseRoom(roomId: string): void {
    const cleanedId = roomId.trim();
    if (!cleanedId || !collapsedRooms.value.includes(cleanedId)) {
      return;
    }
    setCollapsedRooms(collapsedRooms.value.filter((id) => id !== cleanedId));
  }

  function getChannelOrder(roomId: string | undefined): string[] {
    if (!roomId) {
      return [];
    }
    return channels.value[roomId] ?? [];
  }

  function setChannelOrder(roomId: string | undefined, ids: readonly string[]): void {
    if (!roomId) {
      return;
    }
    const cleaned = normalizeUiOrderIds(ids);
    if (cleaned.length > 0) {
      channels.value = { ...channels.value, [roomId]: cleaned };
    } else {
      const next = { ...channels.value };
      delete next[roomId];
      channels.value = next;
    }
    channelRevisions.set(roomId, (channelRevisions.get(roomId) ?? 0) + 1);
    queuedChannels.set(roomId, cleaned.length > 0 ? cleaned : null);
    void scheduleFlush();
  }

  function getMemberTreeOrder(roomId: string | undefined, channelId: string | undefined): string[] {
    if (!roomId || !channelId) {
      return [];
    }
    return memberTrees.value[memberTreeOrderKey(roomId, channelId)] ?? [];
  }

  function setMemberTreeOrder(
    roomId: string | undefined,
    channelId: string | undefined,
    keys: readonly string[],
  ): void {
    if (!roomId || !channelId) {
      return;
    }
    const scopeKey = memberTreeOrderKey(roomId, channelId);
    const cleaned = normalizeUiOrderIds(keys);
    if (cleaned.length > 0) {
      memberTrees.value = { ...memberTrees.value, [scopeKey]: cleaned };
    } else {
      const next = { ...memberTrees.value };
      delete next[scopeKey];
      memberTrees.value = next;
    }
    memberTreeRevisions.set(scopeKey, (memberTreeRevisions.get(scopeKey) ?? 0) + 1);
    queuedMemberTrees.set(scopeKey, cleaned.length > 0 ? cleaned : null);
    void scheduleFlush();
  }

  function reset(): void {
    generation += 1;
    pendingLoad = undefined;
    flushPromise = undefined;
    rooms.value = [];
    collapsedRooms.value = [];
    channels.value = {};
    memberTrees.value = {};
    loaded.value = false;
    loading.value = false;
    roomsRevision = 0;
    collapsedRoomsRevision = 0;
    channelRevisions.clear();
    memberTreeRevisions.clear();
    queuedRooms = undefined;
    queuedCollapsedRooms = undefined;
    queuedChannels.clear();
    queuedMemberTrees.clear();
  }

  return {
    rooms,
    collapsedRooms,
    channels,
    memberTrees,
    loaded,
    loading,
    load,
    ensureLoaded,
    flush,
    setRoomOrder,
    setCollapsedRooms,
    collapseRoom,
    uncollapseRoom,
    getChannelOrder,
    setChannelOrder,
    getMemberTreeOrder,
    setMemberTreeOrder,
    reset,
  };
});
