import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createRenderer, h, nextTick, ref, ssrContextKey, type Component, type VNode } from "vue";

import TaskDagView from "@/domains/room/TaskDagView.vue";
import { createAppI18n } from "@/i18n";
import {
  resetContextMenuForTest,
  useContextMenu,
  type ContextMenuActionItem,
  type ContextMenuSubmenuItem,
} from "@/services/contextMenu";
import { useToastsStore } from "@/stores/toasts";
import * as clipboardModule from "@/utils/clipboard";
import { taskFixture } from "../../fixtures/task";

function stubViewport(mobile: boolean): void {
  vi.stubGlobal("window", {
    matchMedia: (query: string) => ({
      matches: query.includes("720px") ? mobile : false,
      media: query,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    }),
    innerWidth: mobile ? 390 : 1280,
  });
}

function mountDagView(props: Record<string, unknown>) {
  type MockNode = { tag: string; parent: MockNode | null; children: MockNode[] };
  const makeNode = (tag: string): MockNode => ({ tag, parent: null, children: [] });
  const renderer = createRenderer<MockNode, MockNode>({
    createElement: (tag) => makeNode(tag),
    createText: () => makeNode("#text"),
    createComment: () => makeNode("#comment"),
    setText: () => undefined,
    setElementText: () => undefined,
    insert: (child, parent) => {
      child.parent = parent;
      parent.children.push(child);
    },
    remove: (child) => {
      if (child.parent) {
        const idx = child.parent.children.indexOf(child);
        if (idx >= 0) {
          child.parent.children.splice(idx, 1);
        }
        child.parent = null;
      }
    },
    parentNode: (node) => node.parent,
    nextSibling: () => null,
    patchProp: () => undefined,
  });

  let setupState!: {
    dagLayout: { nodes: Array<{ id: string; x: number; y: number }> };
    handleTaskContextMenu: (task: ReturnType<typeof taskFixture>, event: MouseEvent) => void;
    handleCanvasContextMenu: (event: MouseEvent) => void;
    onGroupPointerDown: (event: PointerEvent) => void;
    onNodePointerDownWithIsolation: (
      node: { id: string; x: number; y: number },
      event: PointerEvent,
    ) => void;
  };

  const Wrapper = {
    ...TaskDagView,
    ssrRender: undefined,
    render() {
      return h("div");
    },
  } as unknown as Component;

  const app = renderer.createApp({
    render: () =>
      h(Wrapper, {
        ...props,
        onVnodeMounted: (vnode: VNode) => {
          setupState = (vnode.component as unknown as { setupState: typeof setupState }).setupState;
        },
      }),
  });
  const pinia = createPinia();
  setActivePinia(pinia);
  app.provide(ssrContextKey, { modules: new Set() });
  app.use(pinia);
  app.use(createAppI18n("en"));
  app.mount(makeNode("root"));
  return { setupState, unmount: () => app.unmount() };
}

