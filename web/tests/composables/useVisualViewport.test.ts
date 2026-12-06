import { effectScope, type EffectScope } from "vue";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { useVisualViewport } from "@/composables/useVisualViewport";

const heightProperty = "--app-viewport-height";
const offsetTopProperty = "--app-viewport-offset-top";

describe("useVisualViewport", () => {
  let scope: EffectScope;
  let viewport: EventTarget & { height: number; offsetTop: number };
  const style = { setProperty: vi.fn(), removeProperty: vi.fn() };

  beforeEach(() => {
    vi.clearAllMocks();
    scope = effectScope();
    viewport = Object.assign(new EventTarget(), { height: 767.7, offsetTop: 0 });
    vi.stubGlobal("window", { visualViewport: viewport });
    vi.stubGlobal("document", { documentElement: { style } });
  });

  afterEach(() => {
    scope.stop();
    vi.unstubAllGlobals();
  });

  it("sets initial height and offsetTop and updates them on resize and scroll", () => {
    scope.run(useVisualViewport);
    expect(style.setProperty).toHaveBeenCalledWith(heightProperty, "768px");
    expect(style.setProperty).toHaveBeenCalledWith(offsetTopProperty, "0px");

    viewport.height = 409.4;
    viewport.offsetTop = 48.6;
    viewport.dispatchEvent(new Event("resize"));
    expect(style.setProperty).toHaveBeenCalledWith(heightProperty, "409px");
    expect(style.setProperty).toHaveBeenCalledWith(offsetTopProperty, "49px");

    viewport.height = 510.6;
    viewport.offsetTop = -4.2;
    viewport.dispatchEvent(new Event("scroll"));
    expect(style.setProperty).toHaveBeenCalledWith(heightProperty, "511px");
    expect(style.setProperty).toHaveBeenCalledWith(offsetTopProperty, "0px");
  });

  it("leaves the stylesheet fallback in effect when visualViewport is unavailable", () => {
    vi.stubGlobal("window", { visualViewport: null });

    scope.run(useVisualViewport);
    scope.stop();

    expect(style.setProperty).not.toHaveBeenCalled();
    expect(style.removeProperty).not.toHaveBeenCalled();
  });

  it("removes both viewport properties and listeners when the scope stops", () => {
    scope.run(useVisualViewport);
    scope.stop();
    expect(style.removeProperty).toHaveBeenCalledWith(heightProperty);
    expect(style.removeProperty).toHaveBeenCalledWith(offsetTopProperty);

    viewport.height = 420;
    viewport.offsetTop = 20;
    viewport.dispatchEvent(new Event("resize"));
    viewport.dispatchEvent(new Event("scroll"));
    expect(style.setProperty).toHaveBeenCalledTimes(2);
  });
});
