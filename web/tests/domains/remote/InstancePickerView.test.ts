import { afterEach, expect, it, vi } from "vitest";

import InstancePickerView from "@/domains/remote/InstancePickerView.vue";
import { dispatch, findNodes, mountComponent, textContent } from "../../fixtures/componentRenderer";

vi.mock("vue-router", () => ({ useRouter: () => ({}) }));
vi.mock("@/domains/remote/RemoteInstancePicker.vue", () => ({
  default: { render: () => null },
}));

afterEach(() => vi.unstubAllGlobals());

it.each(["android", "browser", "desktop"])(
  "gates the native switch shortcut in %s",
  async (shell) => {
    const openServerSwitcher = vi.fn();
    vi.stubGlobal("window", {
      ...(shell !== "browser" ? { __confluaAndroidShell: { openServerSwitcher } } : {}),
      ...(shell === "desktop" ? { pywebview: {} } : {}),
    });
    const { root, unmount } = mountComponent(InstancePickerView);
    try {
      const shortcuts = findNodes(
        root,
        (node) => node.tag === "button" && textContent(node).trim() === "Switch server",
      );
      expect(shortcuts).toHaveLength(shell === "android" ? 1 : 0);
      if (shell === "android") {
        await dispatch(shortcuts[0], "onClick");
        expect(openServerSwitcher.mock.calls).toEqual([[]]);
      }
    } finally {
      unmount();
    }
  },
);
