import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  createRenderer,
  createSSRApp,
  h,
  nextTick,
  ssrContextKey,
  type Component,
  type SetupContext,
} from "vue";
import { renderToString } from "vue/server-renderer";

vi.mock("reka-ui", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  const passthrough = (_props: Record<string, unknown>, { slots }: SetupContext) =>
    slots.default?.();
  return {
    ...actual,
    PopoverRoot: passthrough,
    PopoverTrigger: passthrough,
    PopoverPortal: passthrough,
    PopoverContent: (_props: Record<string, unknown>, { attrs, slots }: SetupContext) =>
      h("div", { role: "dialog", ...attrs }, slots.default?.()),
  };
});

import DirectModelPicker from "@/domains/direct/DirectModelPicker.vue";
import type { DirectModelSelection } from "@/domains/direct/directModelSelection";
import { createAppI18n } from "@/i18n";
import type { AgentRuntime, SessionModelOption } from "@/services/roomApi";
import { useRuntimeModelsStore } from "@/stores/runtimeModels";

interface MockNode {
  tag: string;
  parent: MockNode | null;
  children: MockNode[];
}

function mountPicker(
  selection: DirectModelSelection,
  extraProps: Record<string, unknown> = {},
  listeners: Record<string, unknown> = {},
) {
  const renderer = createRenderer<MockNode, MockNode>({
    patchProp: () => undefined,
    insert: (child, parent) => {
      child.parent = parent;
      parent.children.push(child);
    },
    remove: () => undefined,
    createElement: (tag): MockNode => ({ tag, parent: null, children: [] }),
    createText: (): MockNode => ({ tag: "#text", parent: null, children: [] }),
    createComment: (): MockNode => ({ tag: "#comment", parent: null, children: [] }),
    setText: () => undefined,
    setElementText: () => undefined,
    parentNode: (node) => node.parent,
    nextSibling: () => null,
  });

  let exposed: InstanceType<typeof DirectModelPicker> | null = null;
  const PickerMount = {
    ...DirectModelPicker,
    ssrRender: undefined,
    render: () => null,
  } as unknown as Component;

  const pinia = createPinia();
  setActivePinia(pinia);
  const modelsStore = useRuntimeModelsStore(pinia);

  const app = renderer.createApp({
    setup: () => () =>
      h(PickerMount, {
        modelValue: selection,
        ...extraProps,
        ...listeners,
        ref: (instance: unknown) => {
          exposed = instance as InstanceType<typeof DirectModelPicker> | null;
        },
      }),
  });
  app.provide(ssrContextKey, { modules: new Set() });
  app.use(pinia);
  app.use(createAppI18n("zh-CN"));
  app.mount({ tag: "root", parent: null, children: [] });

  return { app, modelsStore, exposed: exposed! };
}

