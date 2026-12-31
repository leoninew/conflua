import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createRenderer, createSSRApp, h, ssrContextKey, type SetupContext } from "vue";
import { renderToString } from "vue/server-renderer";

import { createAppI18n } from "@/i18n";
import { taskFixture } from "../../fixtures/task";

vi.mock("@/components/AppTooltip.vue", () => ({
  default: {
    name: "AppTooltip",
    props: {
      text: { type: String, default: undefined },
      shortcut: { type: [String, Array], default: undefined },
    },
    setup(_props: Record<string, unknown>, { slots }: SetupContext) {
      return () => slots.default?.();
    },
  },
}));

vi.mock("reka-ui", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  const passthrough = (_props: Record<string, unknown>, { slots }: SetupContext) =>
    slots.default?.();

  return {
    ...actual,
    DropdownMenuContent: passthrough,
    DropdownMenuItem: passthrough,
    DropdownMenuPortal: passthrough,
    DropdownMenuRoot: passthrough,
    DropdownMenuTrigger: passthrough,
  };
});

import TaskDetails from "@/domains/room/TaskDetails.vue";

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
    createElement: (tag): MockNode => ({ tag, props: {}, parent: null, children: [] }),
    createText: (): MockNode => ({ tag: "#text", props: {}, parent: null, children: [] }),
    createComment: (): MockNode => ({ tag: "#comment", props: {}, parent: null, children: [] }),
    setText: () => undefined,
    setElementText: () => undefined,
    parentNode: (node) => node.parent,
    nextSibling: (node) => {
      const parent = node.parent;
      if (!parent) {
        return null;
      }
      const index = parent.children.indexOf(node);
      return index >= 0 && index + 1 < parent.children.length ? parent.children[index + 1] : null;
    },
  });
}

describe("TaskDetails title, prerequisites, and drawer close label", () => {
  beforeEach(() => {
    setActivePinia(createPinia());
  });

  afterEach(() => {
    vi.unstubAllGlobals();
    vi.clearAllMocks();
  });

  it("renders full long task title without truncation and displays prerequisites with status", async () => {
    const longTitle =
      "T4: 修复桌面端和移动端任务列表、卡片排版、归档详情重复标题以及前置依赖跳转交互的完整标题验证";
    const depDone = taskFixture(1, {
      id: "task-1",
      title: "完成接口契约",
      status: "done",
    });
    const depRunning = taskFixture(2, {
      id: "task-2",
      title: "更新样式变量",
      status: "in_progress",
    });
    const current = taskFixture(4, {
      id: "task-4",
      title: longTitle,
      status: "todo",
      dependsOnTaskIds: [depDone.id, depRunning.id, "missing-id"],
    });

    const app = createSSRApp({
      render: () =>
        h(TaskDetails, {
          task: current,
          tasks: [depDone, depRunning, current],
          members: [],
          saving: false,
          nameMaxLength: 16,
        }),
    });
    app.use(createPinia());
    app.use(createAppI18n("zh-CN"));
    const html = await renderToString(app);

    expect(html).toContain(longTitle);
    expect(html).toMatch(/<h3[^>]*>前置依赖<\/h3>/);
    expect(html).toContain("T1");
    expect(html).toContain("完成接口契约");
    expect(html).toContain("已完成");
    expect(html).toContain("T2");
    expect(html).toContain("更新样式变量");
    expect(html).toContain("进行中");
    expect(html).toContain("Tmissing-id");
  });

  it("emits selectTask when clicking an existing prerequisite and hides prerequisites when empty", async () => {
    const dep = taskFixture(1, {
      id: "task-1",
      title: "Prerequisite task",
      status: "done",
    });
    const current = taskFixture(2, {
      id: "task-2",
      title: "Follow-up task",
      dependsOnTaskIds: [dep.id, "missing-task"],
    });
    const onSelectTask = vi.fn();
    let setupState:
      | {
          dependencyItems?: Array<{ id: string; task?: unknown; seqLabel: string }>;
          selectDependency?: (taskId: string) => void;
        }
      | undefined;

    const TaskDetailsForMount = {
      ...TaskDetails,
      ssrRender: undefined,
      render: () => h("div"),
    } as unknown as typeof TaskDetails;

    const renderer = createMockRenderer();
    const container: MockNode = { tag: "root", props: {}, parent: null, children: [] };

    const app = renderer.createApp({
      render: () =>
        h(TaskDetailsForMount, {
          task: current,
          tasks: [dep, current],
          members: [],
          saving: false,
          onSelectTask,
          onVnodeMounted: (vnode) => {
            setupState = (vnode.component as unknown as { setupState?: typeof setupState })
              ?.setupState;
          },
        }),
    });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(createPinia());
    app.use(createAppI18n("en"));
    app.mount(container);

    expect(setupState?.dependencyItems).toHaveLength(2);
    expect(setupState?.dependencyItems?.[0]?.seqLabel).toBe("T1");
    expect(setupState?.dependencyItems?.[0]?.task).toEqual(dep);
    expect(setupState?.dependencyItems?.[1]?.task).toBeUndefined();

    setupState?.selectDependency?.("task-1");
    setupState?.selectDependency?.("missing-task");
    expect(onSelectTask).toHaveBeenCalledOnce();
    expect(onSelectTask).toHaveBeenCalledWith("task-1");
    app.unmount();

    const noDepApp = createSSRApp({
      render: () =>
        h(TaskDetails, {
          task: dep,
          tasks: [dep],
          members: [],
          saving: false,
        }),
    });
    noDepApp.use(createPinia());
    noDepApp.use(createAppI18n("en"));
    const noDepHtml = await renderToString(noDepApp);
    expect(noDepHtml).not.toContain("task-detail-dependencies");
  });

  it("uses common.close aria-label in drawer or mobile mode and collapseRight on desktop", async () => {
    const renderCloseHtml = async (drawer: boolean, locale: "zh-CN" | "en") => {
      const app = createSSRApp({
        render: () =>
          h(TaskDetails, {
            drawer,
            tasks: [],
            members: [],
            saving: false,
          }),
      });
      app.use(createPinia());
      app.use(createAppI18n(locale));
      return renderToString(app);
    };

    const desktopHtml = await renderCloseHtml(false, "zh-CN");
    expect(desktopHtml).toContain('aria-label="折叠右侧面板"');

    const drawerZhHtml = await renderCloseHtml(true, "zh-CN");
    expect(drawerZhHtml).toContain('aria-label="关闭"');
    expect(drawerZhHtml).not.toContain('aria-label="折叠右侧面板"');

    const drawerEnHtml = await renderCloseHtml(true, "en");
    expect(drawerEnHtml).toContain('aria-label="Close"');

    vi.stubGlobal("window", {
      matchMedia: (query: string) => ({
        matches: query.includes("720px"),
        media: query,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      }),
    });
    const mobileHtml = await renderCloseHtml(false, "zh-CN");
    expect(mobileHtml).toContain('aria-label="关闭"');
  });
});
