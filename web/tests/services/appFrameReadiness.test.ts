import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  isWorkspaceFrameMounted,
  markWorkspaceFrameMounted,
  notifyAppFrameReadinessChanged,
  resetAppFrameReadinessForTest,
  scheduleInitialAppFrameReady,
} from "@/services/appFrameReadiness";

function flushMicrotasks(): Promise<void> {
  return Promise.resolve().then(() => Promise.resolve());
}

describe("appFrameReadiness", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    resetAppFrameReadinessForTest();
  });

  afterEach(() => {
    resetAppFrameReadinessForTest();
    vi.useRealTimers();
  });

  it("fires after router ready, nextTick, and double requestAnimationFrame for non-workspace routes", async () => {
    const frames: FrameRequestCallback[] = [];
    const onReady = vi.fn();
    let resolveRouter!: () => void;

    scheduleInitialAppFrameReady({
      isRouterReady: () =>
        new Promise<void>((resolve) => {
          resolveRouter = resolve;
        }),
      needsWorkspaceFrame: () => false,
      waitNextTick: () => Promise.resolve(),
      onReady,
      requestFrame: (cb) => {
        frames.push(cb);
        return frames.length;
      },
      cancelFrame: vi.fn(),
    });

    expect(onReady).not.toHaveBeenCalled();

    resolveRouter();
    await flushMicrotasks();
    await flushMicrotasks();

    expect(frames).toHaveLength(1);
    expect(onReady).not.toHaveBeenCalled();

    frames.shift()?.(16);
    expect(frames).toHaveLength(1);
    expect(onReady).not.toHaveBeenCalled();

    frames.shift()?.(32);
    await flushMicrotasks();
    expect(onReady).toHaveBeenCalledTimes(1);

    vi.advanceTimersByTime(5000);
    expect(onReady).toHaveBeenCalledTimes(1);
  });

  it("waits for workspace frame mount before scheduling double rAF on workspace routes", async () => {
    const frames: FrameRequestCallback[] = [];
    const onReady = vi.fn();

    scheduleInitialAppFrameReady({
      isRouterReady: () => Promise.resolve(),
      needsWorkspaceFrame: () => true,
      waitNextTick: () => Promise.resolve(),
      onReady,
      requestFrame: (cb) => {
        frames.push(cb);
        return frames.length;
      },
      cancelFrame: vi.fn(),
    });

    await flushMicrotasks();
    await flushMicrotasks();

    expect(isWorkspaceFrameMounted()).toBe(false);
    expect(frames).toHaveLength(0);
    expect(onReady).not.toHaveBeenCalled();

    markWorkspaceFrameMounted();
    await flushMicrotasks();
    await flushMicrotasks();

    expect(frames).toHaveLength(1);
    frames.shift()?.(16);
    frames.shift()?.(32);
    await flushMicrotasks();
    expect(onReady).toHaveBeenCalledTimes(1);
  });

  it("proceeds immediately when workspace condition becomes false before RoomPage mounts", async () => {
    const onReady = vi.fn();
    let needsWorkspace = true;

    scheduleInitialAppFrameReady({
      isRouterReady: () => Promise.resolve(),
      needsWorkspaceFrame: () => needsWorkspace,
      waitNextTick: () => Promise.resolve(),
      onReady,
      requestFrame: (cb) => {
        cb(16);
        return 1;
      },
      cancelFrame: vi.fn(),
    });

    await flushMicrotasks();
    expect(onReady).not.toHaveBeenCalled();

    needsWorkspace = false;
    notifyAppFrameReadinessChanged();
    await flushMicrotasks();
    await flushMicrotasks();

    expect(onReady).toHaveBeenCalledTimes(1);
  });

  it("degrades safely when requestAnimationFrame is unavailable", async () => {
    const originalRaf = globalThis.requestAnimationFrame;
    // @ts-expect-error testing missing RAF environment
    globalThis.requestAnimationFrame = undefined;
    try {
      const onReady = vi.fn();
      scheduleInitialAppFrameReady({
        isRouterReady: () => Promise.resolve(),
        needsWorkspaceFrame: () => false,
        waitNextTick: () => Promise.resolve(),
        onReady,
      });

      await flushMicrotasks();
      await flushMicrotasks();
      expect(onReady).toHaveBeenCalledTimes(1);
    } finally {
      globalThis.requestAnimationFrame = originalRaf;
    }
  });

  it("fires once on safety timeout when mount stalls and respects cancel()", async () => {
    const onTimeoutReady = vi.fn();
    scheduleInitialAppFrameReady({
      isRouterReady: () => new Promise(() => undefined),
      needsWorkspaceFrame: () => true,
      onReady: onTimeoutReady,
      timeoutMs: 3000,
    });

    vi.advanceTimersByTime(2999);
    expect(onTimeoutReady).not.toHaveBeenCalled();
    vi.advanceTimersByTime(1);
    expect(onTimeoutReady).toHaveBeenCalledTimes(1);
    vi.advanceTimersByTime(5000);
    expect(onTimeoutReady).toHaveBeenCalledTimes(1);

    const onCancelledReady = vi.fn();
    const cancel = scheduleInitialAppFrameReady({
      isRouterReady: () => new Promise(() => undefined),
      needsWorkspaceFrame: () => true,
      onReady: onCancelledReady,
      timeoutMs: 3000,
    });
    cancel();
    vi.advanceTimersByTime(5000);
    expect(onCancelledReady).not.toHaveBeenCalled();
  });
});
