import { afterEach, expect, it, vi } from "vitest";
import { h, inject, provide, toRef, type InjectionKey, type Ref, type SetupContext } from "vue";

import AppMenu from "@/components/AppMenu.vue";
import { dispatch, findNodes, mountComponent, textContent } from "../fixtures/componentRenderer";

vi.mock("@/components/AppDialog.vue", () => ({ default: () => null }));
vi.mock("@/stores/preferences", () => ({
  usePreferencesStore: () => ({ theme: "system", loading: false, saving: false }),
}));
vi.mock("@/stores/toasts", () => ({ useToastsStore: () => ({}) }));
vi.mock("vue-router", () => ({ useRoute: () => ({}), useRouter: () => ({ push: vi.fn() }) }));
vi.mock("reka-ui", () => {
  const isOpen: InjectionKey<Ref<boolean>> = Symbol("menu open");
  const renderSlot = (_props: unknown, { slots }: SetupContext) => slots.default?.();
  return {
    DropdownMenuRoot: {
      props: { open: { type: Boolean, required: true }, modal: Boolean },
      emits: ["update:open"],
      setup(props: { open: boolean }, { slots }: SetupContext) {
        provide(isOpen, toRef(props, "open"));
        return () => slots.default?.();
      },
    },
    DropdownMenuTrigger: renderSlot,
    DropdownMenuPortal: renderSlot,
    DropdownMenuContent: {
      setup(_props: unknown, { slots }: SetupContext) {
        const open = inject(isOpen);
        return () => (open?.value ? h("div", { role: "menu" }, slots.default?.()) : null);
      },
    },
    DropdownMenuItem: {
      props: { asChild: Boolean },
      emits: ["select"],
      setup(props: { asChild: boolean }, { slots, emit }: SetupContext) {
        return () =>
          props.asChild
            ? slots.default?.()
            : h("button", { role: "menuitem", onClick: () => emit("select") }, slots.default?.());
      },
    },
  };
});

afterEach(() => vi.unstubAllGlobals());

it.each(["Android", "browser", "desktop"] as const)(
  "shows and invokes the server switch action only in the Android shell (%s)",
  async (platform) => {
    const openServerSwitcher = vi.fn();
    vi.stubGlobal("window", {
      ...(platform !== "browser" && { __confluaAndroidShell: { openServerSwitcher } }),
      ...(platform === "desktop" && { pywebview: {} }),
    });
    const { root, unmount } = mountComponent(AppMenu);
    try {
      const [trigger] = findNodes(
        root,
        (target) => target.props["aria-label"] === "Application menu",
      );
      await dispatch(trigger, "onPointerenter", { pointerType: "mouse" });
      const menu = () => findNodes(root, (target) => target.props.role === "menu");
      expect(menu()).toHaveLength(1);
      const items = findNodes(root, (target) => target.props.role === "menuitem");
      expect(items.map(textContent)).toContain("Settings");
      const switchItems = items.filter((target) => textContent(target) === "Switch server");
      if (platform === "Android") {
        expect(switchItems).toHaveLength(1);
        await dispatch(switchItems[0], "onClick");
        expect(openServerSwitcher.mock.calls).toEqual([[]]);
        expect(menu()).toHaveLength(0);
      } else {
        expect(switchItems).toHaveLength(0);
        expect(openServerSwitcher).not.toHaveBeenCalled();
      }
    } finally {
      unmount();
    }
  },
);
