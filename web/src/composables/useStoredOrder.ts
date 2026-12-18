import { computed, ref, watch } from "vue";

import { browserStorage, readJSON, writeJSON } from "@/services/storage";

export function applyItemOrder<Item extends { id: string }>(
  items: readonly Item[],
  savedIds: readonly string[],
): Item[] {
  if (!savedIds.length) {
    return [...items];
  }
  const positions = new Map<string, number>();
  for (const id of savedIds) {
    if (!positions.has(id)) {
      positions.set(id, positions.size);
    }
  }
  return items.toSorted(
    (left, right) =>
      (positions.get(left.id) ?? positions.size) - (positions.get(right.id) ?? positions.size),
  );
}

export function useOrderedItems<Item extends { id: string }>(
  savedIds: () => readonly string[],
  setSavedIds: (ids: string[]) => void,
  items: () => readonly Item[],
) {
  const orderedItems = computed({
    get: () => applyItemOrder(items(), savedIds()),
    set: (value: Item[]) => {
      setSavedIds(value.map((item) => item.id));
    },
  });

  function moveItem(itemId: string, offset: number): void {
    const reordered = [...orderedItems.value];
    const index = reordered.findIndex((item) => item.id === itemId);
    const target = index + offset;
    if (index < 0 || target < 0 || target >= reordered.length) {
      return;
    }
    const [item] = reordered.splice(index, 1);
    reordered.splice(target, 0, item);
    orderedItems.value = reordered;
  }

  return { orderedItems, moveItem };
}

export function useStoredOrder<Item extends { id: string }>(
  key: () => string,
  items: () => Item[],
) {
  const storageKey = computed(key);
  const savedIds = ref<string[]>([]);

  watch(
    storageKey,
    (key) => {
      const storage = browserStorage();
      const saved = storage ? readJSON<unknown>(storage, key, []) : [];
      savedIds.value =
        Array.isArray(saved) && saved.every((id) => typeof id === "string") ? saved : [];
    },
    { immediate: true, flush: "sync" },
  );

  return useOrderedItems(
    () => savedIds.value,
    (ids) => {
      savedIds.value = ids;
      const storage = browserStorage();
      if (storage) {
        writeJSON(storage, storageKey.value, savedIds.value);
      }
    },
    items,
  );
}
