import type { ContextMenuItem } from "@/services/contextMenu";

export interface LightboxImage {
  src: string;
  alt: string;
}

export type ImageLightboxTranslateFn = (key: string, params?: Record<string, unknown>) => string;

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

export function isSafeLightboxExternalUrl(src: string): boolean {
  const trimmed = src.trim();
  if (!trimmed || trimmed.startsWith("//") || trimmed.startsWith("/\\")) {
    return false;
  }
  if (trimmed.startsWith("/")) {
    return true;
  }
  try {
    const parsed = new URL(trimmed);
    return parsed.protocol === "http:" || parsed.protocol === "https:";
  } catch {
    return false;
  }
}

export interface BuildImageLightboxContextMenuParams {
  image: LightboxImage | null | undefined;
  zoom: number;
  showBrowserDownload: boolean;
  showExternalLink: boolean;
  mediaBusy: boolean;
  translate: ImageLightboxTranslateFn;
  onDownload: () => void | Promise<void>;
  onToggleZoomPreset: () => void;
  onOpenOriginal: () => void;
}

export function buildImageLightboxContextMenuItems(
  params: BuildImageLightboxContextMenuParams,
): ContextMenuItem[] {
  if (!params.image) {
    return [];
  }
  const { translate } = params;
  const items: ContextMenuItem[] = [];

  if (params.showBrowserDownload) {
    items.push({
      id: "lightbox-download",
      label: translate("lightbox.download"),
      icon: "download",
      disabled: params.mediaBusy,
      onSelect: params.onDownload,
    });
  }

  items.push({
    id: "lightbox-toggle-zoom",
    label: params.zoom === 1 ? translate("lightbox.actualSize") : translate("lightbox.resetZoom"),
    icon: params.zoom === 1 ? "zoom-in" : "rotate-ccw",
    onSelect: params.onToggleZoomPreset,
  });

  if (params.showExternalLink && isSafeLightboxExternalUrl(params.image.src)) {
    items.push({
      id: "lightbox-open-original",
      label: translate("lightbox.openOriginal"),
      icon: "external-link",
      onSelect: params.onOpenOriginal,
    });
  }

  return items;
}
