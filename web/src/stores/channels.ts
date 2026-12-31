import { defineStore } from "pinia";
import { ref } from "vue";

import { createChannelSelectionStorage } from "@/domains/channel/channelSelection";
import { createRoomMainTabStorage } from "@/domains/room/useRoomPanel";
import { roomCacheKey } from "@/services/cacheKeys";
import { ApiClientError, describeApiError } from "@/services/api";
import type { MessageDescriptor } from "@/i18n";
import {
  archiveChannel,
  createChannel as createChannelRequest,
  deleteChannel,
  fetchArchivedChannels,
  fetchChannel,
  fetchChannels,
  unarchiveChannel,
  updateChannel,
} from "@/services/channelApi";
import type {
  ArchiveChannelOptions,
  Channel,
  CreateChannel,
  DeleteChannelOptions,
  UpdateChannel,
} from "@/services/channelApi";

export const ARCHIVED_CHANNEL_LIMIT = 5;

function mergeChannels(existing: Channel[], incoming: Channel[]): Channel[] {
  const byId = new Map<string, Channel>();
  for (const item of existing) {
    byId.set(item.id, item);
  }
  for (const item of incoming) {
    byId.set(item.id, item);
  }
  return Array.from(byId.values());
}

function sortArchived(items: Channel[]): Channel[] {
  return items
    .filter((item) => item.status === "archived")
    .sort(
      (left, right) =>
        (Date.parse(right.archivedAt ?? "") || 0) - (Date.parse(left.archivedAt ?? "") || 0) ||
        right.id.localeCompare(left.id),
    );
}

