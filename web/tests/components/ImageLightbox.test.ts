import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createRenderer, createSSRApp, h, nextTick, ssrContextKey, type SetupContext } from "vue";
import { renderToString } from "vue/server-renderer";

const mediaMocks = vi.hoisted(() => ({
  androidShell: false,
  mediaActionsSupported: false,
  saveImageViaAndroid: vi.fn(),
  shareImageViaAndroid: vi.fn(),
  downloadImageInBrowser: vi.fn(),
}));

vi.mock("reka-ui", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  const passthrough = (_props: Record<string, unknown>, { slots }: SetupContext) =>
    slots.default?.();

  return {
    ...actual,
    DialogRoot: (props: { open?: boolean }, { slots }: SetupContext) => {
      return props.open ? h("div", { "data-dialog-open": "true" }, slots.default?.()) : null;
    },
    DialogPortal: passthrough,
    DialogOverlay: () => h("div", { class: "image-lightbox-overlay" }),
    DialogContent: (_props: Record<string, unknown>, { attrs, slots }: SetupContext) =>
      h("div", { role: "dialog", class: attrs.class }, slots.default?.()),
    DialogTitle: (_props: Record<string, unknown>, { slots }: SetupContext) =>
      h("h2", slots.default?.()),
    DialogClose: passthrough,
  };
});

vi.mock("@/services/capacitorShell", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  return {
    ...actual,
    isAndroidShell: () => mediaMocks.androidShell,
    canUseAndroidMediaActions: () => mediaMocks.mediaActionsSupported,
    saveImageViaAndroid: (src: string, fallbackName?: string) =>
      mediaMocks.saveImageViaAndroid(src, fallbackName),
    shareImageViaAndroid: (src: string, fallbackName?: string) =>
      mediaMocks.shareImageViaAndroid(src, fallbackName),
    downloadImageInBrowser: (src: string, fallbackName?: string) =>
      mediaMocks.downloadImageInBrowser(src, fallbackName),
  };
});

import ImageLightbox from "@/components/ImageLightbox.vue";
import {
  buildImageLightboxContextMenuItems,
  isSafeLightboxExternalUrl,
} from "@/components/imageLightboxState";
import { createAppI18n } from "@/i18n";
import {
  markContextMenuDismissEvent,
  openContextMenu,
  resetContextMenuForTest,
  useContextMenu,
  type ContextMenuActionItem,
} from "@/services/contextMenu";
import { useToastsStore } from "@/stores/toasts";

interface MockNode {
  tag: string;
  props: Record<string, unknown>;
  parent: MockNode | null;
  children: MockNode[];
}

function createMockRenderer() {
  return createRenderer<MockNode, MockNode>({
    patchProp: (el, key, _prev, next) => {
      el.props[key] = next;
    },
    insert(child, parent, anchor) {
      child.parent = parent;
      if (anchor) {
        const index = parent.children.indexOf(anchor);
        if (index >= 0) {
          parent.children.splice(index, 0, child);
          return;
        }
      }
      parent.children.push(child);
    },
    remove(child) {
      if (!child.parent) {
        return;
      }
      const index = child.parent.children.indexOf(child);
      if (index >= 0) {
        child.parent.children.splice(index, 1);
      }
    },
    createElement: (tag) => ({ tag, props: {}, parent: null, children: [] }),
    createText: (text) => ({ tag: "#text", props: { text }, parent: null, children: [] }),
    createComment: (text) => ({ tag: "#comment", props: { text }, parent: null, children: [] }),
    setText: () => {},
    setElementText: () => {},
    parentNode: (node) => node.parent,
    nextSibling: (node) => {
      if (!node.parent) {
        return null;
      }
      const index = node.parent.children.indexOf(node);
      return index >= 0 ? (node.parent.children[index + 1] ?? null) : null;
    },
  });
}

const sampleImages = [{ src: "/api/images/sample.png", alt: "sample.png" }] as const;

