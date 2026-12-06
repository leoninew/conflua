import { afterEach, describe, expect, it, vi } from "vitest";

import {
  useTimelineStickyBottom,
  type StickyTimelineElement,
} from "@/domains/room/useTimelineStickyBottom";

class FakeResizeObserver {
  static instances: FakeResizeObserver[] = [];
  observed: unknown[] = [];
  disconnected = false;

  constructor(readonly callback: ResizeObserverCallback) {
    FakeResizeObserver.instances.push(this);
  }

  observe(target: Element): void {
    this.observed.push(target);
  }

  unobserve(): void {}

  disconnect(): void {
    this.disconnected = true;
  }

  trigger(): void {
    this.callback([], this as unknown as ResizeObserver);
  }
}

describe("MessageTimeline sticky-bottom ResizeObserver behavior", () => {
  afterEach(() => {
    FakeResizeObserver.instances = [];
    vi.unstubAllGlobals();
  });

  it("scrolls to end when height shrinks while pinned, and preserves scroll when scrolled up", () => {
    vi.stubGlobal("ResizeObserver", FakeResizeObserver);
    const element: StickyTimelineElement = {
      scrollTop: 400,
      scrollHeight: 1000,
      clientHeight: 600,
    };
    const scrollToEnd = vi.fn(() => {
      element.scrollTop = element.scrollHeight;
    });

    const sticky = useTimelineStickyBottom(() => element, scrollToEnd);
    sticky.observe();
    expect(FakeResizeObserver.instances).toHaveLength(1);
    expect(sticky.isPinned()).toBe(true);

    // Soft keyboard opens -> container height shrinks from 600 to 300 while still scrolled at old offset
    element.clientHeight = 300;
    FakeResizeObserver.instances[0].trigger();
    expect(scrollToEnd).toHaveBeenCalledTimes(1);
    expect(element.scrollTop).toBe(1000);
    expect(sticky.isPinned()).toBe(true);

    // Tab hidden (height = 0) should be ignored without losing pinned state
    element.clientHeight = 0;
    FakeResizeObserver.instances[0].trigger();
    expect(scrollToEnd).toHaveBeenCalledTimes(1);
    expect(sticky.isPinned()).toBe(true);

    // Tab restored (height returns to 300) and user scrolls up manually
    element.clientHeight = 300;
    FakeResizeObserver.instances[0].trigger();
    element.scrollTop = 100;
    sticky.syncPinned();
    expect(sticky.isPinned()).toBe(false);

    // Shrinking again while user is reading history must NOT jump to bottom
    element.clientHeight = 200;
    FakeResizeObserver.instances[0].trigger();
    expect(scrollToEnd).toHaveBeenCalledTimes(1);

    sticky.disconnect();
    expect(FakeResizeObserver.instances[0].disconnected).toBe(true);
  });

  it("degrades safely when ResizeObserver is unavailable", () => {
    vi.stubGlobal("ResizeObserver", undefined);
    const element: StickyTimelineElement = {
      scrollTop: 400,
      scrollHeight: 1000,
      clientHeight: 600,
    };
    const scrollToEnd = vi.fn();

    const sticky = useTimelineStickyBottom(() => element, scrollToEnd);
    expect(() => sticky.observe()).not.toThrow();
    expect(() => sticky.disconnect()).not.toThrow();
  });
});
