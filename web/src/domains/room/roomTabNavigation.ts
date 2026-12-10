export interface HorizontalScrollContainer {
  scrollWidth: number;
  clientWidth: number;
  scrollLeft: number;
}

export interface HorizontalWheelEvent {
  deltaX: number;
  deltaY: number;
  preventDefault: () => void;
}

/**
 * Converts a vertical mouse-wheel gesture into horizontal tab scrolling when the tab strip overflows.
 * Trackpad horizontal swipes and non-overflowing strips are left untouched.
 */
export function applyHorizontalTabWheel(
  container: HorizontalScrollContainer | undefined,
  event: HorizontalWheelEvent,
): boolean {
  if (!container || container.scrollWidth <= container.clientWidth) {
    return false;
  }
  if (event.deltaY === 0 || Math.abs(event.deltaY) <= Math.abs(event.deltaX)) {
    return false;
  }
  event.preventDefault();
  container.scrollLeft += event.deltaY;
  return true;
}

export function scrollActiveRoomTabIntoView(
  container: Pick<HTMLElement, "querySelector"> | undefined,
  roomId: string | undefined,
): void {
  if (!container || !roomId) {
    return;
  }
  const escapedId =
    typeof CSS !== "undefined" && typeof CSS.escape === "function" ? CSS.escape(roomId) : roomId;
  const tab = container.querySelector<HTMLElement>(
    `.project-tab-item[data-room-id="${escapedId}"]`,
  );
  tab?.scrollIntoView?.({ inline: "nearest", block: "nearest" });
}
