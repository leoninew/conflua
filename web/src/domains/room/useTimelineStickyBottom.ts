import { ref } from "vue";

export type StickyTimelineElement = {
  scrollTop: number;
  scrollHeight: number;
  clientHeight: number;
};

export function computeDistanceFromBottom(element: StickyTimelineElement | undefined): number {
  if (!element) {
    return 0;
  }
  return Math.max(0, element.scrollHeight - element.scrollTop - element.clientHeight);
}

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
  const pinned = ref(true);
  const distanceFromBottom = ref(0);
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
    pinned.value = isTimelineAtEnd(element);
    distanceFromBottom.value = computeDistanceFromBottom(element);
  }

  function markPinned(value: boolean): void {
    pinned.value = value;
    const element = elementRef();
    if (element && element.clientHeight > 0) {
      lastClientHeight = element.clientHeight;
    }
    distanceFromBottom.value = value ? 0 : computeDistanceFromBottom(element);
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
    if (lastClientHeight > 0 && height < lastClientHeight && pinned.value) {
      lastClientHeight = height;
      scrollToEnd();
      pinned.value = true;
      distanceFromBottom.value = 0;
      return;
    }
    lastClientHeight = height;
    if (!pinned.value) {
      pinned.value = isTimelineAtEnd(element);
    }
    distanceFromBottom.value = computeDistanceFromBottom(element);
  }

  function observe(): void {
    disconnect();
    const element = elementRef();
    if (!element) {
      return;
    }
    if (element.clientHeight > 0) {
      lastClientHeight = element.clientHeight;
      pinned.value = isTimelineAtEnd(element);
      distanceFromBottom.value = computeDistanceFromBottom(element);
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

  function isScrolledAway(threshold = 120): boolean {
    return !pinned.value && distanceFromBottom.value > threshold;
  }

  return {
    syncPinned,
    markPinned,
    handleResize,
    observe,
    disconnect,
    pinned,
    distanceFromBottom,
    isPinned: () => pinned.value,
    isScrolledAway,
  };
}