describe("ImageLightbox media actions", () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    resetContextMenuForTest();
    mediaMocks.androidShell = false;
    mediaMocks.mediaActionsSupported = false;
    mediaMocks.saveImageViaAndroid.mockReset();
    mediaMocks.shareImageViaAndroid.mockReset();
    mediaMocks.downloadImageInBrowser.mockReset();
  });

  afterEach(() => {
    resetContextMenuForTest();
    vi.clearAllMocks();
  });

  it("renders browser download and external link on Web/Desktop, and Android save/share in Android shell", async () => {
    const webApp = createSSRApp({
      render: () => h(ImageLightbox, { open: true, images: sampleImages }),
    });
    webApp.use(createPinia());
    webApp.use(createAppI18n("zh-CN"));
    const webHtml = await renderToString(webApp);

    expect(webHtml).toContain('data-testid="lightbox-download-button"');
    expect(webHtml).toContain('aria-label="下载图片"');
    expect(webHtml).toContain('aria-label="打开原图"');
    expect(webHtml).not.toContain('data-testid="lightbox-save-button"');
    expect(webHtml).not.toContain('data-testid="lightbox-share-button"');

    mediaMocks.androidShell = true;
    mediaMocks.mediaActionsSupported = true;
    const androidApp = createSSRApp({
      render: () => h(ImageLightbox, { open: true, images: sampleImages }),
    });
    androidApp.use(createPinia());
    androidApp.use(createAppI18n("zh-CN"));
    const androidHtml = await renderToString(androidApp);

    expect(androidHtml).toContain('data-testid="lightbox-save-button"');
    expect(androidHtml).toContain('aria-label="保存到相册"');
    expect(androidHtml).toContain('data-testid="lightbox-share-button"');
    expect(androidHtml).toContain('aria-label="系统分享"');
    expect(androidHtml).toContain('referrerpolicy="no-referrer"');
    expect(androidHtml).not.toContain('data-testid="lightbox-download-button"');
    expect(androidHtml).not.toContain('aria-label="打开原图"');
  });

  it("hides same-origin-only save/share/download actions for third-party HTTPS images while keeping preview and original link", async () => {
    const externalImages = [{ src: "https://cdn.example.com/diagram.png", alt: "diagram" }];

    const webApp = createSSRApp({
      render: () => h(ImageLightbox, { open: true, images: externalImages }),
    });
    webApp.use(createPinia());
    webApp.use(createAppI18n("zh-CN"));
    const webHtml = await renderToString(webApp);

    expect(webHtml).toContain('src="https://cdn.example.com/diagram.png"');
    expect(webHtml).toContain('referrerpolicy="no-referrer"');
    expect(webHtml).toContain('aria-label="打开原图"');
    expect(webHtml).not.toContain('data-testid="lightbox-download-button"');

    mediaMocks.androidShell = true;
    mediaMocks.mediaActionsSupported = true;
    const androidApp = createSSRApp({
      render: () => h(ImageLightbox, { open: true, images: externalImages }),
    });
    androidApp.use(createPinia());
    androidApp.use(createAppI18n("zh-CN"));
    const androidHtml = await renderToString(androidApp);

    expect(androidHtml).toContain('src="https://cdn.example.com/diagram.png"');
    expect(androidHtml).toContain('referrerpolicy="no-referrer"');
    expect(androidHtml).not.toContain('data-testid="lightbox-save-button"');
    expect(androidHtml).not.toContain('data-testid="lightbox-share-button"');
  });

  it("prevents re-entrant Android save/share calls and displays success/error toasts", async () => {
    mediaMocks.androidShell = true;
    mediaMocks.mediaActionsSupported = true;

    const pinia = createPinia();
    setActivePinia(pinia);
    const toasts = useToastsStore(pinia);
    const renderer = createMockRenderer();
    const container: MockNode = { tag: "root", props: {}, parent: null, children: [] };

    let setupState:
      | {
          mediaBusy: { value: boolean };
          handleSaveToGallery: () => Promise<void>;
          handleShareImage: () => Promise<void>;
          handleBrowserDownload: () => Promise<void>;
        }
      | undefined;

    const LightboxMount = {
      ...ImageLightbox,
      ssrRender: undefined,
      setup(props: Record<string, unknown>, ctx: SetupContext) {
        const result = (
          ImageLightbox as unknown as {
            setup: (
              p: { open: boolean; images: typeof sampleImages },
              c: SetupContext,
            ) => typeof setupState;
          }
        ).setup(props as { open: boolean; images: typeof sampleImages }, ctx);
        setupState = result;
        return result;
      },
      render() {
        return h("div");
      },
    };

    const app = renderer.createApp(LightboxMount, { open: true, images: sampleImages });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(pinia);
    app.use(createAppI18n("zh-CN"));
    app.mount(container);
    await nextTick();

    let resolveSave!: (value: { ok: boolean; error?: string }) => void;
    mediaMocks.saveImageViaAndroid.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          resolveSave = resolve;
        }),
    );

    const firstSave = setupState!.handleSaveToGallery();
    expect(setupState!.mediaBusy.value).toBe(true);
    // Re-entrant save or share call while busy must be ignored
    await setupState!.handleSaveToGallery();
    await setupState!.handleShareImage();
    expect(mediaMocks.saveImageViaAndroid).toHaveBeenCalledTimes(1);
    expect(mediaMocks.shareImageViaAndroid).not.toHaveBeenCalled();

    resolveSave({ ok: true });
    await firstSave;
    expect(setupState!.mediaBusy.value).toBe(false);
    expect(mediaMocks.saveImageViaAndroid).toHaveBeenCalledWith(
      "/api/images/sample.png",
      "sample.png",
    );
    expect(
      toasts.items.some(
        (item) => item.tone === "success" && item.message.key === "lightbox.savedToGallery",
      ),
    ).toBe(true);

    mediaMocks.saveImageViaAndroid.mockResolvedValueOnce({ ok: false, error: "save_failed" });
    await setupState!.handleSaveToGallery();
    expect(
      toasts.items.some(
        (item) => item.tone === "error" && item.message.key === "lightbox.saveFailed",
      ),
    ).toBe(true);

    mediaMocks.shareImageViaAndroid.mockResolvedValueOnce({ ok: true });
    await setupState!.handleShareImage();
    expect(mediaMocks.shareImageViaAndroid).toHaveBeenCalledWith(
      "/api/images/sample.png",
      "sample.png",
    );

    mediaMocks.shareImageViaAndroid.mockResolvedValueOnce({ ok: false, error: "share_failed" });
    await setupState!.handleShareImage();
    expect(
      toasts.items.some(
        (item) => item.tone === "error" && item.message.key === "lightbox.shareFailed",
      ),
    ).toBe(true);

    app.unmount();
  });

  it("handles browser download success and failure toast", async () => {
    const pinia = createPinia();
    setActivePinia(pinia);
    const toasts = useToastsStore(pinia);
    const renderer = createMockRenderer();
    const container: MockNode = { tag: "root", props: {}, parent: null, children: [] };

    let setupState:
      | {
          handleBrowserDownload: () => Promise<void>;
        }
      | undefined;

    const LightboxMount = {
      ...ImageLightbox,
      ssrRender: undefined,
      setup(props: Record<string, unknown>, ctx: SetupContext) {
        const result = (
          ImageLightbox as unknown as {
            setup: (
              p: { open: boolean; images: typeof sampleImages },
              c: SetupContext,
            ) => typeof setupState;
          }
        ).setup(props as { open: boolean; images: typeof sampleImages }, ctx);
        setupState = result;
        return result;
      },
      render() {
        return h("div");
      },
    };

    const app = renderer.createApp(LightboxMount, { open: true, images: sampleImages });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(pinia);
    app.use(createAppI18n("zh-CN"));
    app.mount(container);
    await nextTick();

    mediaMocks.downloadImageInBrowser.mockResolvedValueOnce(undefined);
    await setupState!.handleBrowserDownload();
    expect(mediaMocks.downloadImageInBrowser).toHaveBeenCalledWith(
      "/api/images/sample.png",
      "sample.png",
    );

    mediaMocks.downloadImageInBrowser.mockRejectedValueOnce(new Error("network failure"));
    await setupState!.handleBrowserDownload();
    expect(
      toasts.items.some(
        (item) => item.tone === "error" && item.message.key === "lightbox.downloadFailed",
      ),
    ).toBe(true);

    app.unmount();
  });

  it("validates safe lightbox external URLs and builds context menu items by state", () => {
    expect(isSafeLightboxExternalUrl("/api/images/sample.png")).toBe(true);
    expect(isSafeLightboxExternalUrl("https://cdn.example.com/pic.png")).toBe(true);
    expect(isSafeLightboxExternalUrl("http://localhost:8080/a.png")).toBe(true);
    expect(isSafeLightboxExternalUrl("//evil.example.com/a.png")).toBe(false);
    expect(isSafeLightboxExternalUrl("/\\evil.com")).toBe(false);
    expect(isSafeLightboxExternalUrl("javascript:alert(1)")).toBe(false);
    expect(isSafeLightboxExternalUrl("data:image/png;base64,AAAA")).toBe(false);
    expect(isSafeLightboxExternalUrl("")).toBe(false);

    const passthrough = (key: string) => key;
    const itemsAt1x = buildImageLightboxContextMenuItems({
      image: { src: "/api/images/sample.png", alt: "sample.png" },
      zoom: 1,
      showBrowserDownload: true,
      showExternalLink: true,
      mediaBusy: false,
      translate: passthrough,
      onDownload: vi.fn(),
      onToggleZoomPreset: vi.fn(),
      onOpenOriginal: vi.fn(),
    }) as ContextMenuActionItem[];
    expect(itemsAt1x.map((item) => item.id)).toEqual([
      "lightbox-download",
      "lightbox-toggle-zoom",
      "lightbox-open-original",
    ]);
    expect(itemsAt1x[1]?.label).toBe("lightbox.actualSize");

    const itemsZoomedUnsafe = buildImageLightboxContextMenuItems({
      image: { src: "javascript:alert(1)", alt: "unsafe" },
      zoom: 2,
      showBrowserDownload: true,
      showExternalLink: true,
      mediaBusy: true,
      translate: passthrough,
      onDownload: vi.fn(),
      onToggleZoomPreset: vi.fn(),
      onOpenOriginal: vi.fn(),
    }) as ContextMenuActionItem[];
    expect(itemsZoomedUnsafe.map((item) => item.id)).toEqual([
      "lightbox-download",
      "lightbox-toggle-zoom",
    ]);
    expect(itemsZoomedUnsafe[0]?.disabled).toBe(true);
    expect(itemsZoomedUnsafe[1]?.label).toBe("lightbox.resetZoom");
  });

  it("opens image context menu without target highlight and guards DialogContent dismiss while open", async () => {
    const pinia = createPinia();
    setActivePinia(pinia);
    const renderer = createMockRenderer();
    const container: MockNode = { tag: "root", props: {}, parent: null, children: [] };
    const closeSpy = vi.fn();
    const openSpy = vi.fn();
    const prevWindow = globalThis.window;
    vi.stubGlobal("HTMLImageElement", class MockHTMLImageElement {});
    vi.stubGlobal("window", {
      open: openSpy,
      location: { origin: "https://conflua.local" },
      matchMedia: () => ({ matches: false }),
    });

    let setupState:
      | {
          handleImageContextMenu: (event: MouseEvent) => void;
          handleDialogEscapeKeyDown: (event: Event) => void;
          handleDialogInteractOutside: (event: Event) => void;
          handleKeydown: (event: KeyboardEvent) => void;
          handlePointerDown: (event: PointerEvent) => void;
          handleStageClick: () => void;
          zoom: { value: number };
          dragging: { value: boolean };
        }
      | undefined;

    const LightboxMount = {
      ...ImageLightbox,
      ssrRender: undefined,
      setup(props: Record<string, unknown>, ctx: SetupContext) {
        const result = (
          ImageLightbox as unknown as {
            setup: (
              p: { open: boolean; images: typeof sampleImages },
              c: SetupContext,
            ) => typeof setupState;
          }
        ).setup(props as { open: boolean; images: typeof sampleImages }, ctx);
        setupState = result;
        return result;
      },
      render() {
        return h("div");
      },
    };

    try {
      const app = renderer.createApp(LightboxMount, {
        open: true,
        images: sampleImages,
        onClose: closeSpy,
      });
      app.provide(ssrContextKey, { modules: new Set() });
      app.use(pinia);
      app.use(createAppI18n("zh-CN"));
      app.mount(container);
      await nextTick();

      const imgTarget = {
        getBoundingClientRect: () => ({
          left: 0,
          top: 0,
          right: 100,
          bottom: 100,
          width: 100,
          height: 100,
        }),
        classList: { add: vi.fn(), remove: vi.fn() },
      };
      const event = {
        clientX: 40,
        clientY: 60,
        currentTarget: imgTarget,
        preventDefault: vi.fn(),
        stopPropagation: vi.fn(),
      } as unknown as MouseEvent;

      setupState!.handleImageContextMenu(event);
      const ctx = useContextMenu();
      expect(ctx.state.open).toBe(true);
      expect(ctx.state.targetEl).toBeNull();
      expect(imgTarget.classList.add).not.toHaveBeenCalled();

      const openOriginalItem = ctx.state.items.find(
        (item): item is ContextMenuActionItem =>
          item.kind !== "separator" && item.id === "lightbox-open-original",
      );
      expect(openOriginalItem).toBeDefined();
      await openOriginalItem!.onSelect();
      expect(openSpy).toHaveBeenCalledWith(
        "/api/images/sample.png",
        "_blank",
        "noopener,noreferrer",
      );

      // While context menu is open, Escape, interact-outside, and Arrow/zoom shortcuts are blocked.
      const escapeEvent = { preventDefault: vi.fn() } as unknown as Event;
      const outsideEvent = { preventDefault: vi.fn() } as unknown as Event;
      const zoomKeyEvent = { key: "+", preventDefault: vi.fn() } as unknown as KeyboardEvent;
      setupState!.handleDialogEscapeKeyDown(escapeEvent);
      setupState!.handleDialogInteractOutside(outsideEvent);
      setupState!.handleKeydown(zoomKeyEvent);
      expect(escapeEvent.preventDefault).toHaveBeenCalledTimes(1);
      expect(outsideEvent.preventDefault).toHaveBeenCalledTimes(1);
      expect(zoomKeyEvent.preventDefault).not.toHaveBeenCalled();
      expect(setupState!.zoom.value).toBe(1);
      expect(closeSpy).not.toHaveBeenCalled();

      // Once closed, dialog dismiss events pass through normally and zoom shortcut works.
      ctx.close({ reason: "escape" });
      const escapeAfterClose = { preventDefault: vi.fn() } as unknown as Event;
      setupState!.handleDialogEscapeKeyDown(escapeAfterClose);
      expect(escapeAfterClose.preventDefault).not.toHaveBeenCalled();

      const zoomAfterClose = { key: "+", preventDefault: vi.fn() } as unknown as KeyboardEvent;
      setupState!.handleKeydown(zoomAfterClose);
      expect(zoomAfterClose.preventDefault).toHaveBeenCalledTimes(1);
      expect(setupState!.zoom.value).toBeGreaterThan(1);

      // Re-open guard sanity check via direct openContextMenu.
      openContextMenu({
        x: 10,
        y: 10,
        items: [{ id: "noop", label: "Noop", onSelect: vi.fn() }],
      });
      const escapeAgain = { preventDefault: vi.fn() } as unknown as Event;
      setupState!.handleDialogEscapeKeyDown(escapeAgain);
      expect(escapeAgain.preventDefault).toHaveBeenCalledTimes(1);

      // Dismissing a context menu via backdrop pointerdown must not drag or close the lightbox on the follow-up click.
      const dismissPointerDown = {
        button: 0,
        pointerId: 1,
        clientX: 12,
        clientY: 12,
        target: {},
        currentTarget: null,
      } as unknown as PointerEvent;
      markContextMenuDismissEvent(dismissPointerDown);
      setupState!.handlePointerDown(dismissPointerDown);
      expect(setupState!.dragging.value).toBe(false);
      ctx.close({ reason: "outside" });
      setupState!.handleStageClick();
      expect(closeSpy).not.toHaveBeenCalled();

      // A fresh normal backdrop pointerdown + click closes the lightbox as expected.
      setupState!.handlePointerDown({
        button: 0,
        pointerId: 2,
        clientX: 20,
        clientY: 20,
        target: {},
        currentTarget: null,
      } as unknown as PointerEvent);
      setupState!.handleStageClick();
      expect(closeSpy).toHaveBeenCalledTimes(1);

      app.unmount();
    } finally {
      vi.stubGlobal("window", prevWindow);
      vi.unstubAllGlobals();
    }
  });
});
