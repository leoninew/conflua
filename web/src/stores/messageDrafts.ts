import { ref, watch } from "vue";

import type { ComposerDraft } from "@/domains/room/composerMemberMention";
import { channelResourceKey, deviceCachePrefix, roomCacheKey } from "@/services/cacheKeys";
import type { JSONStorage } from "@/services/storage";

type ScannableStorage = Pick<Storage, "getItem" | "key" | "length">;

const draftScopes = ref<Set<string>>(new Set());

function defaultSessionStorage(): Storage | null {
  if (typeof window === "undefined") {
    return null;
  }
  return window.sessionStorage ?? null;
}

/** Return true only when the draft has unsent text or an active reply target (saved recipients alone do not count). */
export function hasUnsentDraftContent(draft: ComposerDraft | undefined): boolean {
  if (!draft) {
    return false;
  }
  return draft.content.trim().length > 0 || Boolean(draft.replyToMessageId);
}

function parseDraftScopeForPrefix(storageKey: string, prefix: string): string | undefined {
  const roomHead = `${prefix}room:`;
  if (!storageKey.startsWith(roomHead) || !storageKey.endsWith(":draft")) {
    return undefined;
  }
  const rest = storageKey.slice(roomHead.length, -":draft".length);
  const channelMarker = ":channel:";
  const markerIndex = rest.indexOf(channelMarker);
  if (markerIndex <= 0) {
    return undefined;
  }
  const roomSegment = rest.slice(0, markerIndex);
  const channelSegment = rest.slice(markerIndex + channelMarker.length);
  if (
    !roomSegment ||
    !channelSegment ||
    roomSegment.includes(":") ||
    channelSegment.includes(":")
  ) {
    return undefined;
  }
  return storageKey.slice(0, -":draft".length);
}

function updateDraftPresence(scope: string, present: boolean): void {
  const has = draftScopes.value.has(scope);
  if (has === present) {
    return;
  }
  const next = new Set(draftScopes.value);
  if (present) {
    next.add(scope);
  } else {
    next.delete(scope);
  }
  draftScopes.value = next;
}

/** Scan session storage for unsent drafts scoped to the currently active `deviceCachePrefix()`. */
export function syncDraftPresenceFromStorage(
  storage: ScannableStorage | null = defaultSessionStorage(),
): void {
  if (!storage || typeof storage.length !== "number" || typeof storage.key !== "function") {
    draftScopes.value = new Set();
    return;
  }
  const prefix = deviceCachePrefix();
  const next = new Set<string>();
  for (let index = 0; index < storage.length; index += 1) {
    const key = storage.key(index);
    if (!key) {
      continue;
    }
    const scope = parseDraftScopeForPrefix(key, prefix);
    if (!scope) {
      continue;
    }
    const raw = storage.getItem(key);
    if (!raw) {
      continue;
    }
    try {
      const parsed = JSON.parse(raw) as ComposerDraft | undefined;
      if (hasUnsentDraftContent(parsed)) {
        next.add(scope);
      }
    } catch {
      continue;
    }
  }
  draftScopes.value = next;
}

/** Check whether a channel in the active device scope currently has an unsent draft. */
export function hasChannelDraft(roomId: string, channelId: string): boolean {
  return draftScopes.value.has(`${roomCacheKey(roomId)}:channel:${encodeURIComponent(channelId)}`);
}

/** Check whether any channel inside a room in the active device scope has an unsent draft. */
export function hasRoomDraft(roomId: string): boolean {
  const prefix = `${roomCacheKey(roomId)}:channel:`;
  for (const scope of draftScopes.value) {
    if (scope.startsWith(prefix)) {
      return true;
    }
  }
  return false;
}

export function resetDraftPresenceForTest(): void {
  draftScopes.value = new Set();
}

watch(
  () => deviceCachePrefix(),
  () => {
    syncDraftPresenceFromStorage();
  },
  { immediate: true },
);

export function createMessageDraftStorage(storage: JSONStorage = window.sessionStorage) {
  return {
    load(scope: string): ComposerDraft | undefined {
      const saved = storage.getItem(channelResourceKey(scope, "draft"));
      return saved ? (JSON.parse(saved) as ComposerDraft) : undefined;
    },
    save(scope: string, draft: ComposerDraft): void {
      storage.setItem(channelResourceKey(scope, "draft"), JSON.stringify(draft));
      updateDraftPresence(scope, hasUnsentDraftContent(draft));
    },
    remove(scope: string): void {
      storage.removeItem(channelResourceKey(scope, "draft"));
      updateDraftPresence(scope, false);
    },
  };
}