export const useChannelsStore = defineStore("channels", () => {
  const selectionStorage = createChannelSelectionStorage();
  const mainTabStorage = createRoomMainTabStorage();
  const byRoom = ref<Record<string, Channel[]>>({});
  const archivedByRoom = ref<Record<string, Channel[]>>({});
  const archivedTotals = ref<Record<string, number>>({});
  const archivedLoadedByRoom = ref<Record<string, boolean>>({});
  const archivedLoadingByRoom = ref<Record<string, boolean>>({});
  const archivedLoadingMoreByRoom = ref<Record<string, boolean>>({});
  const archivedErrorsByRoom = ref<Record<string, MessageDescriptor | null>>({});
  const lookedUpByRoom = ref<Record<string, Record<string, Channel>>>({});
  const loadedRooms = ref<Record<string, boolean>>({});
  const loading = ref<Record<string, boolean>>({});
  const errors = ref<Record<string, MessageDescriptor | null>>({});
  const recent = ref<Record<string, string>>({});
  const pending = new Map<string, Promise<Channel[]>>();
  const archivedPending = new Map<string, Promise<Channel[]>>();
  const archivedMorePending = new Map<string, Promise<Channel[]>>();
  const controllers = new Map<string, AbortController>();
  const archivedControllers = new Map<string, AbortController>();
  const archivedMoreControllers = new Map<string, AbortController>();
  const roomVersions = new Map<string, number>();
  const archivedVersions = new Map<string, number>();
  let storeGeneration = 0;

  function bumpRoomVersion(key: string): number {
    const next = (roomVersions.get(key) ?? 0) + 1;
    roomVersions.set(key, next);
    return next;
  }

  function bumpArchivedVersion(key: string): number {
    const next = (archivedVersions.get(key) ?? 0) + 1;
    archivedVersions.set(key, next);
    return next;
  }

  function retainLookedUp(key: string, items: Channel[]): void {
    const existing = { ...(lookedUpByRoom.value[key] ?? {}) };
    for (const item of items) {
      if (item.status === "archived") {
        existing[item.id] = item;
      } else {
        delete existing[item.id];
      }
    }
    lookedUpByRoom.value[key] = existing;
  }

  function dropLookedUp(key: string, channelId: string): void {
    const existing = lookedUpByRoom.value[key];
    if (!existing || !(channelId in existing)) {
      return;
    }
    const next = { ...existing };
    delete next[channelId];
    lookedUpByRoom.value[key] = next;
  }

  function channels(roomId: string): Channel[] {
    return byRoom.value[roomCacheKey(roomId, "channels")] ?? [];
  }

  function activeChannels(roomId: string): Channel[] {
    return channels(roomId).filter((channel) => channel.status === "active" && !channel.archivedAt);
  }

  function channel(roomId: string, channelId: string): Channel | undefined {
    const key = roomCacheKey(roomId, "channels");
    return (
      channels(roomId).find((candidate) => candidate.id === channelId) ??
      lookedUpByRoom.value[key]?.[channelId]
    );
  }

  function archivedChannels(roomId: string): Channel[] {
    const key = roomCacheKey(roomId, "channels");
    if (key in archivedByRoom.value) {
      return archivedByRoom.value[key] ?? [];
    }
    return sortArchived(channels(roomId)).slice(0, ARCHIVED_CHANNEL_LIMIT);
  }

  function archivedTotal(roomId: string): number {
    const key = roomCacheKey(roomId, "channels");
    if (key in archivedTotals.value) {
      return archivedTotals.value[key] ?? 0;
    }
    return channels(roomId).filter((item) => item.status === "archived").length;
  }

  function archivedLoaded(roomId: string): boolean {
    return Boolean(archivedLoadedByRoom.value[roomCacheKey(roomId, "channels")]);
  }

  function archivedLoading(roomId: string): boolean {
    return Boolean(archivedLoadingByRoom.value[roomCacheKey(roomId, "channels")]);
  }

  function archivedLoadingMore(roomId: string): boolean {
    return Boolean(archivedLoadingMoreByRoom.value[roomCacheKey(roomId, "channels")]);
  }

  function archivedHasMore(roomId: string): boolean {
    if (!archivedLoaded(roomId)) {
      return false;
    }
    return archivedChannels(roomId).length < archivedTotal(roomId);
  }

  function archivedError(roomId: string): MessageDescriptor | null {
    return archivedErrorsByRoom.value[roomCacheKey(roomId, "channels")] ?? null;
  }

  function resolveChannelId(roomId: string, requested: string): string | undefined {
    return channel(roomId, requested)?.id;
  }

  async function refreshArchived(roomId: string): Promise<void> {
    const key = roomCacheKey(roomId, "channels");
    const version = bumpArchivedVersion(key);
    archivedControllers.get(key)?.abort();
    archivedPending.delete(key);
    archivedMoreControllers.get(key)?.abort();
    archivedMoreControllers.delete(key);
    archivedMorePending.delete(key);
    archivedLoadingMoreByRoom.value[key] = false;
    const controller = new AbortController();
    archivedControllers.set(key, controller);
    const limit = Math.max(ARCHIVED_CHANNEL_LIMIT, (archivedByRoom.value[key] ?? []).length);
    try {
      const page = await fetchArchivedChannels(roomId, {
        limit,
        offset: 0,
        signal: controller.signal,
      });
      if (archivedControllers.get(key) !== controller || archivedVersions.get(key) !== version) {
        return;
      }
      archivedByRoom.value[key] = page.channels;
      archivedTotals.value[key] = page.total;
      archivedLoadedByRoom.value[key] = true;
      const active = activeChannels(roomId);
      const retained = Object.values(lookedUpByRoom.value[key] ?? {});
      byRoom.value[key] = mergeChannels(mergeChannels(active, page.channels), retained);
    } catch {
      // Preserve current local state when background backfill fails or is superseded.
    } finally {
      if (archivedControllers.get(key) === controller) {
        archivedControllers.delete(key);
      }
    }
  }

  async function loadArchived(roomId: string, force = false): Promise<Channel[]> {
    const key = roomCacheKey(roomId, "channels");
    if (!force && archivedLoadedByRoom.value[key]) {
      return archivedChannels(roomId);
    }
    const inFlight = archivedPending.get(key);
    if (!force && inFlight) {
      return inFlight;
    }
    const version = bumpArchivedVersion(key);
    archivedControllers.get(key)?.abort();
    archivedMoreControllers.get(key)?.abort();
    archivedMoreControllers.delete(key);
    archivedMorePending.delete(key);
    archivedLoadingMoreByRoom.value[key] = false;
    const controller = new AbortController();
    archivedControllers.set(key, controller);
    archivedLoadingByRoom.value[key] = true;
    archivedErrorsByRoom.value[key] = null;
    const request = fetchArchivedChannels(roomId, {
      limit: ARCHIVED_CHANNEL_LIMIT,
      offset: 0,
      signal: controller.signal,
    })
      .then(async (archivedPage) => {
        if (archivedControllers.get(key) !== controller || archivedVersions.get(key) !== version) {
          return archivedPage.channels;
        }
        const active = activeChannels(roomId);
        const knownIds = new Set([
          ...active.map((item) => item.id),
          ...archivedPage.channels.map((item) => item.id),
        ]);
        const retainedMap: Record<string, Channel> = {};
        if (archivedPage.total > 0) {
          const candidates = Object.values(lookedUpByRoom.value[key] ?? {}).filter(
            (item) => !knownIds.has(item.id),
          );
          const verified = await Promise.all(
            candidates.map((item) =>
              fetchChannel(roomId, item.id, controller.signal).catch(() => undefined),
            ),
          );
          if (
            archivedControllers.get(key) !== controller ||
            archivedVersions.get(key) !== version
          ) {
            return archivedPage.channels;
          }
          for (const item of verified) {
            if (item && item.status === "archived" && item.roomId === roomId) {
              retainedMap[item.id] = item;
            }
          }
        }
        lookedUpByRoom.value[key] = retainedMap;
        archivedByRoom.value[key] = archivedPage.channels;
        archivedTotals.value[key] = archivedPage.total;
        archivedLoadedByRoom.value[key] = true;
        byRoom.value[key] = mergeChannels(
          mergeChannels(activeChannels(roomId), archivedPage.channels),
          Object.values(retainedMap),
        );
        return archivedPage.channels;
      })
      .catch((caught: unknown) => {
        if (archivedControllers.get(key) === controller) {
          archivedErrorsByRoom.value[key] = describeApiError(caught, "errors.channelLoad");
        }
        throw caught;
      })
      .finally(() => {
        if (archivedControllers.get(key) === controller) {
          archivedPending.delete(key);
          archivedControllers.delete(key);
          archivedLoadingByRoom.value[key] = false;
        }
      });
    archivedPending.set(key, request);
    return request;
  }

  async function loadMoreArchived(roomId: string): Promise<Channel[]> {
    const key = roomCacheKey(roomId, "channels");
    if (!archivedLoadedByRoom.value[key]) {
      return loadArchived(roomId);
    }
    const inFlight = archivedMorePending.get(key);
    if (inFlight) {
      return inFlight;
    }
    const existing = archivedByRoom.value[key] ?? [];
    if (existing.length >= archivedTotal(roomId)) {
      return existing;
    }
    const version = archivedVersions.get(key) ?? 0;
    const offset = existing.length;
    const controller = new AbortController();
    archivedMoreControllers.set(key, controller);
    archivedLoadingMoreByRoom.value[key] = true;
    const request = fetchArchivedChannels(roomId, {
      limit: ARCHIVED_CHANNEL_LIMIT,
      offset,
      signal: controller.signal,
    })
      .then((page) => {
        if (
          archivedMoreControllers.get(key) !== controller ||
          (archivedVersions.get(key) ?? 0) !== version
        ) {
          return archivedByRoom.value[key] ?? existing;
        }
        const current = archivedByRoom.value[key] ?? [];
        const merged = mergeChannels(current, page.channels);
        archivedByRoom.value[key] = merged;
        archivedTotals.value[key] = page.total;
        const retained = Object.values(lookedUpByRoom.value[key] ?? {});
        byRoom.value[key] = mergeChannels(mergeChannels(activeChannels(roomId), merged), retained);
        return merged;
      })
      .finally(() => {
        if (archivedMoreControllers.get(key) === controller) {
          archivedMorePending.delete(key);
          archivedMoreControllers.delete(key);
          archivedLoadingMoreByRoom.value[key] = false;
        }
      });
    archivedMorePending.set(key, request);
    return request;
  }

  async function searchArchived(
    roomId: string,
    keyword: string,
    signal?: AbortSignal,
  ): Promise<Channel[]> {
    const key = roomCacheKey(roomId, "channels");
    const version = archivedVersions.get(key) ?? 0;
    const page = await fetchArchivedChannels(roomId, {
      keyword: keyword.trim() || undefined,
      limit: ARCHIVED_CHANNEL_LIMIT,
      signal,
    });
    if ((archivedVersions.get(key) ?? 0) !== version) {
      return [];
    }
    byRoom.value[key] = mergeChannels(channels(roomId), page.channels);
    return page.channels;
  }

  function isLoaded(roomId: string): boolean {
    return Boolean(loadedRooms.value[roomCacheKey(roomId, "channels")]);
  }

  async function load(
    roomId: string,
    force = false,
    loadOptions?: { background?: boolean },
  ): Promise<Channel[]> {
    const key = roomCacheKey(roomId, "channels");
    const selectionKey = roomCacheKey(roomId, "selected-channel");
    if (!force && loadedRooms.value[key]) {
      return channels(roomId);
    }
    const inFlight = pending.get(key);
    if (!force && inFlight) {
      return inFlight;
    }
    const version = bumpRoomVersion(key);
    controllers.get(key)?.abort();
    const controller = new AbortController();
    controllers.set(key, controller);
    if (!loadOptions?.background || !loadedRooms.value[key]) {
      loading.value[key] = true;
    }
    errors.value[key] = null;
    const request = fetchChannels(roomId, { status: "active", signal: controller.signal })
      .then((active) => {
        if (controllers.get(key) !== controller || roomVersions.get(key) !== version) {
          return active;
        }
        const activeIds = new Set(active.map((item) => item.id));
        const existingArchived = archivedByRoom.value[key] ?? [];
        const filteredArchived = existingArchived.filter((item) => !activeIds.has(item.id));
        if (key in archivedByRoom.value && filteredArchived.length !== existingArchived.length) {
          archivedByRoom.value[key] = filteredArchived;
        }
        const retained = Object.values(lookedUpByRoom.value[key] ?? {}).filter(
          (item) => !activeIds.has(item.id),
        );
        if (key in lookedUpByRoom.value) {
          const retainedMap: Record<string, Channel> = {};
          for (const item of retained) {
            retainedMap[item.id] = item;
          }
          lookedUpByRoom.value[key] = retainedMap;
        }
        const result = mergeChannels(mergeChannels(filteredArchived, retained), active);
        byRoom.value[key] = result;
        loadedRooms.value[key] = true;
        const stored = recent.value[selectionKey] ?? selectionStorage.load(roomId);
        const selected = activeChannels(roomId).find((item) => item.id === stored)?.id;
        if (selected) {
          recent.value[selectionKey] = selected;
        } else {
          clearSelection(roomId, Boolean(stored));
        }
        return result;
      })
      .catch((caught: unknown) => {
        if (controllers.get(key) === controller) {
          errors.value[key] = describeApiError(caught, "errors.channelLoad");
        }
        throw caught;
      })
      .finally(() => {
        if (controllers.get(key) === controller) {
          pending.delete(key);
          controllers.delete(key);
          loading.value[key] = false;
        }
      });
    pending.set(key, request);
    return request;
  }

  function clearSelection(roomId: string, clearStorage = true): void {
    delete recent.value[roomCacheKey(roomId, "selected-channel")];
    if (clearStorage) {
      selectionStorage.remove(roomId);
      mainTabStorage.remove(roomId);
    }
  }

  function remember(roomId: string, channelId: string): void {
    if (!activeChannels(roomId).some((item) => item.id === channelId)) {
      return;
    }
    recent.value[roomCacheKey(roomId, "selected-channel")] = channelId;
    selectionStorage.save(roomId, channelId);
  }

  function retainArchived(roomId: string, channelId: string): void {
    const key = roomCacheKey(roomId, "channels");
    const found = channel(roomId, channelId);
    if (found?.status === "archived") {
      retainLookedUp(key, [found]);
    }
  }

  function preferredChannel(roomId: string): string | undefined {
    return recent.value[roomCacheKey(roomId, "selected-channel")] ?? selectionStorage.load(roomId);
  }

  function cachedActiveChannelId(roomId: string): string | undefined {
    const preferred = preferredChannel(roomId);
    if (!preferred) {
      return undefined;
    }
    return activeChannels(roomId).find((item) => item.id === preferred)?.id;
  }

  function entryChannelId(roomId: string): string | undefined {
    const available = activeChannels(roomId);
    return (
      cachedActiveChannelId(roomId) ??
      available.find((item) => item.isDefault)?.id ??
      available[0]?.id
    );
  }

  async function create(roomId: string, request: CreateChannel): Promise<Channel> {
    const gen = storeGeneration;
    const key = roomCacheKey(roomId, "channels");
    const created = await createChannelRequest(roomId, request);
    if (gen !== storeGeneration) {
      return created;
    }
    bumpRoomVersion(key);
    byRoom.value[key] = [
      ...channels(roomId).filter((candidate) => candidate.id !== created.id),
      created,
    ];
    remember(roomId, created.id);
    return created;
  }

  async function lookup(roomId: string, channelId: string): Promise<Channel> {
    const gen = storeGeneration;
    const key = roomCacheKey(roomId, "channels");
    const version = roomVersions.get(key) ?? 0;
    const archivedVersion = archivedVersions.get(key) ?? 0;
    const found = await fetchChannel(roomId, channelId);
    if (
      gen === storeGeneration &&
      (roomVersions.get(key) ?? 0) === version &&
      (archivedVersions.get(key) ?? 0) === archivedVersion
    ) {
      retainLookedUp(key, [found]);
      byRoom.value[key] = [
        ...channels(roomId).filter((candidate) => candidate.id !== found.id),
        found,
      ];
    }
    return found;
  }

  async function update(roomId: string, channelId: string, request: UpdateChannel): Promise<void> {
    const gen = storeGeneration;
    const key = roomCacheKey(roomId, "channels");
    const updated = await updateChannel(roomId, channelId, request);
    if (gen !== storeGeneration) {
      return;
    }
    bumpRoomVersion(key);
    if (updated.status === "archived") {
      bumpArchivedVersion(key);
    }
    byRoom.value[key] = mergeChannels(channels(roomId), [updated]);
    if (key in archivedByRoom.value) {
      const existingArchived = archivedByRoom.value[key] ?? [];
      if (existingArchived.some((candidate) => candidate.id === channelId)) {
        archivedByRoom.value[key] = existingArchived.map((candidate) =>
          candidate.id === channelId ? updated : candidate,
        );
      }
    }
    if (lookedUpByRoom.value[key]?.[channelId]) {
      retainLookedUp(key, [updated]);
    }
  }

  function applyDeleted(
    roomId: string,
    channelId: string,
    wasSelected: boolean,
    wasArchived: boolean,
  ): void {
    const key = roomCacheKey(roomId, "channels");
    bumpRoomVersion(key);
    bumpArchivedVersion(key);
    dropLookedUp(key, channelId);
    byRoom.value[key] = channels(roomId).filter((candidate) => candidate.id !== channelId);
    if (wasArchived && archivedLoadedByRoom.value[key]) {
      if (key in archivedByRoom.value) {
        archivedByRoom.value[key] = (archivedByRoom.value[key] ?? []).filter(
          (candidate) => candidate.id !== channelId,
        );
      }
      if (key in archivedTotals.value) {
        archivedTotals.value[key] = Math.max(0, (archivedTotals.value[key] ?? 1) - 1);
      }
      if ((archivedTotals.value[key] ?? 0) >= ARCHIVED_CHANNEL_LIMIT) {
        void refreshArchived(roomId);
      }
    }
    if (wasSelected || preferredChannel(roomId) === channelId) {
      clearSelection(roomId);
    }
  }

  async function remove(
    roomId: string,
    channelId: string,
    options?: DeleteChannelOptions,
  ): Promise<void> {
    const gen = storeGeneration;
    const wasSelected = preferredChannel(roomId) === channelId;
    const wasArchived = channel(roomId, channelId)?.status === "archived";
    try {
      if (options === undefined) {
        await deleteChannel(roomId, channelId);
      } else {
        await deleteChannel(roomId, channelId, options);
      }
      if (gen === storeGeneration) {
        applyDeleted(roomId, channelId, wasSelected, wasArchived);
      }
    } catch (caught) {
      if (
        gen === storeGeneration &&
        caught instanceof ApiClientError &&
        caught.channelDeletionPartial?.channelId === channelId
      ) {
        applyDeleted(roomId, channelId, wasSelected, wasArchived);
      }
      throw caught;
    }
  }

  function applyArchived(roomId: string, channelId: string, updated?: Channel): void {
    const key = roomCacheKey(roomId, "channels");
    bumpRoomVersion(key);
    bumpArchivedVersion(key);
    const existing = channel(roomId, channelId);
    const wasArchived = existing?.status === "archived";
    const archivedItem =
      updated ??
      (existing
        ? { ...existing, status: "archived" as const, archivedAt: new Date().toISOString() }
        : undefined);
    if (archivedItem) {
      byRoom.value[key] = mergeChannels(channels(roomId), [archivedItem]);
      if (archivedLoadedByRoom.value[key]) {
        const existingArchived = archivedByRoom.value[key] ?? [];
        const maxVisible = Math.max(
          ARCHIVED_CHANNEL_LIMIT,
          existingArchived.length + (wasArchived ? 0 : 1),
        );
        archivedByRoom.value[key] = sortArchived([
          archivedItem,
          ...existingArchived.filter((item) => item.id !== channelId),
        ]).slice(0, maxVisible);
        if (!wasArchived && key in archivedTotals.value) {
          archivedTotals.value[key] = (archivedTotals.value[key] ?? 0) + 1;
        }
      }
    }
    if (preferredChannel(roomId) === channelId) {
      clearSelection(roomId);
    }
  }

  async function archive(
    roomId: string,
    channelId: string,
    name: string,
    options?: ArchiveChannelOptions,
  ): Promise<void> {
    const gen = storeGeneration;
    try {
      const updated =
        options === undefined
          ? await archiveChannel(roomId, channelId, name)
          : await archiveChannel(roomId, channelId, name, options);
      if (gen === storeGeneration) {
        applyArchived(roomId, channelId, updated);
      }
    } catch (caught) {
      if (
        gen === storeGeneration &&
        caught instanceof ApiClientError &&
        caught.channelArchivePartial?.channelId === channelId
      ) {
        applyArchived(roomId, channelId, caught.channelArchivePartial.channel);
      }
      throw caught;
    }
  }

  function reset(roomId?: string): void {
    if (roomId) {
      const key = roomCacheKey(roomId, "channels");
      bumpRoomVersion(key);
      bumpArchivedVersion(key);
      controllers.get(key)?.abort();
      controllers.delete(key);
      archivedControllers.get(key)?.abort();
      archivedControllers.delete(key);
      archivedMoreControllers.get(key)?.abort();
      archivedMoreControllers.delete(key);
      pending.delete(key);
      archivedPending.delete(key);
      archivedMorePending.delete(key);
      delete byRoom.value[key];
      delete archivedByRoom.value[key];
      delete archivedTotals.value[key];
      delete archivedLoadedByRoom.value[key];
      delete archivedLoadingByRoom.value[key];
      delete archivedLoadingMoreByRoom.value[key];
      delete archivedErrorsByRoom.value[key];
      delete lookedUpByRoom.value[key];
      delete loadedRooms.value[key];
      delete loading.value[key];
      delete errors.value[key];
      delete recent.value[roomCacheKey(roomId, "selected-channel")];
      return;
    }
    storeGeneration++;
    roomVersions.clear();
    archivedVersions.clear();
    controllers.forEach((controller) => controller.abort());
    controllers.clear();
    archivedControllers.forEach((controller) => controller.abort());
    archivedControllers.clear();
    archivedMoreControllers.forEach((controller) => controller.abort());
    archivedMoreControllers.clear();
    pending.clear();
    archivedPending.clear();
    archivedMorePending.clear();
    byRoom.value = {};
    archivedByRoom.value = {};
    archivedTotals.value = {};
    archivedLoadedByRoom.value = {};
    archivedLoadingByRoom.value = {};
    archivedLoadingMoreByRoom.value = {};
    archivedErrorsByRoom.value = {};
    lookedUpByRoom.value = {};
    loadedRooms.value = {};
    loading.value = {};
    errors.value = {};
    recent.value = {};
  }

  async function unarchive(roomId: string, channelId: string, name?: string): Promise<void> {
    const gen = storeGeneration;
    const key = roomCacheKey(roomId, "channels");
    const wasArchived = channel(roomId, channelId)?.status === "archived";
    const updated = await unarchiveChannel(roomId, channelId, name === undefined ? {} : { name });
    if (gen !== storeGeneration) {
      return;
    }
    bumpRoomVersion(key);
    bumpArchivedVersion(key);
    dropLookedUp(key, channelId);
    byRoom.value[key] = mergeChannels(channels(roomId), [updated]);
    if (wasArchived && archivedLoadedByRoom.value[key]) {
      if (key in archivedByRoom.value) {
        archivedByRoom.value[key] = (archivedByRoom.value[key] ?? []).filter(
          (item) => item.id !== channelId,
        );
      }
      if (key in archivedTotals.value) {
        archivedTotals.value[key] = Math.max(0, (archivedTotals.value[key] ?? 1) - 1);
      }
      if ((archivedTotals.value[key] ?? 0) >= ARCHIVED_CHANNEL_LIMIT) {
        void refreshArchived(roomId);
      }
    }
  }

  return {
    byRoom,
    archivedByRoom,
    archivedTotals,
    loadedRooms,
    loading,
    errors,
    recent,
    channels,
    activeChannels,
    archivedChannels,
    archivedTotal,
    archivedLoaded,
    archivedLoading,
    archivedLoadingMore,
    archivedHasMore,
    archivedError,
    channel,
    resolveChannelId,
    preferredChannel,
    cachedActiveChannelId,
    entryChannelId,
    isLoaded,
    load,
    loadArchived,
    refreshArchived,
    loadMoreArchived,
    searchArchived,
    clearSelection,
    remember,
    retainArchived,
    create,
    lookup,
    update,
    remove,
    archive,
    unarchive,
    reset,
  };
});
