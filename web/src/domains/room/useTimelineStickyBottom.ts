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

export type StickyTimelineContentElement = object;

const DEFAULT_SCROLLED_AWAY_THRESHOLD = 120;

/** Keeps an already-bottom-pinned timeline anchored to the end when viewport shrinks or content grows. */
export function useTimelineStickyBottom(
  elementRef: () => StickyTimelineElement | undefined,
  scrollToEnd: () => void,
  contentElementRef?: () => StickyTimelineContentElement | undefined,
  scrolledAwayThreshold = DEFAULT_SCROLLED_AWAY_THRESHOLD,
) {
  const pinned = ref(true);
  const scrolledAway = ref(false);
  let rawDistanceFromBottom = 0;
  const distanceFromBottom = {
    get value(): number {
      return rawDistanceFromBottom;
    },
  };
  let lastClientHeight = 0;
  let lastScrollHeight = 0;
  let lastScrollTop = 0;
  let adjusting = false;
  let scrollFrameId: number | undefined;
  let observer: ResizeObserver | undefined;
  let contentObserver: ResizeObserver | undefined;
  let observedContentElement: StickyTimelineContentElement | undefined;

  function cancelScheduledSync(): void {
    if (scrollFrameId !== undefined) {
      if (typeof cancelAnimationFrame === "function") {
        cancelAnimationFrame(scrollFrameId);
      }
      scrollFrameId = undefined;
    }
  }

  function updateDistanceState(nextDistance: number, isPinnedNow: boolean): void {
    rawDistanceFromBottom = nextDistance;
    const nextAway = !isPinnedNow && nextDistance > scrolledAwayThreshold;
    if (scrolledAway.value !== nextAway) {
      scrolledAway.value = nextAway;
    }
  }

  function recordMetrics(element: StickyTimelineElement): void {
    if (element.clientHeight > 0) {
      lastClientHeight = element.clientHeight;
    }
    lastScrollHeight = element.scrollHeight;
    lastScrollTop = element.scrollTop;
  }

  function keepPinnedAtEnd(element: StickyTimelineElement): void {
    if (adjusting) {
      return;
    }
    cancelScheduledSync();
    adjusting = true;
    try {
      scrollToEnd();
      pinned.value = true;
      updateDistanceState(0, true);
      recordMetrics(element);
    } finally {
      adjusting = false;
    }
  }

  function syncPinned(): void {
    const element = elementRef();
    if (!element || element.clientHeight <= 0 || adjusting) {
      return;
    }
    if (lastClientHeight > 0 && element.clientHeight < lastClientHeight) {
      return;
    }
    if (
      pinned.value &&
      lastScrollHeight > 0 &&
      element.scrollHeight > lastScrollHeight &&
      element.scrollTop >= lastScrollTop
    ) {
      keepPinnedAtEnd(element);
      return;
    }
    recordMetrics(element);
    const nextPinned = isTimelineAtEnd(element);
    if (pinned.value !== nextPinned) {
      pinned.value = nextPinned;
    }
    updateDistanceState(computeDistanceFromBottom(element), nextPinned);
  }

  function scheduleSyncPinned(): void {
    if (typeof requestAnimationFrame !== "function") {
      syncPinned();
      return;
    }
    if (scrollFrameId !== undefined) {
      return;
    }
    scrollFrameId = requestAnimationFrame(() => {
      scrollFrameId = undefined;
      syncPinned();
    });
  }

  function markPinned(value: boolean): void {
    cancelScheduledSync();
    if (pinned.value !== value) {
      pinned.value = value;
    }
    const element = elementRef();
    if (element) {
      recordMetrics(element);
    }
    updateDistanceState(value ? 0 : computeDistanceFromBottom(element), value);
  }

  function handleContentResize(): void {
    const element = elementRef();
    if (!element || element.clientHeight <= 0 || adjusting) {
      return;
    }
    const grew = element.scrollHeight > lastScrollHeight;
    if (pinned.value && (grew || !isTimelineAtEnd(element))) {
      keepPinnedAtEnd(element);
      return;
    }
    recordMetrics(element);
    const nextPinned = pinned.value ? true : isTimelineAtEnd(element);
    if (pinned.value !== nextPinned) {
      pinned.value = nextPinned;
    }
    updateDistanceState(computeDistanceFromBottom(element), nextPinned);
  }

  function handleResize(nextHeight?: number): void {
    const element = elementRef();
    if (!element || adjusting) {
      return;
    }
    const height = nextHeight ?? element.clientHeight;
    if (height <= 0) {
      return;
    }
    const shrank = lastClientHeight > 0 && height < lastClientHeight;
    const grewContent = lastScrollHeight > 0 && element.scrollHeight > lastScrollHeight;
    if ((shrank || grewContent) && pinned.value) {
      lastClientHeight = height;
      keepPinnedAtEnd(element);
      return;
    }
    lastClientHeight = height;
    lastScrollHeight = element.scrollHeight;
    lastScrollTop = element.scrollTop;
    const nextPinned = pinned.value ? true : isTimelineAtEnd(element);
    if (pinned.value !== nextPinned) {
      pinned.value = nextPinned;
    }
    updateDistanceState(computeDistanceFromBottom(element), nextPinned);
  }

  function syncContentObserver(): void {
    const nextContent = contentElementRef?.();
    if (nextContent === observedContentElement) {
      return;
    }
    contentObserver?.disconnect();
    contentObserver = undefined;
    observedContentElement = undefined;
    if (!nextContent || typeof ResizeObserver !== "function") {
      return;
    }
    const element = elementRef();
    if (nextContent === (element as unknown as StickyTimelineContentElement)) {
      return;
    }
    observedContentElement = nextContent;
    contentObserver = new ResizeObserver(() => {
      handleContentResize();
    });
    contentObserver.observe(nextContent as unknown as Element);
  }

  function observe(): void {
    disconnect();
    const element = elementRef();
    if (!element) {
      return;
    }
    if (element.clientHeight > 0) {
      recordMetrics(element);
      const nextPinned = isTimelineAtEnd(element);
      pinned.value = nextPinned;
      updateDistanceState(computeDistanceFromBottom(element), nextPinned);
    }
    if (typeof ResizeObserver !== "function") {
      return;
    }
    observer = new ResizeObserver(() => {
      handleResize(elementRef()?.clientHeight);
    });
    observer.observe(element as unknown as Element);
    syncContentObserver();
  }

  function disconnect(): void {
    cancelScheduledSync();
    observer?.disconnect();
    observer = undefined;
    contentObserver?.disconnect();
    contentObserver = undefined;
    observedContentElement = undefined;
  }

  function isScrolledAway(threshold = scrolledAwayThreshold): boolean {
    if (threshold === scrolledAwayThreshold) {
      return scrolledAway.value;
    }
    return !pinned.value && rawDistanceFromBottom > threshold;
  }

  return {
    syncPinned,
    scheduleSyncPinned,
    markPinned,
    handleResize,
    handleContentResize,
    syncContentObserver,
    observe,
    disconnect,
    pinned,
    scrolledAway,
    distanceFromBottom,
    isPinned: () => pinned.value,
    isScrolledAway,
  };
}
