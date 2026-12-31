import { afterEach, describe, expect, it, vi } from "vitest";

import {
  computeDistanceFromBottom,
  isTimelineAtEnd,
  useTimelineStickyBottom,
  type StickyTimelineElement,
} from "@/domains/room/useTimelineStickyBottom";

describe("useTimelineStickyBottom", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("tracks reactive pinned state, distanceFromBottom, and isScrolledAway threshold", () => {
    const element: StickyTimelineElement = {
      scrollTop: 500,
      scrollHeight: 1000,
      clientHeight: 500,
    };
    const scrollToEnd = vi.fn(() => {
      element.scrollTop = element.scrollHeight - element.clientHeight;
    });
    const sticky = useTimelineStickyBottom(() => element, scrollToEnd);

    expect(sticky.isPinned()).toBe(true);
    expect(sticky.pinned.value).toBe(true);
    expect(sticky.distanceFromBottom.value).toBe(0);
    expect(sticky.isScrolledAway()).toBe(false);

    // Scroll up 80px -> not pinned, but <= 120px default threshold
    element.scrollTop = 420;
    sticky.syncPinned();
    expect(sticky.isPinned()).toBe(false);
    expect(sticky.pinned.value).toBe(false);
    expect(sticky.distanceFromBottom.value).toBe(80);
    expect(sticky.isScrolledAway()).toBe(false);
    expect(sticky.isScrolledAway(60)).toBe(true);

    // Scroll up 150px -> exceeds 120px threshold
    element.scrollTop = 350;
    sticky.syncPinned();
    expect(sticky.distanceFromBottom.value).toBe(150);
    expect(sticky.isScrolledAway()).toBe(true);

    // Back within 2px tolerance -> pinned again
    element.scrollTop = 499;
    sticky.syncPinned();
    expect(sticky.isPinned()).toBe(true);
    expect(sticky.pinned.value).toBe(true);
    expect(sticky.distanceFromBottom.value).toBe(1);
    expect(sticky.isScrolledAway()).toBe(false);
  });

  it("keeps pinned timeline anchored on height shrink and updates distance on grow", () => {
    const element: StickyTimelineElement = {
      scrollTop: 600,
      scrollHeight: 1000,
      clientHeight: 400,
    };
    const scrollToEnd = vi.fn(() => {
      element.scrollTop = element.scrollHeight - element.clientHeight;
    });
    const sticky = useTimelineStickyBottom(() => element, scrollToEnd);
    sticky.syncPinned();
    expect(sticky.pinned.value).toBe(true);

    // Keyboard / composer expands and shrinks timeline height
    element.clientHeight = 250;
    sticky.handleResize(250);
    expect(scrollToEnd).toHaveBeenCalledTimes(1);
    expect(sticky.pinned.value).toBe(true);
    expect(sticky.distanceFromBottom.value).toBe(0);

    // Unpin and scroll up, then grow back to bottom
    element.scrollTop = 500;
    sticky.syncPinned();
    expect(sticky.pinned.value).toBe(false);
    expect(sticky.distanceFromBottom.value).toBe(250);

    element.clientHeight = 500;
    sticky.handleResize(500);
    expect(sticky.pinned.value).toBe(true);
    expect(sticky.distanceFromBottom.value).toBe(0);
  });

  it("supports markPinned, observe, and disconnect", () => {
    const element: StickyTimelineElement = {
      scrollTop: 200,
      scrollHeight: 1000,
      clientHeight: 400,
    };
    const observeSpy = vi.fn();
    const disconnectSpy = vi.fn();
    let resizeCallback: (() => void) | undefined;
    class FakeResizeObserver {
      constructor(cb: () => void) {
        resizeCallback = cb;
      }
      observe = observeSpy;
      disconnect = disconnectSpy;
    }
    vi.stubGlobal("ResizeObserver", FakeResizeObserver);

    const sticky = useTimelineStickyBottom(() => element, vi.fn());
    sticky.observe();
    expect(observeSpy).toHaveBeenCalledTimes(1);
    expect(sticky.pinned.value).toBe(false);
    expect(sticky.distanceFromBottom.value).toBe(400);
    expect(sticky.isScrolledAway()).toBe(true);

    sticky.markPinned(true);
    expect(sticky.pinned.value).toBe(true);
    expect(sticky.distanceFromBottom.value).toBe(0);

    sticky.markPinned(false);
    expect(sticky.pinned.value).toBe(false);
    expect(sticky.distanceFromBottom.value).toBe(400);

    element.scrollTop = 600;
    resizeCallback?.();
    expect(sticky.pinned.value).toBe(true);
    expect(sticky.distanceFromBottom.value).toBe(0);

    sticky.disconnect();
    expect(disconnectSpy).toHaveBeenCalledTimes(1);
  });

  it("keeps pinned timeline stuck to bottom when content grows asynchronously (e.g. image load) without looping", () => {
    const element: StickyTimelineElement = {
      scrollTop: 500,
      scrollHeight: 1000,
      clientHeight: 500,
    };
    const contentElement = { id: "timeline-content" };
    const scrollToEnd = vi.fn(() => {
      element.scrollTop = element.scrollHeight - element.clientHeight;
    });
    const observedTargets: unknown[] = [];
    const callbacks = new Map<unknown, () => void>();
    const disconnectSpies: Array<ReturnType<typeof vi.fn>> = [];

    class FakeResizeObserver {
      private readonly disconnectSpy = vi.fn();
      constructor(private readonly cb: () => void) {
        disconnectSpies.push(this.disconnectSpy);
      }
      observe(target: unknown) {
        observedTargets.push(target);
        callbacks.set(target, this.cb);
      }
      disconnect = () => {
        this.disconnectSpy();
      };
    }
    vi.stubGlobal("ResizeObserver", FakeResizeObserver);

    const contentState: { current?: typeof contentElement } = {};
    const sticky = useTimelineStickyBottom(
      () => element,
      scrollToEnd,
      () => contentState.current,
    );
    sticky.observe();
    expect(sticky.pinned.value).toBe(true);
    expect(sticky.distanceFromBottom.value).toBe(0);
    expect(observedTargets).toEqual([element]);

    // Mount content wrapper after messages render
    contentState.current = contentElement;
    sticky.syncContentObserver();
    expect(observedTargets).toEqual([element, contentElement]);

    // Simulate lazy image decoding and growing scrollHeight by 220px
    element.scrollHeight = 1220;
    callbacks.get(contentElement)?.();
    expect(scrollToEnd).toHaveBeenCalledTimes(1);
    expect(element.scrollTop).toBe(720);
    expect(sticky.pinned.value).toBe(true);
    expect(sticky.distanceFromBottom.value).toBe(0);
    expect(sticky.isScrolledAway()).toBe(false);

    // Repeating content observer or image load when already at bottom is a no-op (no loop)
    callbacks.get(contentElement)?.();
    sticky.handleContentResize();
    expect(scrollToEnd).toHaveBeenCalledTimes(1);

    // Another image grows scrollHeight while a racing scroll event fires before ResizeObserver
    element.scrollHeight = 1460;
    sticky.syncPinned();
    expect(scrollToEnd).toHaveBeenCalledTimes(2);
    expect(element.scrollTop).toBe(960);
    expect(sticky.pinned.value).toBe(true);
    expect(sticky.distanceFromBottom.value).toBe(0);

    // When user scrolls up to read history, subsequent image growth must NOT hijack scroll position
    element.scrollTop = 300;
    sticky.syncPinned();
    expect(sticky.pinned.value).toBe(false);
    expect(sticky.distanceFromBottom.value).toBe(660);

    element.scrollHeight = 1660;
    callbacks.get(contentElement)?.();
    expect(scrollToEnd).toHaveBeenCalledTimes(2);
    expect(element.scrollTop).toBe(300);
    expect(sticky.pinned.value).toBe(false);
    expect(sticky.distanceFromBottom.value).toBe(860);

    sticky.disconnect();
    expect(disconnectSpies.every((spy) => spy.mock.calls.length >= 1)).toBe(true);
  });

  it("prevents re-entrant loops if scrollToEnd synchronously triggers resize or scroll callbacks", () => {
    const element: StickyTimelineElement = {
      scrollTop: 500,
      scrollHeight: 1000,
      clientHeight: 500,
    };
    const scrollToEnd = vi.fn(() => {
      element.scrollTop = element.scrollHeight - element.clientHeight;
      sticky.syncPinned();
      sticky.handleContentResize();
    });
    const sticky = useTimelineStickyBottom(() => element, scrollToEnd);
    sticky.markPinned(true);

    element.scrollHeight = 1240;
    sticky.handleContentResize();
    expect(scrollToEnd).toHaveBeenCalledTimes(1);
    expect(sticky.pinned.value).toBe(true);
    expect(sticky.distanceFromBottom.value).toBe(0);
  });

  it("computes helper edge cases safely", () => {
    expect(computeDistanceFromBottom(undefined)).toBe(0);
    expect(isTimelineAtEnd(undefined)).toBe(false);
    expect(
      computeDistanceFromBottom({ scrollTop: 900, scrollHeight: 1000, clientHeight: 200 }),
    ).toBe(0);
  });

  it("only flips scrolledAway reactive ref across the 120px threshold and coalesces scroll events via rAF", () => {
    const element: StickyTimelineElement = {
      scrollTop: 1000,
      scrollHeight: 1500,
      clientHeight: 500,
    };
    const scheduled: Array<() => void> = [];
    const cancelSpy = vi.fn();
    vi.stubGlobal(
      "requestAnimationFrame",
      vi.fn((cb: () => void) => {
        scheduled.push(cb);
        return scheduled.length;
      }),
    );
    vi.stubGlobal("cancelAnimationFrame", cancelSpy);

    const sticky = useTimelineStickyBottom(() => element, vi.fn());
    expect(sticky.scrolledAway.value).toBe(false);

    // Multiple scroll events in the same frame coalesce to one rAF callback
    element.scrollTop = 950; // 50px away
    sticky.scheduleSyncPinned();
    element.scrollTop = 900; // 100px away
    sticky.scheduleSyncPinned();
    expect(scheduled).toHaveLength(1);

    scheduled.shift()!();
    expect(sticky.scrolledAway.value).toBe(false);
    expect(sticky.distanceFromBottom.value).toBe(100);

    // Crosses > 120px threshold -> scrolledAway flips to true
    element.scrollTop = 850; // 150px away
    sticky.scheduleSyncPinned();
    scheduled.shift()!();
    expect(sticky.scrolledAway.value).toBe(true);

    // Disconnect cancels pending rAF frame cleanly
    element.scrollTop = 700;
    sticky.scheduleSyncPinned();
    sticky.disconnect();
    expect(cancelSpy).toHaveBeenCalledTimes(1);
  });
});
