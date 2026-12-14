import { afterEach, describe, expect, it, vi } from "vitest";

import { createViewportActivationObserver } from "@/domains/settings/settingsViewport";

type ObserverCallback = (entries: Array<{ target: Element; isIntersecting: boolean }>) => void;

describe("createViewportActivationObserver", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("activates targets once when intersecting, unobserves them, and disconnects once all are seen", () => {
    let callback: ObserverCallback | undefined;
    let receivedOptions: IntersectionObserverInit | undefined;
    const observe = vi.fn();
    const unobserve = vi.fn();
    const disconnect = vi.fn();

    class FakeIntersectionObserver {
      constructor(cb: ObserverCallback, options?: IntersectionObserverInit) {
        callback = cb;
        receivedOptions = options;
      }
      observe = observe;
      unobserve = unobserve;
      disconnect = disconnect;
    }

    vi.stubGlobal("IntersectionObserver", FakeIntersectionObserver);

    const root = { id: "scroll-root" } as unknown as Element;
    const codexEl = { id: "codex" } as unknown as Element;
    const agyEl = { id: "antigravity" } as unknown as Element;
    const visible: string[] = [];

    const stop = createViewportActivationObserver({
      root,
      targets: [
        { id: "codex", element: codexEl },
        { id: "antigravity", element: agyEl },
      ],
      onVisible: (id) => visible.push(id),
    });

    expect(receivedOptions).toEqual({ root, rootMargin: "0px", threshold: 0 });
    expect(observe).toHaveBeenCalledTimes(2);

    // Only codex enters viewport initially
    callback?.([
      { target: codexEl, isIntersecting: true },
      { target: agyEl, isIntersecting: false },
    ]);
    expect(visible).toEqual(["codex"]);
    expect(unobserve).toHaveBeenCalledWith(codexEl);
    expect(disconnect).not.toHaveBeenCalled();

    // Duplicate callback for already activated element is ignored
    callback?.([{ target: codexEl, isIntersecting: true }]);
    expect(visible).toEqual(["codex"]);

    // Second element enters viewport -> observer disconnects automatically
    callback?.([{ target: agyEl, isIntersecting: true }]);
    expect(visible).toEqual(["codex", "antigravity"]);
    expect(unobserve).toHaveBeenCalledWith(agyEl);
    expect(disconnect).toHaveBeenCalledTimes(1);

    stop();
  });

  it("falls back to activating all targets immediately when IntersectionObserver is unavailable", () => {
    vi.stubGlobal("IntersectionObserver", undefined);
    const visible: string[] = [];

    const stop = createViewportActivationObserver({
      root: null,
      targets: [
        { id: "codex", element: {} as Element },
        { id: "antigravity", element: {} as Element },
      ],
      onVisible: (id) => visible.push(id),
    });

    expect(visible).toEqual(["codex", "antigravity"]);
    stop();
  });
});
