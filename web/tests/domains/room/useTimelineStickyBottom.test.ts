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

  it("computes helper edge cases safely", () => {
    expect(computeDistanceFromBottom(undefined)).toBe(0);
    expect(isTimelineAtEnd(undefined)).toBe(false);
    expect(
      computeDistanceFromBottom({ scrollTop: 900, scrollHeight: 1000, clientHeight: 200 }),
    ).toBe(0);
  });
});
