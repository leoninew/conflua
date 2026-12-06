import { onScopeDispose } from "vue";

const heightProperty = "--app-viewport-height";

export function useVisualViewport(): void {
  const viewport = typeof window === "undefined" ? undefined : window.visualViewport;
  if (!viewport) {
    return;
  }

  const { style } = document.documentElement;
  const updateHeight = () => {
    style.setProperty(heightProperty, `${Math.round(viewport.height)}px`);
  };

  updateHeight();
  viewport.addEventListener("resize", updateHeight);
  viewport.addEventListener("scroll", updateHeight);
  onScopeDispose(() => {
    viewport.removeEventListener("resize", updateHeight);
    viewport.removeEventListener("scroll", updateHeight);
    style.removeProperty(heightProperty);
  });
}
