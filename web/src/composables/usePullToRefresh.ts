import { computed, ref } from "vue";

export type PullToRefreshPhase = "idle" | "pulling" | "ready" | "refreshing";

export interface UsePullToRefreshOptions {
  enabled: () => boolean;
  refreshing: () => boolean;
  canPull: () => boolean;
  onRefresh: () => void | Promise<void>;
  threshold?: number;
  maxPull?: number;
  damping?: number;
}

const OPEN_MODAL_SELECTOR = '[role="dialog"][data-state="open"], [aria-modal="true"]';

function hasOpenModal(): boolean {
  if (typeof document === "undefined" || typeof document.querySelector !== "function") {
    return false;
  }
  return Boolean(document.querySelector(OPEN_MODAL_SELECTOR));
}

/** Mobile top-edge pull-to-refresh gesture handler avoiding modals, scrolled content, and horizontal swipes. */
export function usePullToRefresh(options: UsePullToRefreshOptions) {
  const threshold = options.threshold ?? 64;
  const maxPull = options.maxPull ?? 104;
  const damping = options.damping ?? 0.45;

  const pullDistance = ref(0);
  const indicatorStyle = computed(() => ({
    transform: `translate3d(0, ${pullDistance.value}px, 0)`,
  }));
  const phase = computed<PullToRefreshPhase>(() => {
    if (options.refreshing()) {
      return "refreshing";
    }
    if (pullDistance.value >= threshold) {
      return "ready";
    }
    if (pullDistance.value > 0) {
      return "pulling";
    }
    return "idle";
  });

  let tracking = false;
  let lockedOut = false;
  let startX = 0;
  let startY = 0;

  function reset(): void {
    tracking = false;
    lockedOut = false;
    pullDistance.value = 0;
  }

  function onTouchStart(event: TouchEvent): void {
    reset();
    if (!options.enabled() || options.refreshing() || hasOpenModal() || !options.canPull()) {
      return;
    }
    if (event.touches.length !== 1) {
      return;
    }
    const touch = event.touches[0]!;
    startX = touch.clientX;
    startY = touch.clientY;
    tracking = true;
  }

  function onTouchMove(event: TouchEvent): void {
    if (!tracking || lockedOut) {
      return;
    }
    if (!options.enabled() || options.refreshing() || event.touches.length !== 1) {
      reset();
      return;
    }

    const touch = event.touches[0]!;
    const dx = touch.clientX - startX;
    const dy = touch.clientY - startY;

    if (pullDistance.value === 0) {
      if (!options.canPull()) {
        lockedOut = true;
        return;
      }
      if (dy <= 0) {
        if (dy < -4) {
          lockedOut = true;
        }
        return;
      }
      if (dy <= Math.abs(dx) * 1.5) {
        if (Math.abs(dx) > 6) {
          lockedOut = true;
        }
        return;
      }
    }

    if (dy <= 0) {
      pullDistance.value = 0;
      return;
    }

    const damped = Math.min(maxPull, dy * damping);
    pullDistance.value = damped;
    if (damped > 0 && event.cancelable && typeof event.preventDefault === "function") {
      event.preventDefault();
    }
  }

  function onTouchEnd(): void {
    const shouldRefresh =
      tracking &&
      !lockedOut &&
      options.enabled() &&
      !options.refreshing() &&
      pullDistance.value >= threshold;
    reset();
    if (shouldRefresh) {
      void options.onRefresh();
    }
  }

  function onTouchCancel(): void {
    reset();
  }

  return {
    pullDistance,
    indicatorStyle,
    phase,
    onTouchStart,
    onTouchMove,
    onTouchEnd,
    onTouchCancel,
  };
}
