import { onScopeDispose } from "vue";

const heightProperty = "--app-viewport-height";
const offsetTopProperty = "--app-viewport-offset-top";

export function useVisualViewport(): void {
  const viewport = typeof window === "undefined" ? undefined : window.visualViewport;
  if (!viewport) {
    return;
  }

  const { style } = document.documentElement;
  let lastHeight: number | null = null;
  let lastOffsetTop: number | null = null;
  let rafId: number | null = null;

  const applyViewport = () => {
    rafId = null;
    const nextHeight = Math.round(viewport.height);
    const nextOffsetTop = Math.max(0, Math.round(viewport.offsetTop ?? 0));
    if (nextHeight !== lastHeight) {
      lastHeight = nextHeight;
      style.setProperty(heightProperty, `${nextHeight}px`);
    }
    if (nextOffsetTop !== lastOffsetTop) {
      lastOffsetTop = nextOffsetTop;
      style.setProperty(offsetTopProperty, `${nextOffsetTop}px`);
    }
  };

  const scheduleViewportUpdate = () => {
    if (typeof requestAnimationFrame !== "function") {
      applyViewport();
      return;
    }
    if (rafId !== null) {
      return;
    }
    rafId = requestAnimationFrame(applyViewport);
  };

  applyViewport();
  viewport.addEventListener("resize", scheduleViewportUpdate);
  viewport.addEventListener("scroll", scheduleViewportUpdate);
  onScopeDispose(() => {
    if (rafId !== null && typeof cancelAnimationFrame === "function") {
      cancelAnimationFrame(rafId);
      rafId = null;
    }
    viewport.removeEventListener("resize", scheduleViewportUpdate);
    viewport.removeEventListener("scroll", scheduleViewportUpdate);
    style.removeProperty(heightProperty);
    style.removeProperty(offsetTopProperty);
  });
}
