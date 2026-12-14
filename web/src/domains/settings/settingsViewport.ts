export interface ViewportObserverTarget {
  id: string;
  element: Element;
}

export interface CreateViewportActivationObserverOptions {
  root: Element | null;
  targets: readonly ViewportObserverTarget[];
  onVisible: (id: string) => void;
  rootMargin?: string;
}

/** Observes target elements and invokes onVisible once when each enters the scroll viewport. */
export function createViewportActivationObserver({
  root,
  targets,
  onVisible,
  rootMargin = "0px",
}: CreateViewportActivationObserverOptions): () => void {
  if (!targets.length) {
    return () => {};
  }
  if (typeof IntersectionObserver === "undefined") {
    for (const target of targets) {
      onVisible(target.id);
    }
    return () => {};
  }
  const idByElement = new Map<Element, string>();
  const observer = new IntersectionObserver(
    (entries) => {
      for (const entry of entries) {
        if (!entry.isIntersecting) {
          continue;
        }
        const id = idByElement.get(entry.target);
        if (!id) {
          continue;
        }
        idByElement.delete(entry.target);
        observer.unobserve(entry.target);
        onVisible(id);
      }
      if (idByElement.size === 0) {
        observer.disconnect();
      }
    },
    { root, rootMargin, threshold: 0 },
  );
  for (const target of targets) {
    idByElement.set(target.element, target.id);
    observer.observe(target.element);
  }
  return () => {
    idByElement.clear();
    observer.disconnect();
  };
}
