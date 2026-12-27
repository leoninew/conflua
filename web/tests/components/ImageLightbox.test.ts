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
import { createAppI18n } from "@/i18n";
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
    mediaMocks.androidShell = false;
    mediaMocks.mediaActionsSupported = false;
    mediaMocks.saveImageViaAndroid.mockReset();
    mediaMocks.shareImageViaAndroid.mockReset();
    mediaMocks.downloadImageInBrowser.mockReset();
  });

  afterEach(() => {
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
});
