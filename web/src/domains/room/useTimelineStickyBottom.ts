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

/** Keeps an already-bottom-pinned timeline anchored to the end when viewport shrinks or content grows. */
export function useTimelineStickyBottom(
  elementRef: () => StickyTimelineElement | undefined,
  scrollToEnd: () => void,
  contentElementRef?: () => StickyTimelineContentElement | undefined,
) {
  const pinned = ref(true);
  const distanceFromBottom = ref(0);
  let lastClientHeight = 0;
  let lastScrollHeight = 0;
  let lastScrollTop = 0;
  let adjusting = false;
  let observer: ResizeObserver | undefined;
  let contentObserver: ResizeObserver | undefined;
  let observedContentElement: StickyTimelineContentElement | undefined;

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
    adjusting = true;
    try {
      scrollToEnd();
      pinned.value = true;
      distanceFromBottom.value = 0;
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
    pinned.value = isTimelineAtEnd(element);
    distanceFromBottom.value = computeDistanceFromBottom(element);
  }

  function markPinned(value: boolean): void {
    pinned.value = value;
    const element = elementRef();
    if (element) {
      recordMetrics(element);
    }
    distanceFromBottom.value = value ? 0 : computeDistanceFromBottom(element);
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
    if (!pinned.value) {
      pinned.value = isTimelineAtEnd(element);
    }
    distanceFromBottom.value = computeDistanceFromBottom(element);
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
    if (!pinned.value) {
      pinned.value = isTimelineAtEnd(element);
    }
    distanceFromBottom.value = computeDistanceFromBottom(element);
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
    syncContentObserver();
  }

  function disconnect(): void {
    observer?.disconnect();
    observer = undefined;
    contentObserver?.disconnect();
    contentObserver = undefined;
    observedContentElement = undefined;
  }

  function isScrolledAway(threshold = 120): boolean {
    return !pinned.value && distanceFromBottom.value > threshold;
  }

  return {
    syncPinned,
    markPinned,
    handleResize,
    handleContentResize,
    syncContentObserver,
    observe,
    disconnect,
    pinned,
    distanceFromBottom,
    isPinned: () => pinned.value,
    isScrolledAway,
  };
}
