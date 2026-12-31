import { describe, expect, it, vi } from "vitest";
import {
  computed,
  createRenderer,
  createSSRApp,
  h,
  nextTick,
  ref,
  ssrContextKey,
  type SetupContext,
} from "vue";
import { renderToString } from "vue/server-renderer";

vi.mock("reka-ui", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  const passthrough = (_props: Record<string, unknown>, { slots }: SetupContext) =>
    slots.default?.();

  return {
    ...actual,
    SelectRoot: passthrough,
    SelectTrigger: (_props: Record<string, unknown>, { attrs, slots }: SetupContext) =>
      h("button", { type: "button", ...attrs }, slots.default?.()),
    SelectValue: (props: { placeholder?: string }, { slots }: SetupContext) =>
      h(
        "span",
        { class: "mock-select-value" },
        slots.default ? slots.default() : (props.placeholder ?? ""),
      ),
    SelectIcon: passthrough,
    SelectPortal: () => null,
    SelectContent: passthrough,
    SelectViewport: passthrough,
    SelectItem: passthrough,
    SelectItemText: passthrough,
    SelectItemIndicator: passthrough,
  };
});

import AppSelect from "@/components/AppSelect.vue";
import { createAppI18n } from "@/i18n";

interface MockNode {
  tag: string;
  parent: MockNode | null;
  children: MockNode[];
}

const testRenderer = createRenderer<MockNode, MockNode>({
  patchProp: () => undefined,
  insert(child, parent, anchor) {
    child.parent = parent;
    if (anchor) {
      const index = parent.children.indexOf(anchor);
      if (index !== -1) {
        parent.children.splice(index, 0, child);
        return;
      }
    }
    parent.children.push(child);
  },
  remove(child) {
    const parent = child.parent;
    if (parent) {
      const index = parent.children.indexOf(child);
      if (index !== -1) {
        parent.children.splice(index, 1);
      }
      child.parent = null;
    }
  },
  createElement: (tag): MockNode => ({ tag, parent: null, children: [] }),
  createText: (): MockNode => ({ tag: "#text", parent: null, children: [] }),
  createComment: (): MockNode => ({ tag: "#comment", parent: null, children: [] }),
  setText: () => undefined,
  setElementText: () => undefined,
  parentNode: (node) => node.parent,
  nextSibling(node) {
    const parent = node.parent;
    if (!parent) {
      return null;
    }
    const index = parent.children.indexOf(node);
    return index >= 0 && index + 1 < parent.children.length ? parent.children[index + 1] : null;
  },
});

const AppSelectForMount = {
  ...AppSelect,
  render: () => null,
} as unknown as typeof AppSelect;

describe("AppSelect", () => {
  it("renders the active option label in single-select mode and falls back to placeholder when empty", async () => {
    const enI18n = createAppI18n("en");
    const enApp = createSSRApp({
      render: () =>
        h(AppSelect, {
          id: "codex-permission",
          label: enI18n.global.t("settings.agentPermission"),
          placeholder: enI18n.global.t("settings.agentPermission"),
          options: [
            {
              value: "full-access",
              label: enI18n.global.t("settings.permissions.codex.fullAccess"),
            },
          ],
          modelValue: "full-access",
        }),
    });
    enApp.use(enI18n);
    const enHtml = await renderToString(enApp);
    expect(enHtml).toContain("Full access (default allow)");

    const zhI18n = createAppI18n("zh-CN");
    const zhApp = createSSRApp({
      render: () =>
        h(AppSelect, {
          id: "codex-permission",
          label: zhI18n.global.t("settings.agentPermission"),
          placeholder: zhI18n.global.t("settings.agentPermission"),
          options: [
            {
              value: "full-access",
              label: zhI18n.global.t("settings.permissions.codex.fullAccess"),
            },
          ],
          modelValue: "full-access",
        }),
    });
    zhApp.use(zhI18n);
    const zhHtml = await renderToString(zhApp);
    expect(zhHtml).toContain("默认放行（完全访问）");

    const emptyApp = createSSRApp({
      render: () =>
        h(AppSelect, {
          id: "codex-permission",
          label: zhI18n.global.t("settings.agentPermission"),
          placeholder: zhI18n.global.t("settings.agentPermission"),
          options: [
            {
              value: "full-access",
              label: zhI18n.global.t("settings.permissions.codex.fullAccess"),
            },
          ],
          modelValue: "",
        }),
    });
    emptyApp.use(zhI18n);
    const emptyHtml = await renderToString(emptyApp);
    expect(emptyHtml).toMatch(/<span class="mock-select-value"[^>]*>权限策略<\/span>/);
  });

  it("reactively updates selectedSingleLabel when locale switches without opening the dropdown", async () => {
    const i18n = createAppI18n("en");
    const selected = ref("full-access");
    const container: MockNode = { tag: "root", parent: null, children: [] };
    let exposed: { selectedSingleLabel: string } | null = null;

    const app = testRenderer.createApp({
      setup() {
        const options = computed(() => [
          { value: "full-access", label: i18n.global.t("settings.permissions.codex.fullAccess") },
          {
            value: "workspace-write",
            label: i18n.global.t("settings.permissions.codex.workspaceWrite"),
          },
        ]);
        return () =>
          h(AppSelectForMount, {
            ref: (instance: unknown) => {
              exposed = instance as { selectedSingleLabel: string } | null;
            },
            id: "codex-permission",
            label: i18n.global.t("settings.agentPermission"),
            placeholder: i18n.global.t("settings.agentPermission"),
            options: options.value,
            modelValue: selected.value,
            "onUpdate:modelValue": (value: string | string[]) => {
              selected.value = String(value);
            },
          });
      },
    });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(i18n);
    app.mount(container);

    if (!exposed) {
      throw new Error("Failed to capture AppSelect instance");
    }
    const select = exposed as { selectedSingleLabel: string };

    expect(select.selectedSingleLabel).toBe("Full access (default allow)");

    i18n.global.locale.value = "zh-CN";
    await nextTick();
    expect(select.selectedSingleLabel).toBe("默认放行（完全访问）");

    selected.value = "";
    await nextTick();
    expect(select.selectedSingleLabel).toBe("");

    app.unmount();
  });

  it("keeps multi-select placeholder when empty and displays selected tags when populated", async () => {
    const i18n = createAppI18n("en");
    const emptyApp = createSSRApp({
      render: () =>
        h(AppSelect, {
          id: "multi-select",
          label: "Models",
          placeholder: "Choose models",
          options: [
            { value: "m1", label: "Model One" },
            { value: "m2", label: "Model Two" },
          ],
          modelValue: [],
        }),
    });
    emptyApp.use(i18n);
    const emptyHtml = await renderToString(emptyApp);
    expect(emptyHtml).toContain("Choose models");

    const selectedApp = createSSRApp({
      render: () =>
        h(AppSelect, {
          id: "multi-select",
          label: "Models",
          placeholder: "Choose models",
          options: [
            { value: "m1", label: "Model One" },
            { value: "m2", label: "Model Two" },
          ],
          modelValue: ["m1"],
        }),
    });
    selectedApp.use(i18n);
    const selectedHtml = await renderToString(selectedApp);
    expect(selectedHtml).toContain("Model One");
  });
});