describe("TaskDagView context menus and pointer isolation", () => {
  beforeEach(() => {
    stubViewport(false);
    resetContextMenuForTest();
  });

  afterEach(() => {
    resetContextMenuForTest();
    vi.unstubAllGlobals();
  });

  it("opens shared task menu for nodes without selecting and opens canvas menu on blank area only", async () => {
    const parent = taskFixture(1, { id: "p-1", status: "in_progress", sourceMessageSeq: 8 });
    const child = taskFixture(2, { id: "c-1", parentTaskId: "p-1", status: "todo" });
    const onSelect = vi.fn();
    const onCreate = vi.fn();
    const onUpdateStatus = vi.fn();
    const readonlyRef = ref(false);

    const mounted = mountDagView({
      tasks: [parent, child],
      members: [],
      statusFilter: "all",
      readonly: readonlyRef.value,
      saving: false,
      onSelect,
      onCreate,
      onUpdateStatus,
    });
    const ctx = useContextMenu();

    try {
      // Right-clicking a node opens the shared task menu without selecting
      mounted.setupState.handleTaskContextMenu(child, {
        clientX: 150,
        clientY: 120,
        currentTarget: null,
        preventDefault: vi.fn(),
        stopPropagation: vi.fn(),
      } as unknown as MouseEvent);
      expect(ctx.state.open).toBe(true);
      expect(onSelect).not.toHaveBeenCalled();

      const statusSubmenu = ctx.state.items.find(
        (item): item is ContextMenuSubmenuItem =>
          item.kind === "submenu" && item.id === "task-change-status",
      )!;
      const blockedItem = statusSubmenu.items.find(
        (item): item is ContextMenuActionItem =>
          item.kind !== "separator" && item.id === "task-status-blocked",
      )!;
      blockedItem.onSelect();
      expect(onUpdateStatus).toHaveBeenCalledWith("c-1", "blocked");

      const toasts = useToastsStore();
      const copySpy = vi.spyOn(clipboardModule, "copyText").mockResolvedValueOnce(undefined);
      const copyIdItem = ctx.state.items.find(
        (item): item is ContextMenuActionItem =>
          item.kind !== "separator" && item.id === "task-copy-id",
      )!;
      await copyIdItem.onSelect();
      expect(copySpy).toHaveBeenCalledWith("T2");
      expect(toasts.items.some((item) => item.message.key === "tasks.idCopied")).toBe(true);
      copySpy.mockRestore();

      // Canvas blank area opens create / fitView / resetLayout / zoomIn / zoomOut without highlighting viewport
      resetContextMenuForTest();
      const viewportClassAdd = vi.fn();
      const fakeViewportEl = {
        classList: { add: viewportClassAdd, remove: vi.fn() },
        getBoundingClientRect: () => ({
          left: 0,
          top: 0,
          right: 900,
          bottom: 700,
          width: 900,
          height: 700,
        }),
      } as unknown as HTMLElement;
      mounted.setupState.handleCanvasContextMenu({
        clientX: 300,
        clientY: 200,
        currentTarget: fakeViewportEl,
        target: null,
        preventDefault: vi.fn(),
        stopPropagation: vi.fn(),
      } as unknown as MouseEvent);
      expect(ctx.state.open).toBe(true);
      expect(ctx.state.targetEl).toBeNull();
      expect(viewportClassAdd).not.toHaveBeenCalled();
      const canvasItems = ctx.state.items.filter(
        (item): item is ContextMenuActionItem => item.kind !== "separator",
      );
      expect(canvasItems.map((item) => item.id)).toEqual([
        "dag-create-task",
        "dag-fit-view",
        "dag-reset-layout",
        "dag-zoom-in",
        "dag-zoom-out",
      ]);
      canvasItems.find((item) => item.id === "dag-create-task")!.onSelect();
      expect(onCreate).toHaveBeenCalledOnce();

      // Right-clicking inside a node / group header / controls is ignored by canvas handler
      class MockNode {
        parentElement: MockElement | null = null;
      }
      class MockElement extends MockNode {
        closest(selector: string) {
          return selector.includes(".task-dag-node") ? this : null;
        }
      }
      vi.stubGlobal("Node", MockNode);
      vi.stubGlobal("Element", MockElement);

      resetContextMenuForTest();
      mounted.setupState.handleCanvasContextMenu({
        clientX: 100,
        clientY: 100,
        target: new MockElement(),
        preventDefault: vi.fn(),
        stopPropagation: vi.fn(),
      } as unknown as MouseEvent);
      expect(ctx.state.open).toBe(false);

      // Right button pointerdown on group header or node does NOT stopPropagation
      const rightStop = vi.fn();
      mounted.setupState.onGroupPointerDown({
        button: 2,
        stopPropagation: rightStop,
      } as unknown as PointerEvent);
      expect(rightStop).not.toHaveBeenCalled();

      const leftStop = vi.fn();
      mounted.setupState.onGroupPointerDown({
        button: 0,
        stopPropagation: leftStop,
      } as unknown as PointerEvent);
      expect(leftStop).toHaveBeenCalledOnce();

      const nodeRightStop = vi.fn();
      mounted.setupState.onNodePointerDownWithIsolation(mounted.setupState.dagLayout.nodes[0]!, {
        button: 2,
        pointerId: 1,
        clientX: 0,
        clientY: 0,
        currentTarget: null,
        stopPropagation: nodeRightStop,
      } as unknown as PointerEvent);
      expect(nodeRightStop).not.toHaveBeenCalled();
    } finally {
      mounted.unmount();
    }

    // Readonly canvas hides create and resetLayout
    const readonlyMounted = mountDagView({
      tasks: [parent, child],
      members: [],
      statusFilter: "all",
      readonly: true,
      saving: false,
    });
    try {
      resetContextMenuForTest();
      readonlyMounted.setupState.handleCanvasContextMenu({
        clientX: 250,
        clientY: 180,
        target: null,
        preventDefault: vi.fn(),
        stopPropagation: vi.fn(),
      } as unknown as MouseEvent);
      await nextTick();
      expect(
        ctx.state.items.filter((item) => item.kind !== "separator").map((item) => item.id),
      ).toEqual(["dag-fit-view", "dag-zoom-in", "dag-zoom-out"]);
    } finally {
      readonlyMounted.unmount();
    }

    // Mobile skips DAG context menu
    stubViewport(true);
    const mobileMounted = mountDagView({
      tasks: [parent, child],
      members: [],
      statusFilter: "all",
      readonly: false,
      saving: false,
    });
    try {
      resetContextMenuForTest();
      const preventMobile = vi.fn();
      mobileMounted.setupState.handleCanvasContextMenu({
        clientX: 50,
        clientY: 50,
        target: null,
        preventDefault: preventMobile,
        stopPropagation: vi.fn(),
      } as unknown as MouseEvent);
      expect(ctx.state.open).toBe(false);
      expect(preventMobile).not.toHaveBeenCalled();
    } finally {
      mobileMounted.unmount();
    }
  });
});
