import { computed, ref, watch } from "vue";

import { appCacheKey } from "@/services/cacheKeys";
import type { Room } from "@/services/roomApi";
import type { JSONStorage } from "@/services/storage";
import { browserStorage, readJSON, writeJSON } from "@/services/storage";

export type MobileProjectSortMode = "default" | "name-asc" | "name-desc";

export type MobileProjectSortPreference = {
  mode: MobileProjectSortMode;
  unreadFirst: boolean;
};

export const MOBILE_PROJECT_SORT_MODES: readonly MobileProjectSortMode[] = [
  "default",
  "name-asc",
  "name-desc",
];

export const DEFAULT_MOBILE_PROJECT_SORT: MobileProjectSortPreference = {
  mode: "default",
  unreadFirst: false,
};

export function isMobileProjectSortMode(value: unknown): value is MobileProjectSortMode {
  return value === "default" || value === "name-asc" || value === "name-desc";
}

export function parseMobileProjectSortPreference(raw: unknown): MobileProjectSortPreference {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) {
    return { ...DEFAULT_MOBILE_PROJECT_SORT };
  }
  const candidate = raw as { mode?: unknown; unreadFirst?: unknown };
  return {
    mode: isMobileProjectSortMode(candidate.mode) ? candidate.mode : "default",
    unreadFirst: typeof candidate.unreadFirst === "boolean" ? candidate.unreadFirst : false,
  };
}

export function isCustomMobileProjectSort(preference: MobileProjectSortPreference): boolean {
  return preference.mode !== "default" || preference.unreadFirst;
}

function createNameCollator(locale?: string): Intl.Collator {
  const normalizedLocale = locale?.trim() || "zh-CN";
  return new Intl.Collator(normalizedLocale, {
    numeric: true,
    sensitivity: "base",
  });
}

export function sortProjects<RoomItem extends Pick<Room, "id" | "name">>(
  rooms: readonly RoomItem[],
  preference: MobileProjectSortPreference,
  options: {
    locale?: string;
    hasActivity?: (roomId: string) => boolean;
  } = {},
): RoomItem[] {
  if (!rooms.length || !isCustomMobileProjectSort(preference)) {
    return [...rooms];
  }

  const collator = preference.mode === "default" ? undefined : createNameCollator(options.locale);
  const unreadCheck = preference.unreadFirst ? options.hasActivity : undefined;
  const indexed = rooms.map((room, index) => ({
    room,
    index,
    unread: unreadCheck ? Boolean(unreadCheck(room.id)) : false,
    name: room.name.trim(),
  }));

  indexed.sort((left, right) => {
    if (unreadCheck && left.unread !== right.unread) {
      return left.unread ? -1 : 1;
    }
    if (collator) {
      const comparison =
        preference.mode === "name-asc"
          ? collator.compare(left.name, right.name)
          : collator.compare(right.name, left.name);
      if (comparison !== 0) {
        return comparison;
      }
    }
    return left.index - right.index;
  });

  return indexed.map((entry) => entry.room);
}

export function useMobileProjectSort(storage?: JSONStorage | null) {
  function resolveStorage(): JSONStorage | null {
    return storage === undefined ? browserStorage() : storage;
  }

  const storageKey = computed(() => appCacheKey("mobile-projects-sort"));
  const preference = ref<MobileProjectSortPreference>({ ...DEFAULT_MOBILE_PROJECT_SORT });

  watch(
    storageKey,
    (key) => {
      const target = resolveStorage();
      const saved = target ? readJSON<unknown>(target, key, DEFAULT_MOBILE_PROJECT_SORT) : null;
      preference.value = parseMobileProjectSortPreference(saved);
    },
    { immediate: true, flush: "sync" },
  );

  function save(next: MobileProjectSortPreference): void {
    const normalized = parseMobileProjectSortPreference(next);
    preference.value = normalized;
    const target = resolveStorage();
    if (target) {
      writeJSON(target, storageKey.value, normalized);
    }
  }

  function setSortMode(mode: MobileProjectSortMode): void {
    if (preference.value.mode === mode) {
      return;
    }
    save({ ...preference.value, mode });
  }

  function setUnreadFirst(unreadFirst: boolean): void {
    if (preference.value.unreadFirst === unreadFirst) {
      return;
    }
    save({ ...preference.value, unreadFirst });
  }

  function toggleUnreadFirst(): void {
    setUnreadFirst(!preference.value.unreadFirst);
  }

  const isCustomSort = computed(() => isCustomMobileProjectSort(preference.value));

  return {
    sortPreference: preference,
    isCustomSort,
    setSortMode,
    setUnreadFirst,
    toggleUnreadFirst,
  };
}
