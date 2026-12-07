export interface SectionPosition {
  id: string;
  top: number;
}

export interface ScrollSpyMetrics {
  sections: SectionPosition[];
  threshold: number;
  atBottom: boolean;
}

/** Picks the active left-navigation section from visible section positions and scroll bounds. */
export function resolveScrollActiveSection({
  sections,
  threshold,
  atBottom,
}: ScrollSpyMetrics): string | null {
  if (!sections.length) {
    return null;
  }
  if (atBottom) {
    return sections[sections.length - 1].id;
  }
  let active = sections[0].id;
  for (const section of sections) {
    if (section.top <= threshold) {
      active = section.id;
    } else {
      break;
    }
  }
  return active;
}

/** Finds the nearest scrollable ancestor element, or null when the window scrolls. */
export function findScrollContainer(element: HTMLElement | null): HTMLElement | null {
  if (typeof window === "undefined") {
    return null;
  }
  let current = element?.parentElement ?? null;
  while (current) {
    const overflowY = window.getComputedStyle(current).overflowY;
    if (overflowY === "auto" || overflowY === "scroll") {
      return current;
    }
    current = current.parentElement;
  }
  return null;
}
