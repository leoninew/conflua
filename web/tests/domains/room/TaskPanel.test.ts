import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  computed,
  createRenderer,
  createSSRApp,
  effectScope,
  h,
  nextTick,
  ref,
  ssrContextKey,
  type Component,
  type SetupContext,
  type VNode,
} from "vue";
import { renderToString } from "vue/server-renderer";

import { useRoomPanel } from "@/domains/room/useRoomPanel";
import { useRoomTasks } from "@/domains/room/useRoomTasks";
import { createAppI18n } from "@/i18n";
import {
  resetContextMenuForTest,
  useContextMenu,
  type ContextMenuActionItem,
  type ContextMenuSubmenuItem,
} from "@/services/contextMenu";
import type { Member } from "@/services/roomApi";
import * as taskApi from "@/services/taskApi";
import { useChannelTasks } from "@/stores/tasks";
import { useToastsStore } from "@/stores/toasts";
import * as clipboardModule from "@/utils/clipboard";
import { formatCompactDateTime, formatDateTime } from "@/utils/time";
import { taskFixture } from "../../fixtures/task";

vi.mock("reka-ui", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  const passthrough = (_props: Record<string, unknown>, { slots }: SetupContext) =>
    slots.default?.();

  return {
    ...actual,
    DropdownMenuContent: passthrough,
    DropdownMenuItem: passthrough,
    DropdownMenuPortal: passthrough,
    DropdownMenuRadioGroup: passthrough,
    DropdownMenuRadioItem: passthrough,
    DropdownMenuRoot: passthrough,
    DropdownMenuSeparator: () => null,
    DropdownMenuTrigger: passthrough,
  };
});

import TaskPanel from "@/domains/room/TaskPanel.vue";

const member: Member = {
  id: "m-dev",
  kind: "agent",
  sessionId: "s-dev",
  groupId: null,
  name: "开发",
  initials: "开",
  presence: "available",
  activity: "空闲",
  activitySource: "codex",
  observedAt: null,
  deletedAt: null,
};

function stubMobileViewport(matches: boolean): void {
  vi.stubGlobal("window", {
    matchMedia: (query: string) => ({
      matches: query.includes("720px") ? matches : false,
      media: query,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    }),
  });
}

async function renderTaskPanel(options: {
  tasks: ReturnType<typeof taskFixture>[];
  readonly?: boolean;
  locale?: "zh-CN" | "en";
}) {
  const app = createSSRApp({
    render: () =>
      h(TaskPanel, {
        readonly: options.readonly ?? false,
        tasks: options.tasks,
        members: [member],
        loading: false,
        saving: false,
      }),
  });
  app.use(createPinia());
  app.use(createAppI18n(options.locale ?? "zh-CN"));
  return renderToString(app);
}

