import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { effectScope, nextTick, ref } from "vue";

import { usePendingPairingAlert } from "@/domains/remote/pendingPairingAlert";
import type { PendingPairingItem } from "@/services/remoteAccessBridge";

function pairingFixture(
  requestId: string,
  expiresAtMs: number,
  deviceLabel = "iPhone Safari",
): PendingPairingItem {
  return {
    accessMode: "gate",
    requestId,
    serverDeviceId: "pc-home-01",
    deviceLabel,
    fingerprint: "fp-1234",
    confirmCode: "123456",
    receivedAt: new Date(expiresAtMs - 180_000).toISOString(),
    expiresAt: new Date(expiresAtMs).toISOString(),
  };
}

describe("usePendingPairingAlert", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date("2026-12-10T05:00:00.000Z"));
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("shows unexpired pairing requests and hides them when locally dismissed without mutating source list", async () => {
    const available = ref(true);
    const first = pairingFixture("req-1", Date.now() + 180_000, "iPhone Safari");
    const pendingPairings = ref<PendingPairingItem[]>([first]);

    const scope = effectScope();
    const alert = scope.run(() => usePendingPairingAlert(available, pendingPairings))!;
    try {
      expect(alert.visiblePairing.value?.requestId).toBe("req-1");

      alert.dismiss("req-1");
      await nextTick();

      expect(alert.visiblePairing.value).toBeUndefined();
      // Source snapshot list must remain untouched so Settings still shows the request.
      expect(pendingPairings.value).toHaveLength(1);
      expect(pendingPairings.value[0].requestId).toBe("req-1");
    } finally {
      scope.stop();
    }
  });

  it("reappears when a new non-dismissed pairing request arrives", async () => {
    const available = ref(true);
    const req1 = pairingFixture("req-1", Date.now() + 180_000, "iPhone Safari");
    const pendingPairings = ref<PendingPairingItem[]>([req1]);

    const scope = effectScope();
    const alert = scope.run(() => usePendingPairingAlert(available, pendingPairings))!;
    try {
      alert.dismiss("req-1");
      await nextTick();
      expect(alert.visiblePairing.value).toBeUndefined();

      const req2 = pairingFixture("req-2", Date.now() + 180_000, "iPad Chrome");
      pendingPairings.value = [req1, req2];
      await nextTick();

      expect(alert.visiblePairing.value?.requestId).toBe("req-2");
      expect(alert.visiblePairing.value?.deviceLabel).toBe("iPad Chrome");
    } finally {
      scope.stop();
    }
  });

  it("automatically hides once expiresAt is reached and skips already-expired items", async () => {
    const available = ref(true);
    const expired = pairingFixture("req-expired", Date.now() - 1000, "Old Phone");
    const active = pairingFixture("req-active", Date.now() + 180_000, "Pixel Chrome");
    const pendingPairings = ref<PendingPairingItem[]>([expired, active]);

    const scope = effectScope();
    const alert = scope.run(() => usePendingPairingAlert(available, pendingPairings))!;
    try {
      expect(alert.visiblePairing.value?.requestId).toBe("req-active");

      await vi.advanceTimersByTimeAsync(179_999);
      expect(alert.visiblePairing.value?.requestId).toBe("req-active");

      await vi.advanceTimersByTimeAsync(1);
      expect(alert.visiblePairing.value).toBeUndefined();

      // A subsequent fresh request becomes visible again.
      pendingPairings.value = [
        active,
        pairingFixture("req-fresh", Date.now() + 120_000, "Mac Safari"),
      ];
      await nextTick();
      expect(alert.visiblePairing.value?.requestId).toBe("req-fresh");
    } finally {
      scope.stop();
    }
  });

  it("stays hidden when bridge is unavailable", () => {
    const available = ref(false);
    const pendingPairings = ref<PendingPairingItem[]>([
      pairingFixture("req-1", Date.now() + 180_000),
    ]);

    const scope = effectScope();
    const alert = scope.run(() => usePendingPairingAlert(available, pendingPairings))!;
    try {
      expect(alert.visiblePairing.value).toBeUndefined();
    } finally {
      scope.stop();
    }
  });
});
