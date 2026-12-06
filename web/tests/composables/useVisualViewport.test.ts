import { effectScope, type EffectScope } from "vue";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { useVisualViewport } from "@/composables/useVisualViewport";

const heightProperty = "--app-viewport-height";

describe("useVisualViewport", () => {
  let scope: EffectScope;
  let viewport: EventTarget & { height: number };
  const style = { setProperty: vi.fn(), removeProperty: vi.fn() };

  beforeEach(() => {
    vi.clearAllMocks();
    scope = effectScope();
    viewport = Object.assign(new EventTarget(), { height: 767.7 });
    vi.stubGlobal("window", { visualViewport: viewport });
    vi.stubGlobal("document", { documentElement: { style } });
  });

  afterEach(() => {
    scope.stop();
    vi.unstubAllGlobals();
  });

  it("sets the initial rounded height and updates it on resize and scroll", () => {
    scope.run(useVisualViewport);
    expect(style.setProperty).toHaveBeenLastCalledWith(heightProperty, "768px");

    viewport.height = 409.4;
    viewport.dispatchEvent(new Event("resize"));
    expect(style.setProperty).toHaveBeenLastCalledWith(heightProperty, "409px");

    viewport.height = 510.6;
    viewport.dispatchEvent(new Event("scroll"));
    expect(style.setProperty).toHaveBeenLastCalledWith(heightProperty, "511px");
  });

  it("leaves the stylesheet fallback in effect when visualViewport is unavailable", () => {
    vi.stubGlobal("window", { visualViewport: null });

    scope.run(useVisualViewport);
    scope.stop();

    expect(style.setProperty).not.toHaveBeenCalled();
    expect(style.removeProperty).not.toHaveBeenCalled();
  });

  it("removes the height property and both listeners when the scope stops", () => {
    scope.run(useVisualViewport);
    scope.stop();
    expect(style.removeProperty).toHaveBeenCalledWith(heightProperty);

    viewport.height = 420;
    viewport.dispatchEvent(new Event("resize"));
    viewport.dispatchEvent(new Event("scroll"));
    expect(style.setProperty).toHaveBeenCalledTimes(1);
  });
});
