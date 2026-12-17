import { afterEach, describe, expect, it, vi } from "vitest";
import { ref } from "vue";

import { usePullToRefresh } from "@/composables/usePullToRefresh";

function makeTouchEvent(touches: Array<{ clientX: number; clientY: number }>, cancelable = true) {
  const preventDefault = vi.fn();
  return {
    touches,
    cancelable,
    preventDefault,
  } as unknown as TouchEvent & { preventDefault: ReturnType<typeof vi.fn> };
}

describe("usePullToRefresh", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("applies damping, clamps at maxPull, and triggers onRefresh when released past threshold", async () => {
    const enabled = ref(true);
    const refreshing = ref(false);
    const canPull = ref(true);
    const onRefresh = vi.fn();

    const pull = usePullToRefresh({
      enabled: () => enabled.value,
      refreshing: () => refreshing.value,
      canPull: () => canPull.value,
      onRefresh,
    });

    expect(pull.phase.value).toBe("idle");
    expect(pull.pullDistance.value).toBe(0);

    pull.onTouchStart(makeTouchEvent([{ clientX: 50, clientY: 100 }]));
    const moveBelow = makeTouchEvent([{ clientX: 54, clientY: 180 }]); // dy = 80 -> 36px (< 64)
    pull.onTouchMove(moveBelow);
    expect(pull.pullDistance.value).toBe(36);
    expect(pull.phase.value).toBe("pulling");
    expect(moveBelow.preventDefault).toHaveBeenCalledTimes(1);

    // Release below threshold -> resets without calling onRefresh
    pull.onTouchEnd();
    expect(onRefresh).not.toHaveBeenCalled();
    expect(pull.phase.value).toBe("idle");
    expect(pull.pullDistance.value).toBe(0);

    // Pull past threshold (dy = 260 -> clamped to 104 >= 64)
    pull.onTouchStart(makeTouchEvent([{ clientX: 50, clientY: 100 }]));
    pull.onTouchMove(makeTouchEvent([{ clientX: 52, clientY: 360 }]));
    expect(pull.pullDistance.value).toBe(104);
    expect(pull.phase.value).toBe("ready");

    pull.onTouchEnd();
    expect(onRefresh).toHaveBeenCalledTimes(1);
    expect(pull.pullDistance.value).toBe(0);

    refreshing.value = true;
    expect(pull.phase.value).toBe("refreshing");
  });

  it("ignores gestures when scrolled down, horizontal swipe, open dialog, disabled, or cancelled", () => {
    const enabled = ref(true);
    const refreshing = ref(false);
    const canPull = ref(false);
    const onRefresh = vi.fn();

    const pull = usePullToRefresh({
      enabled: () => enabled.value,
      refreshing: () => refreshing.value,
      canPull: () => canPull.value,
      onRefresh,
    });

    // Not at top (canPull === false)
    pull.onTouchStart(makeTouchEvent([{ clientX: 50, clientY: 100 }]));
    pull.onTouchMove(makeTouchEvent([{ clientX: 50, clientY: 280 }]));
    expect(pull.pullDistance.value).toBe(0);
    pull.onTouchEnd();
    expect(onRefresh).not.toHaveBeenCalled();

    // Open dialog present
    canPull.value = true;
    vi.stubGlobal("document", {
      querySelector: () => ({ role: "dialog" }),
    });
    pull.onTouchStart(makeTouchEvent([{ clientX: 50, clientY: 100 }]));
    pull.onTouchMove(makeTouchEvent([{ clientX: 50, clientY: 280 }]));
    expect(pull.pullDistance.value).toBe(0);
    pull.onTouchEnd();
    expect(onRefresh).not.toHaveBeenCalled();

    // Horizontal swipe gets locked out
    vi.stubGlobal("document", {
      querySelector: () => null,
    });
    pull.onTouchStart(makeTouchEvent([{ clientX: 50, clientY: 100 }]));
    pull.onTouchMove(makeTouchEvent([{ clientX: 90, clientY: 130 }])); // dy=30 <= |dx|*1.5 (60)
    pull.onTouchMove(makeTouchEvent([{ clientX: 90, clientY: 300 }]));
    expect(pull.pullDistance.value).toBe(0);
    pull.onTouchEnd();
    expect(onRefresh).not.toHaveBeenCalled();

    // Touch cancel resets pullDistance without triggering refresh
    pull.onTouchStart(makeTouchEvent([{ clientX: 50, clientY: 100 }]));
    pull.onTouchMove(makeTouchEvent([{ clientX: 50, clientY: 280 }]));
    expect(pull.phase.value).toBe("ready");
    pull.onTouchCancel();
    expect(pull.phase.value).toBe("idle");
    expect(pull.pullDistance.value).toBe(0);
    expect(onRefresh).not.toHaveBeenCalled();
  });
});
