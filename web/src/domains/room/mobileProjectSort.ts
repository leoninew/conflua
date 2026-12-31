import { computed, ref, watch } from "vue";

import { appCacheKey } from "@/services/cacheKeys";
import type { Room } from "@/services/roomApi";
import type { JSONStorage } from "@/services/storage";
import { browserStorage, readJSON, writeJSON } from "@/services/storage";

export type MobileProjectSortMode =
  "default" | "name-asc" | "name-desc" | "created-asc" | "created-desc";

export type MobileProjectSortPreference = {
  mode: MobileProjectSortMode;
  unreadFirst: boolean;
};

export const MOBILE_PROJECT_SORT_MODES: readonly MobileProjectSortMode[] = [
  "default",
  "name-asc",
  "name-desc",
  "created-asc",
  "created-desc",
];

export const DEFAULT_MOBILE_PROJECT_SORT: MobileProjectSortPreference = {
  mode: "default",
  unreadFirst: false,
};

export function isMobileProjectSortMode(value: unknown): value is MobileProjectSortMode {
  return (
    value === "default" ||
    value === "name-asc" ||
    value === "name-desc" ||
    value === "created-asc" ||
    value === "created-desc"
  );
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

export type ProjectSortLabelKey =
  | "navigation.sortDefault"
  | "navigation.sortNameAsc"
  | "navigation.sortNameDesc"
  | "navigation.sortCreatedAsc"
  | "navigation.sortCreatedDesc";

export function projectSortModeLabelKey(mode: MobileProjectSortMode): ProjectSortLabelKey {
  if (mode === "name-asc") {
    return "navigation.sortNameAsc";
  }
  if (mode === "name-desc") {
    return "navigation.sortNameDesc";
  }
  if (mode === "created-asc") {
    return "navigation.sortCreatedAsc";
  }
  if (mode === "created-desc") {
    return "navigation.sortCreatedDesc";
  }
  return "navigation.sortDefault";
}

export function isCustomMobileProjectSort(preference: MobileProjectSortPreference): boolean {
  return preference.mode !== "default" || preference.unreadFirst;
}

const TSID_PATTERN = /^[0-7][0-9A-HJKMNP-TV-Z]{12}$/;

function createNameCollator(locale?: string): Intl.Collator {
  const normalizedLocale = locale?.trim() || "zh-CN";
  return new Intl.Collator(normalizedLocale, {
    numeric: true,
    sensitivity: "base",
  });
}

function parseCreatedAtMs(value?: string | null): number | null {
  if (!value) {
    return null;
  }
  const parsed = Date.parse(value);
  return Number.isFinite(parsed) ? parsed : null;
}

export function sortProjects<
  RoomItem extends Pick<Room, "id" | "name"> & Partial<Pick<Room, "createdAt">>,
>(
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

  const isNameSort = preference.mode === "name-asc" || preference.mode === "name-desc";
  const isCreatedSort = preference.mode === "created-asc" || preference.mode === "created-desc";
  const collator = isNameSort ? createNameCollator(options.locale) : undefined;
  const unreadCheck = preference.unreadFirst ? options.hasActivity : undefined;
  const indexed = rooms.map((room, index) => ({
    room,
    index,
    unread: unreadCheck ? Boolean(unreadCheck(room.id)) : false,
    name: room.name.trim(),
    createdAtMs: isCreatedSort ? parseCreatedAtMs(room.createdAt) : null,
  }));
  const useTsidFallback =
    isCreatedSort &&
    indexed.every((entry) => entry.createdAtMs !== null || TSID_PATTERN.test(entry.room.id));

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
    } else if (isCreatedSort) {
      const ascending = preference.mode === "created-asc";
      if (left.createdAtMs !== null && right.createdAtMs !== null) {
        if (left.createdAtMs !== right.createdAtMs) {
          return ascending
            ? left.createdAtMs - right.createdAtMs
            : right.createdAtMs - left.createdAtMs;
        }
      } else if (left.createdAtMs !== null || right.createdAtMs !== null) {
        return left.createdAtMs !== null ? -1 : 1;
      } else if (useTsidFallback && left.room.id !== right.room.id) {
        const idComparison = left.room.id < right.room.id ? -1 : 1;
        return ascending ? idComparison : -idComparison;
      } else if (!ascending) {
        return right.index - left.index;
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
