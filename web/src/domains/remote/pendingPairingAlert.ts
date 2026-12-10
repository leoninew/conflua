import { computed, onScopeDispose, ref, watch, type Ref } from "vue";

import type { PendingPairingItem } from "@/services/remoteAccessBridge";

/**
 * Tracks locally dismissed and unexpired pending pairing notices for the top alert banner
 * without mutating or rejecting pending pairing requests in Settings.
 */
export function usePendingPairingAlert(
  available: Readonly<Ref<boolean>>,
  pendingPairings: Readonly<Ref<readonly PendingPairingItem[] | undefined>>,
) {
  const dismissedIds = ref<Set<string>>(new Set());
  const now = ref(Date.now());
  let expiryTimer: ReturnType<typeof setTimeout> | undefined;

  function clearExpiryTimer(): void {
    if (expiryTimer !== undefined) {
      clearTimeout(expiryTimer);
      expiryTimer = undefined;
    }
  }

  function scheduleExpiryCheck(expiresAtMs: number): void {
    clearExpiryTimer();
    const delay = Math.max(0, expiresAtMs - Date.now());
    expiryTimer = setTimeout(() => {
      expiryTimer = undefined;
      now.value = Date.now();
      if (now.value < expiresAtMs) {
        scheduleExpiryCheck(expiresAtMs);
      }
    }, delay);
  }

  const visiblePairing = computed<PendingPairingItem | undefined>(() => {
    if (!available.value) {
      return undefined;
    }
    const items = pendingPairings.value;
    if (!items?.length) {
      return undefined;
    }
    const currentNow = now.value;
    return items.find((item) => {
      if (dismissedIds.value.has(item.requestId)) {
        return false;
      }
      const expiresAtMs = Date.parse(item.expiresAt);
      return Number.isFinite(expiresAtMs) && expiresAtMs > currentNow;
    });
  });

  watch(
    [available, pendingPairings],
    ([isAvailable, items]) => {
      now.value = Date.now();
      if (!isAvailable || !items?.length) {
        if (dismissedIds.value.size) {
          dismissedIds.value = new Set();
        }
        clearExpiryTimer();
        return;
      }
      const activeIds = new Set(items.map((item) => item.requestId));
      const pruned = new Set([...dismissedIds.value].filter((id) => activeIds.has(id)));
      if (pruned.size !== dismissedIds.value.size) {
        dismissedIds.value = pruned;
      }
    },
    { immediate: true },
  );

  watch(
    visiblePairing,
    (item) => {
      if (!item) {
        clearExpiryTimer();
        return;
      }
      const expiresAtMs = Date.parse(item.expiresAt);
      if (Number.isFinite(expiresAtMs)) {
        scheduleExpiryCheck(expiresAtMs);
      } else {
        clearExpiryTimer();
      }
    },
    { immediate: true },
  );

  onScopeDispose(() => {
    clearExpiryTimer();
  });

  function dismiss(requestId: string): void {
    if (dismissedIds.value.has(requestId)) {
      return;
    }
    const next = new Set(dismissedIds.value);
    next.add(requestId);
    dismissedIds.value = next;
  }

  return {
    visiblePairing,
    dismiss,
  };
}
