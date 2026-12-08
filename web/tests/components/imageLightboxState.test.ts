import { describe, expect, it } from "vitest";

import {
  MAX_LIGHTBOX_ZOOM,
  MIN_LIGHTBOX_ZOOM,
  clampLightboxZoom,
  collectMessageLightboxImages,
  isLoadedLightboxImage,
  stepLightboxIndex,
  stepLightboxZoom,
} from "@/components/imageLightboxState";

describe("imageLightboxState", () => {
  it("clamps and steps zoom safely within bounds", () => {
    expect(clampLightboxZoom(0.1)).toBe(MIN_LIGHTBOX_ZOOM);
    expect(clampLightboxZoom(9)).toBe(MAX_LIGHTBOX_ZOOM);
    expect(clampLightboxZoom(Number.NaN)).toBe(1);
    expect(stepLightboxZoom(1, 1)).toBe(1.25);
    expect(stepLightboxZoom(1, -1)).toBe(0.75);
    expect(stepLightboxZoom(MIN_LIGHTBOX_ZOOM, -1)).toBe(MIN_LIGHTBOX_ZOOM);
    expect(stepLightboxZoom(MAX_LIGHTBOX_ZOOM, 1)).toBe(MAX_LIGHTBOX_ZOOM);
  });

  it("wraps multi-image indices cleanly", () => {
    expect(stepLightboxIndex(0, 3, -1)).toBe(2);
    expect(stepLightboxIndex(2, 3, 1)).toBe(0);
    expect(stepLightboxIndex(0, 1, 1)).toBe(0);
  });

  it("filters out failed or unloaded images when collecting message gallery", () => {
    const loadedA = {
      hidden: false,
      complete: true,
      naturalWidth: 800,
      currentSrc: "https://example.com/a.png",
      alt: "A",
    } as unknown as HTMLImageElement;
    const failedB = {
      hidden: true,
      complete: true,
      naturalWidth: 0,
      currentSrc: "https://example.com/b.png",
      alt: "B",
    } as unknown as HTMLImageElement;
    const loadedC = {
      hidden: false,
      complete: true,
      naturalWidth: 640,
      currentSrc: "https://example.com/c.png",
      alt: "C",
    } as unknown as HTMLImageElement;

    expect(isLoadedLightboxImage(loadedA)).toBe(true);
    expect(isLoadedLightboxImage(failedB)).toBe(false);

    const fakeArticle = {
      querySelectorAll: () => [loadedA, failedB, loadedC],
    } as unknown as ParentNode;

    expect(collectMessageLightboxImages(fakeArticle, failedB)).toBeNull();
    expect(collectMessageLightboxImages(fakeArticle, loadedC)).toEqual({
      images: [
        { src: "https://example.com/a.png", alt: "A" },
        { src: "https://example.com/c.png", alt: "C" },
      ],
      index: 1,
    });
  });
});
