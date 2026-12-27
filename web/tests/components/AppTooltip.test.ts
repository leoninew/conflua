import { afterEach, describe, expect, it, vi } from "vitest";
import { createSSRApp, defineComponent, h, type SetupContext } from "vue";
import { renderToString } from "vue/server-renderer";

const tooltipRootProps: Array<{ ignoreNonKeyboardFocus: boolean }> = [];

vi.mock("reka-ui", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  const passthrough = (_props: Record<string, unknown>, { slots }: SetupContext) =>
    slots.default?.();

  return {
    ...actual,
    TooltipProvider: passthrough,
    TooltipRoot: defineComponent({
      name: "TooltipRoot",
      props: {
        open: { type: Boolean, default: undefined },
        ignoreNonKeyboardFocus: { type: Boolean, default: false },
      },
      setup(props, { slots }) {
        tooltipRootProps.push({ ignoreNonKeyboardFocus: props.ignoreNonKeyboardFocus });
        return () => slots.default?.();
      },
    }),
    TooltipTrigger: passthrough,
    TooltipPortal: passthrough,
    TooltipContent: (_props: Record<string, unknown>, { attrs, slots }: SetupContext) =>
      h("div", { class: attrs.class, "aria-label": attrs["aria-label"] }, slots.default?.()),
    TooltipArrow: () => h("span", { class: "app-tooltip-arrow" }),
  };
});

import AppTooltip from "@/components/AppTooltip.vue";

describe("AppTooltip", () => {
  afterEach(() => {
    tooltipRootProps.length = 0;
    vi.clearAllMocks();
  });

  it("ignores non-keyboard focus so programmatic focus restoration does not open the tooltip", async () => {
    const app = createSSRApp({
      render: () =>
        h(
          AppTooltip,
          { text: "Switch project", shortcut: ["Ctrl", "K"] },
          { default: () => h("button", { type: "button" }, "Open") },
        ),
    });
    await renderToString(app);
    expect(tooltipRootProps).toEqual([{ ignoreNonKeyboardFocus: true }]);
  });

  it("renders plain text without shortcut chips when shortcut is omitted or cancelled", async () => {
    for (const shortcut of [undefined, "", [], ["", "  "]]) {
      const app = createSSRApp({
        render: () =>
          h(
            AppTooltip,
            { text: "Switch project", shortcut },
            { default: () => h("button", { type: "button" }, "Open") },
          ),
      });
      const html = await renderToString(app);
      expect(html).toContain("Switch project");
      expect(html).not.toContain("<kbd");
      expect(html).not.toContain("app-tooltip-shortcut-row");
    }
  });

  it("renders lightweight kbd keycaps when shortcut string or array is provided", async () => {
    const arrayApp = createSSRApp({
      render: () =>
        h(
          AppTooltip,
          { text: "Switch project", shortcut: ["Ctrl", "K"] },
          { default: () => h("button", { type: "button" }, "Open") },
        ),
    });
    const arrayHtml = await renderToString(arrayApp);
    expect(arrayHtml).toContain("Switch project");
    expect(arrayHtml).toContain('class="app-tooltip-kbd"');
    expect(arrayHtml).toContain(">Ctrl</kbd>");
    expect(arrayHtml).toContain(">K</kbd>");

    const stringApp = createSSRApp({
      render: () =>
        h(
          AppTooltip,
          { text: "Help", shortcut: "⌘/" },
          { default: () => h("button", { type: "button" }, "Help") },
        ),
    });
    const stringHtml = await renderToString(stringApp);
    expect(stringHtml).toContain("Help");
    expect(stringHtml).toContain(">⌘/</kbd>");
  });

  it("passes through slot content without tooltip markup when text and shortcut are empty", async () => {
    const app = createSSRApp({
      render: () =>
        h(
          AppTooltip,
          { text: "", shortcut: [] },
          { default: () => h("button", { type: "button" }, "Plain") },
        ),
    });
    const html = await renderToString(app);
    expect(html).toContain(">Plain</button>");
    expect(html).not.toContain("app-tooltip");
    expect(html).not.toContain("<kbd");
  });
});
