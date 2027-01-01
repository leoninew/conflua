import { afterEach, describe, expect, it, vi } from "vitest";
import { createSSRApp, h, type SetupContext } from "vue";
import { renderToString } from "vue/server-renderer";

const captured = vi.hoisted(() => ({
  onInteractOutside: null as ((event: Event) => void) | null,
  onEscapeKeyDown: null as ((event: Event) => void) | null,
}));

vi.mock("reka-ui", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  const passthrough = (_props: Record<string, unknown>, { slots }: SetupContext) =>
    slots.default?.();
  return {
    ...actual,
    DialogRoot: passthrough,
    DialogTrigger: passthrough,
    DialogPortal: passthrough,
    DialogOverlay: () => null,
    DialogClose: passthrough,
    DialogTitle: passthrough,
    DialogContent: (_props: Record<string, unknown>, { attrs, slots }: SetupContext) => {
      captured.onInteractOutside =
        typeof attrs.onInteractOutside === "function"
          ? (attrs.onInteractOutside as (event: Event) => void)
          : null;
      captured.onEscapeKeyDown =
        typeof attrs.onEscapeKeyDown === "function"
          ? (attrs.onEscapeKeyDown as (event: Event) => void)
          : null;
      return h("div", attrs, slots.default?.());
    },
  };
});

import AppDialog from "@/components/AppDialog.vue";
import { createAppI18n } from "@/i18n";
import { markContextMenuDismissEvent, resetContextMenuForTest } from "@/services/contextMenu";

describe("AppDialog context menu dismiss guards", () => {
  afterEach(() => {
    captured.onInteractOutside = null;
    captured.onEscapeKeyDown = null;
    resetContextMenuForTest();
  });

  it("prevents closing on interactOutside and escapeKeyDown for events already consumed by context menu", async () => {
    const app = createSSRApp({
      render: () => h(AppDialog, { open: true, title: "Dialog", busy: false }),
    });
    app.use(createAppI18n("zh-CN"));
    await renderToString(app);

    expect(captured.onInteractOutside).toBeTypeOf("function");
    expect(captured.onEscapeKeyDown).toBeTypeOf("function");
    const onInteractOutside = captured.onInteractOutside!;
    const onEscapeKeyDown = captured.onEscapeKeyDown!;

    // Raw outside pointerdown already consumed & marked before context menu closed
    const rawPointerDown = { target: { closest: () => null } } as unknown as Event;
    markContextMenuDismissEvent(rawPointerDown);
    const wrappedInteractOutside = {
      target: { closest: () => null },
      detail: { originalEvent: rawPointerDown },
      preventDefault: vi.fn(),
    } as unknown as Event & { preventDefault: ReturnType<typeof vi.fn> };
    onInteractOutside(wrappedInteractOutside);
    expect(wrappedInteractOutside.preventDefault).toHaveBeenCalledTimes(1);

    // Escape already consumed & marked
    const markedEscape = {
      preventDefault: vi.fn(),
    } as unknown as Event & { preventDefault: ReturnType<typeof vi.fn> };
    markContextMenuDismissEvent(markedEscape);
    onEscapeKeyDown(markedEscape);
    expect(markedEscape.preventDefault).toHaveBeenCalledTimes(1);

    // Unmarked outside click / Escape still closes dialog normally
    const normalInteractOutside = {
      target: { closest: () => null },
      detail: { originalEvent: { target: { closest: () => null } } },
      preventDefault: vi.fn(),
    } as unknown as Event & { preventDefault: ReturnType<typeof vi.fn> };
    onInteractOutside(normalInteractOutside);
    expect(normalInteractOutside.preventDefault).not.toHaveBeenCalled();

    const normalEscape = {
      preventDefault: vi.fn(),
    } as unknown as Event & { preventDefault: ReturnType<typeof vi.fn> };
    onEscapeKeyDown(normalEscape);
    expect(normalEscape.preventDefault).not.toHaveBeenCalled();
  });
});
