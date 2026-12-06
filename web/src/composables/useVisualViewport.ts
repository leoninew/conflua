import { onScopeDispose } from "vue";

const heightProperty = "--app-viewport-height";
const offsetTopProperty = "--app-viewport-offset-top";

export function useVisualViewport(): void {
  const viewport = typeof window === "undefined" ? undefined : window.visualViewport;
  if (!viewport) {
    return;
  }

  const { style } = document.documentElement;
  const updateViewport = () => {
    style.setProperty(heightProperty, `${Math.round(viewport.height)}px`);
    style.setProperty(offsetTopProperty, `${Math.max(0, Math.round(viewport.offsetTop ?? 0))}px`);
  };

  updateViewport();
  viewport.addEventListener("resize", updateViewport);
  viewport.addEventListener("scroll", updateViewport);
  onScopeDispose(() => {
    viewport.removeEventListener("resize", updateViewport);
    viewport.removeEventListener("scroll", updateViewport);
    style.removeProperty(heightProperty);
    style.removeProperty(offsetTopProperty);
  });
}