describe("TaskPanel responsive layout and columns", () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    stubMobileViewport(false);
  });

  afterEach(() => {
    vi.unstubAllGlobals();
    vi.clearAllMocks();
  });

  it("renders explicit adaptive desktop colgroup widths including Actions and omits Actions when readonly", async () => {
    const tasks = [
      taskFixture(1, {
        title: "Desktop adaptive column task",
        assigneeMemberId: member.id,
        status: "in_progress",
      }),
    ];

    const editableHtml = await renderTaskPanel({ tasks, locale: "en" });
    expect(editableHtml).toContain('class="task-title-col"');
    expect(editableHtml).toContain('class="task-assignee-col"');
    expect(editableHtml).toContain('class="task-status-col"');
    expect(editableHtml).toContain('class="task-started-at-col"');
    expect(editableHtml).toContain('class="task-elapsed-col"');
    expect(editableHtml).toContain('class="task-dependencies-col"');
    expect(editableHtml).toContain('class="task-actions-col"');
    expect(editableHtml.indexOf('class="task-started-at-col"')).toBeLessThan(
      editableHtml.indexOf('class="task-elapsed-col"'),
    );
    expect(editableHtml.indexOf(">Started<")).toBeGreaterThan(-1);
    expect(editableHtml.indexOf(">Started<")).toBeLessThan(editableHtml.indexOf(">Elapsed<"));
    expect(editableHtml).toContain("Actions");
    expect(editableHtml).toContain("task-chevron-spacer");
    expect(editableHtml).toContain("—");

    const zhHtml = await renderTaskPanel({ tasks, locale: "zh-CN" });
    expect(zhHtml.indexOf(">开始时间<")).toBeGreaterThan(-1);
    expect(zhHtml.indexOf(">开始时间<")).toBeLessThan(zhHtml.indexOf(">耗时<"));

    const readonlyHtml = await renderTaskPanel({ tasks, readonly: true, locale: "en" });
    expect(readonlyHtml).not.toContain('class="task-actions-col"');
    expect(readonlyHtml).not.toContain("Actions");
  });

  it("renders startedAt time element with datetime/title when valid and em dash when missing or invalid", async () => {
    const startedIso = "2026-12-02T00:00:00Z";
    const startedTask = taskFixture(1, {
      id: "task-started",
      title: "Started task",
      status: "done",
      startedAt: startedIso,
      finishedAt: "2026-12-02T00:10:00Z",
    });
    const pendingTask = taskFixture(2, {
      id: "task-pending",
      title: "Pending task",
      status: "todo",
      startedAt: null,
    });
    const invalidStartedTask = taskFixture(3, {
      id: "task-invalid",
      title: "Invalid startedAt task",
      status: "todo",
      startedAt: "not-a-timestamp",
    });

    const html = await renderTaskPanel({
      tasks: [startedTask, pendingTask, invalidStartedTask],
      locale: "zh-CN",
    });

    const expectedCompact = formatCompactDateTime(startedIso);
    const expectedFull = formatDateTime(startedIso);
    const escapeRegExp = (value: string) => value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
    expect(html).toMatch(
      new RegExp(
        `<time datetime="${escapeRegExp(startedIso)}" title="${escapeRegExp(expectedFull)}"[^>]*>${escapeRegExp(expectedCompact)}</time>`,
      ),
    );
    expect(html.indexOf("task-started-at")).toBeLessThan(html.indexOf("task-elapsed"));
    expect(html).toContain('class="task-cell-empty task-meta task-started-at"');
    expect(html).not.toContain('datetime="not-a-timestamp"');
  });

  it("removes leaf chevron spacer and hides empty startedAt/elapsed/dependencies placeholders on mobile cards", async () => {
    stubMobileViewport(true);
    const parent = taskFixture(1, {
      id: "task-parent",
      title: "Parent with subtask",
      assigneeMemberId: member.id,
      status: "in_progress",
    });
    const child = taskFixture(2, {
      id: "task-child",
      parentTaskId: parent.id,
      title: "Child task",
      assigneeMemberId: member.id,
      status: "todo",
    });
    const leafWithoutMeta = taskFixture(3, {
      id: "task-leaf",
      title: "Leaf task without elapsed or deps",
      assigneeMemberId: member.id,
      status: "todo",
      dependsOnTaskIds: [],
    });

    const html = await renderTaskPanel({ tasks: [parent, child, leafWithoutMeta] });
    // Parent retains toggle chevron button; leaf task renders no empty spacer
    expect(html).toContain('aria-label="展开或折叠子任务"');
    expect(html).not.toContain("task-chevron-spacer");
    // Empty startedAt, elapsed, and dependencies placeholders ("—") are not rendered on mobile cards
    expect(html).not.toContain("task-meta task-started-at");
    expect(html).not.toContain("task-meta task-elapsed");
    expect(html).not.toContain("task-dependencies-cell");
    expect(html).not.toContain("—");
  });

  it("still renders non-empty startedAt, elapsed time, and dependency tags on mobile cards", async () => {
    stubMobileViewport(true);
    const startedIso = "2026-12-02T00:00:00Z";
    const prereq = taskFixture(1, {
      id: "task-1",
      title: "Prerequisite task",
      status: "done",
      startedAt: startedIso,
      finishedAt: "2026-12-02T00:05:00Z",
    });
    const dependent = taskFixture(2, {
      id: "task-2",
      title: "Dependent task",
      status: "in_progress",
      dependsOnTaskIds: [prereq.id],
    });

    const html = await renderTaskPanel({ tasks: [prereq, dependent], locale: "en" });
    expect(html).toContain("task-started-at");
    expect(html).toContain(`datetime="${startedIso}"`);
    expect(html).toContain(formatCompactDateTime(startedIso));
    expect(html).toContain("task-elapsed");
    expect(html).toContain("5m");
    expect(html.indexOf("task-started-at")).toBeLessThan(html.indexOf("task-elapsed"));
    expect(html).toContain("task-dependencies-cell");
    expect(html).toContain("T1");
    expect(html).not.toContain("—");
  });

  it("caches channel tasks across switches without blanking and coalesces rapid markStale calls", async () => {
    vi.useFakeTimers();
    const fetchSpy = vi.spyOn(taskApi, "fetchTasks");
    const ch1Task = taskFixture(1, { channelId: "ch-1" });
    const ch2Task = taskFixture(2, { channelId: "ch-2" });
    const ch1Updated = taskFixture(1, { channelId: "ch-1", status: "done" });

    fetchSpy
      .mockResolvedValueOnce([ch1Task])
      .mockResolvedValueOnce([ch2Task])
      .mockResolvedValueOnce([ch1Updated])
      .mockResolvedValueOnce([ch1Updated]);

    const channelId = ref("ch-1");
    const state = useChannelTasks(() => channelId.value, { staleDebounceMs: 50 });

    try {
      await vi.waitFor(() => expect(state.tasks.value).toEqual([ch1Task]));
      expect(fetchSpy).toHaveBeenCalledTimes(1);

      // Switch to ch-2 then back to ch-1: ch-1 renders cached tasks immediately without loading spinner
      channelId.value = "ch-2";
      await vi.waitFor(() => expect(state.tasks.value).toEqual([ch2Task]));
      expect(fetchSpy).toHaveBeenCalledTimes(2);

      channelId.value = "ch-1";
      expect(state.tasks.value).toEqual([ch1Task]);
      expect(state.loading.value).toBe(false);
      await vi.waitFor(() => expect(state.tasks.value).toEqual([ch1Updated]));
      expect(fetchSpy).toHaveBeenCalledTimes(3);

      // Rapid consecutive markStale calls coalesce into a single background refresh
      state.markStale();
      state.markStale();
      state.markStale();
      expect(fetchSpy).toHaveBeenCalledTimes(3);
      vi.advanceTimersByTime(60);
      await vi.waitFor(() => expect(fetchSpy).toHaveBeenCalledTimes(4));
    } finally {
      state.dispose();
      fetchSpy.mockRestore();
      vi.useRealTimers();
    }
  });

  it("resets statusFilter and collapsedOverrides when channelId changes without remounting", async () => {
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

    const channelId = ref("ch-1");
    const tasksRef = ref([
      taskFixture(1, { id: "t-1", channelId: "ch-1", status: "done" }),
      taskFixture(2, { id: "t-2", channelId: "ch-1", parentTaskId: "t-1", status: "todo" }),
    ]);
    let setupState: Record<string, unknown> | undefined;
    const TaskPanelSetupOnly = {
      ...TaskPanel,
      ssrRender: undefined,
      render() {
        return h("div");
      },
    } as unknown as Component;

    const app = renderer.createApp({
      render: () =>
        h(TaskPanelSetupOnly, {
          channelId: channelId.value,
          tasks: tasksRef.value,
          members: [member],
          loading: false,
          saving: false,
          onVnodeMounted: (vnode: VNode) => {
            setupState = (vnode.component as unknown as { setupState?: Record<string, unknown> })
              ?.setupState;
          },
        }),
    });
    const pinia = createPinia();
    setActivePinia(pinia);
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(pinia);
    app.use(createAppI18n("zh-CN"));
    app.mount(makeNode("root"));

    setupState!.statusFilter = "blocked";
    setupState!.collapsedOverrides = new Map<string, boolean>([["t-1", true]]);
    await nextTick();
    expect(setupState!.statusFilter).toBe("blocked");
    expect((setupState!.collapsedOverrides as Map<string, boolean>).get("t-1")).toBe(true);

    channelId.value = "ch-2";
    tasksRef.value = [taskFixture(1, { id: "t-3", channelId: "ch-2", status: "todo" })];
    await nextTick();
    expect(setupState!.statusFilter).toBe("all");
    expect((setupState!.collapsedOverrides as Map<string, boolean>).size).toBe(0);

    app.unmount();
  });

  it("expands the desktop details panel via openDetails when selecting a task in useRoomTasks", () => {
    const fetchSpy = vi.spyOn(taskApi, "fetchTasks").mockResolvedValue([]);
    const roomPanel = useRoomPanel(() => []);
    const openDrawerSpy = vi.spyOn(roomPanel, "openDrawer");
    const openDetails = vi.fn();
    const scope = effectScope();

    const tasks = scope.run(() =>
      useRoomTasks({
        taskChannelId: computed(() => "ch-1"),
        active: ref(true),
        isArchivedChannel: computed(() => false),
        activeMainTab: ref("chat"),
        roomPanel,
        toasts: useToastsStore(),
        openDetails,
      }),
    )!;

    try {
      tasks.selectTask("task-42");
      expect(roomPanel.target.value).toEqual({ kind: "task", id: "task-42" });
      expect(openDetails).toHaveBeenCalledTimes(1);
      expect(openDrawerSpy).not.toHaveBeenCalled();
    } finally {
      scope.stop();
      fetchSpy.mockRestore();
    }
  });

  it("opens shared row context menu without selecting, closes row dropdowns, and gates readonly/mobile", async () => {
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

    const onSelect = vi.fn();
    const onUpdateStatus = vi.fn();
    const onOpenSourceMessage = vi.fn();
    const readonlyRef = ref(false);
    const task = taskFixture(1, { id: "t-1", status: "todo", sourceMessageSeq: 15 });
    let exposed!: {
      openMenuTaskId: string | null;
      statusMenuTaskId: string | null;
      setActionMenuOpen: (id: string, open: boolean) => void;
      setStatusMenuOpen: (id: string, open: boolean) => void;
      handleRowContextMenu: (t: typeof task, e: MouseEvent) => void;
    };

    const Wrapper = {
      ...TaskPanel,
      ssrRender: undefined,
      render() {
        return h("div");
      },
    } as unknown as Component;

    resetContextMenuForTest();
    const app = renderer.createApp({
      render: () =>
        h(Wrapper, {
          tasks: [task],
          selectedTaskId: "t-other",
          readonly: readonlyRef.value,
          members: [member],
          loading: false,
          saving: false,
          onSelect,
          onUpdateStatus,
          onOpenSourceMessage,
          onVnodeMounted: (vnode: VNode) => {
            exposed = (vnode.component as unknown as { setupState: typeof exposed }).setupState;
          },
        }),
    });
    const pinia = createPinia();
    setActivePinia(pinia);
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(pinia);
    app.use(createAppI18n("zh-CN"));
    app.mount(makeNode("root"));

    const ctx = useContextMenu();
    try {
      exposed.openMenuTaskId = task.id;
      exposed.statusMenuTaskId = task.id;
      exposed.setActionMenuOpen("other-task", false);
      exposed.setStatusMenuOpen("other-task", false);
      expect(exposed.openMenuTaskId).toBe(task.id);
      expect(exposed.statusMenuTaskId).toBe(task.id);

      exposed!.handleRowContextMenu(task, {
        clientX: 120,
        clientY: 80,
        currentTarget: null,
        preventDefault: vi.fn(),
        stopPropagation: vi.fn(),
      } as unknown as MouseEvent);

      expect(ctx.state.open).toBe(true);
      expect(onSelect).not.toHaveBeenCalled();
      expect(exposed!.openMenuTaskId).toBeNull();
      expect(exposed!.statusMenuTaskId).toBeNull();

      const statusSubmenu = ctx.state.items.find(
        (item): item is ContextMenuSubmenuItem =>
          item.kind === "submenu" && item.id === "task-change-status",
      )!;
      const doneItem = statusSubmenu.items.find(
        (item): item is ContextMenuActionItem =>
          item.kind !== "separator" && item.id === "task-status-done",
      )!;
      doneItem.onSelect();
      expect(onUpdateStatus).toHaveBeenCalledWith("t-1", "done");

      const viewDetails = ctx.state.items.find(
        (item): item is ContextMenuActionItem =>
          item.kind !== "separator" && item.id === "task-view-details",
      )!;
      viewDetails.onSelect();
      expect(onSelect).toHaveBeenCalledWith("t-1");

      const toasts = useToastsStore();
      const copySpy = vi.spyOn(clipboardModule, "copyText").mockResolvedValueOnce(undefined);
      const copyIdItem = ctx.state.items.find(
        (item): item is ContextMenuActionItem =>
          item.kind !== "separator" && item.id === "task-copy-id",
      )!;
      await copyIdItem.onSelect();
      expect(copySpy).toHaveBeenCalledWith("T1");
      expect(toasts.items.some((item) => item.message.key === "tasks.idCopied")).toBe(true);
      copySpy.mockRejectedValueOnce(new Error("denied"));
      await expect(copyIdItem.onSelect()).resolves.toBeUndefined();
      copySpy.mockRestore();

      // Readonly archived channel hides all write operations
      readonlyRef.value = true;
      await nextTick();
      ctx.close();
      exposed!.handleRowContextMenu(task, {
        clientX: 120,
        clientY: 80,
        currentTarget: null,
        preventDefault: vi.fn(),
        stopPropagation: vi.fn(),
      } as unknown as MouseEvent);
      expect(
        ctx.state.items.filter((item) => item.kind !== "separator").map((item) => item.id),
      ).toEqual(["task-view-details", "task-open-source-message", "task-copy-id"]);

      // Mobile viewport does not open context menu
      ctx.close();
      stubMobileViewport(true);
      const preventMobile = vi.fn();
      exposed!.handleRowContextMenu(task, {
        clientX: 20,
        clientY: 20,
        currentTarget: null,
        preventDefault: preventMobile,
        stopPropagation: vi.fn(),
      } as unknown as MouseEvent);
      expect(ctx.state.open).toBe(false);
      expect(preventMobile).not.toHaveBeenCalled();
    } finally {
      resetContextMenuForTest();
      app.unmount();
    }
  });
});
