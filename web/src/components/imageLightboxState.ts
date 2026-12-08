export interface LightboxImage {
  src: string;
  alt: string;
}

export const MIN_LIGHTBOX_ZOOM = 0.5;
export const MAX_LIGHTBOX_ZOOM = 4;
export const LIGHTBOX_ZOOM_STEP = 0.25;

export function clampLightboxZoom(scale: number): number {
  if (!Number.isFinite(scale)) {
    return 1;
  }
  return Math.min(MAX_LIGHTBOX_ZOOM, Math.max(MIN_LIGHTBOX_ZOOM, Math.round(scale * 100) / 100));
}

export function stepLightboxZoom(current: number, direction: 1 | -1): number {
  return clampLightboxZoom(current + direction * LIGHTBOX_ZOOM_STEP);
}

export function stepLightboxIndex(current: number, total: number, delta: 1 | -1): number {
  if (total <= 1) {
    return 0;
  }
  return (current + delta + total) % total;
}

export function isLoadedLightboxImage(img: {
  hidden?: boolean;
  complete?: boolean;
  naturalWidth?: number;
  currentSrc?: string;
  src?: string;
}): boolean {
  const source = img.currentSrc || img.src || "";
  return Boolean(source) && !img.hidden && img.complete !== false && (img.naturalWidth ?? 0) > 0;
}

export function collectMessageLightboxImages(
  article: ParentNode,
  clicked: HTMLImageElement,
): { images: LightboxImage[]; index: number } | null {
  if (!isLoadedLightboxImage(clicked)) {
    return null;
  }
  const elements = Array.from(
    article.querySelectorAll<HTMLImageElement>(".message-image-frame img"),
  ).filter((img) => isLoadedLightboxImage(img));
  if (!elements.length) {
    return null;
  }
  const index = elements.indexOf(clicked);
  if (index === -1) {
    return null;
  }
  return {
    images: elements.map((img) => ({
      src: img.currentSrc || img.src,
      alt: img.alt || "",
    })),
    index,
  };
}
