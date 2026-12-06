export type StickyTimelineElement = {
  scrollTop: number;
  scrollHeight: number;
  clientHeight: number;
};

export function isTimelineAtEnd(
  element: StickyTimelineElement | undefined,
  threshold = 2,
): boolean {
  return Boolean(
    element && element.scrollHeight - element.scrollTop - element.clientHeight <= threshold,
  );
}

/** Keeps an already-bottom-pinned timeline anchored to the end when its height shrinks. */
export function useTimelineStickyBottom(
  elementRef: () => StickyTimelineElement | undefined,
  scrollToEnd: () => void,
) {
  let pinned = true;
  let lastClientHeight = 0;
  let observer: ResizeObserver | undefined;

  function syncPinned(): void {
    const element = elementRef();
    if (!element || element.clientHeight <= 0) {
      return;
    }
    if (lastClientHeight > 0 && element.clientHeight < lastClientHeight) {
      return;
    }
    lastClientHeight = element.clientHeight;
    pinned = isTimelineAtEnd(element);
  }

  function markPinned(value: boolean): void {
    pinned = value;
    const element = elementRef();
    if (element && element.clientHeight > 0) {
      lastClientHeight = element.clientHeight;
    }
  }

  function handleResize(nextHeight?: number): void {
    const element = elementRef();
    if (!element) {
      return;
    }
    const height = nextHeight ?? element.clientHeight;
    if (height <= 0) {
      return;
    }
    if (lastClientHeight > 0 && height < lastClientHeight && pinned) {
      lastClientHeight = height;
      scrollToEnd();
      pinned = true;
      return;
    }
    lastClientHeight = height;
    if (!pinned) {
      pinned = isTimelineAtEnd(element);
    }
  }

  function observe(): void {
    disconnect();
    const element = elementRef();
    if (!element) {
      return;
    }
    if (element.clientHeight > 0) {
      lastClientHeight = element.clientHeight;
      pinned = isTimelineAtEnd(element);
    }
    if (typeof ResizeObserver !== "function") {
      return;
    }
    observer = new ResizeObserver(() => {
      handleResize(elementRef()?.clientHeight);
    });
    observer.observe(element as unknown as Element);
  }

  function disconnect(): void {
    observer?.disconnect();
    observer = undefined;
  }

  return {
    syncPinned,
    markPinned,
    handleResize,
    observe,
    disconnect,
    isPinned: () => pinned,
  };
}