describe("DirectModelPicker", () => {
  beforeEach(() => {
    setActivePinia(createPinia());
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("renders trigger and popover with all four runtimes, models, and reasoning efforts", async () => {
    const pinia = createPinia();
    setActivePinia(pinia);
    const modelsStore = useRuntimeModelsStore(pinia);
    const claudeModels: SessionModelOption[] = [
      {
        id: "c1",
        model: "claude-sonnet-4-6",
        displayName: "Claude Sonnet 4.6",
        description: "",
        defaultReasoningEffort: "high",
        supportedReasoningEfforts: ["low", "medium", "high"],
      },
    ];
    vi.spyOn(modelsStore, "getCached").mockImplementation((rt: AgentRuntime) =>
      rt === "claude" ? claudeModels : [],
    );

    const app = createSSRApp({
      render: () =>
        h(DirectModelPicker, {
          modelValue: { runtime: "claude", model: "claude-sonnet-4-6", reasoningEffort: "high" },
        }),
    });
    app.use(pinia);
    app.use(createAppI18n("zh-CN"));
    const html = await renderToString(app);

    expect(html).toContain('data-testid="direct-model-picker-trigger"');
    expect(html).toContain("claude-sonnet-4-6");
    expect(html).toContain("high");
    expect(html).toContain('data-runtime="codex"');
    expect(html).toContain('data-runtime="antigravity"');
    expect(html).toContain('data-runtime="grok"');
    expect(html).toContain('data-runtime="claude"');
    expect(html).toContain('data-effort="medium"');
  });

  it("auto-selects first available runtime default on empty channel and allows switching from unavailable runtime", async () => {
    const updates: DirectModelSelection[] = [];
    const selects: DirectModelSelection[] = [];
    const availabilityEvents: Array<[boolean, boolean]> = [];

    const mounted = mountPicker(
      { runtime: "codex", model: "", reasoningEffort: "" },
      {},
      {
        "onUpdate:modelValue": (val: DirectModelSelection) => updates.push(val),
        onSelect: (val: DirectModelSelection) => selects.push(val),
        onAvailabilityChange: (hasAny: boolean, checked: boolean) =>
          availabilityEvents.push([hasAny, checked]),
      },
    );
    try {
      vi.spyOn(mounted.modelsStore, "load").mockImplementation(async (runtime: AgentRuntime) => {
        if (runtime === "claude") {
          return [
            {
              id: "c1",
              model: "claude-sonnet-4-6",
              displayName: "Claude Sonnet",
              description: "",
              defaultReasoningEffort: "medium",
              supportedReasoningEfforts: ["low", "medium", "high"],
            },
          ];
        }
        if (runtime === "grok") {
          return [
            {
              id: "g1",
              model: "grok-4",
              displayName: "Grok 4",
              description: "",
              supportedReasoningEfforts: [],
            },
          ];
        }
        throw new Error("CLI missing");
      });

      await mounted.exposed.refreshAll(true);
      await nextTick();

      expect(mounted.exposed.availability.codex).toBe("unavailable");
      expect(mounted.exposed.availability.grok).toBe("available");
      expect(mounted.exposed.availability.claude).toBe("available");
      expect(mounted.exposed.hasAnyAvailable).toBe(true);
      expect(mounted.exposed.allChecked).toBe(true);
      // Picks first available runtime in registry order (grok before claude)
      expect(updates[0]).toEqual({ runtime: "grok", model: "grok-4", reasoningEffort: "" });

      // User can switch freely to claude and pick claude-sonnet-4-6
      mounted.exposed.chooseRuntime("claude");
      await nextTick();
      mounted.exposed.chooseModel("claude-sonnet-4-6");
      expect(selects.at(-1)).toEqual({
        runtime: "claude",
        model: "claude-sonnet-4-6",
        reasoningEffort: "high",
      });
      expect(availabilityEvents.at(-1)).toEqual([true, true]);
    } finally {
      mounted.app.unmount();
    }
  });

  it("reports unavailable state when all runtimes fail and disables switching while streaming", async () => {
    const navigateSettings = vi.fn();
    const mounted = mountPicker(
      { runtime: "codex", model: "gpt-5.4", reasoningEffort: "high" },
      {},
      { onNavigateSettings: navigateSettings },
    );
    try {
      vi.spyOn(mounted.modelsStore, "load").mockRejectedValue(new Error("missing"));
      await mounted.exposed.refreshAll(true);
      await nextTick();

      expect(mounted.exposed.allChecked).toBe(true);
      expect(mounted.exposed.hasAnyAvailable).toBe(false);
    } finally {
      mounted.app.unmount();
    }

    const pinia = createPinia();
    setActivePinia(pinia);
    const streamingApp = createSSRApp({
      render: () =>
        h(DirectModelPicker, {
          modelValue: { runtime: "claude", model: "claude-sonnet-4-6", reasoningEffort: "high" },
          streaming: true,
        }),
    });
    streamingApp.use(pinia);
    streamingApp.use(createAppI18n("zh-CN"));
    const html = await renderToString(streamingApp);
    expect(html).toContain("disabled");
    expect(html).toContain("生成中暂不支持切换智能体或模型");
  });
});
