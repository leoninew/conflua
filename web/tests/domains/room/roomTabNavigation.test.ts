import { describe, expect, it, vi } from "vitest";

import {
  applyHorizontalTabWheel,
  scrollActiveRoomTabIntoView,
} from "@/domains/room/roomTabNavigation";

describe("roomTabNavigation", () => {
  it("converts vertical mouse wheel delta to horizontal scroll only when overflowing", () => {
    const preventDefault = vi.fn();
    const container = { scrollWidth: 640, clientWidth: 320, scrollLeft: 40 };

    expect(applyHorizontalTabWheel(container, { deltaX: 0, deltaY: 60, preventDefault })).toBe(
      true,
    );
    expect(preventDefault).toHaveBeenCalledOnce();
    expect(container.scrollLeft).toBe(100);

    // Horizontal trackpad gestures should not be hijacked
    preventDefault.mockClear();
    expect(applyHorizontalTabWheel(container, { deltaX: 80, deltaY: 12, preventDefault })).toBe(
      false,
    );
    expect(preventDefault).not.toHaveBeenCalled();
    expect(container.scrollLeft).toBe(100);

    // Non-overflowing strip ignores wheel conversion
    const nonOverflowing = { scrollWidth: 300, clientWidth: 320, scrollLeft: 0 };
    expect(applyHorizontalTabWheel(nonOverflowing, { deltaX: 0, deltaY: 40, preventDefault })).toBe(
      false,
    );
    expect(preventDefault).not.toHaveBeenCalled();
  });

  it("scrolls the active room tab element into nearest view", () => {
    const scrollIntoView = vi.fn();
    const querySelector = vi.fn(() => ({ scrollIntoView }) as unknown as HTMLElement);

    scrollActiveRoomTabIntoView({ querySelector }, "room-2");

    expect(querySelector).toHaveBeenCalledWith('.project-tab-item[data-room-id="room-2"]');
    expect(scrollIntoView).toHaveBeenCalledWith({ inline: "nearest", block: "nearest" });

    scrollIntoView.mockClear();
    scrollActiveRoomTabIntoView(undefined, "room-2");
    scrollActiveRoomTabIntoView({ querySelector }, undefined);
    expect(scrollIntoView).not.toHaveBeenCalled();
  });
});
