import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createSSRApp, h, ref, type SetupContext } from "vue";
import { renderToString } from "vue/server-renderer";

import { createAppI18n } from "@/i18n";
import type { Member } from "@/services/roomApi";
import * as taskApi from "@/services/taskApi";
import { useChannelTasks } from "@/stores/tasks";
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
    expect(editableHtml).toContain('class="task-elapsed-col"');
    expect(editableHtml).toContain('class="task-dependencies-col"');
    expect(editableHtml).toContain('class="task-actions-col"');
    expect(editableHtml).toContain("Actions");
    expect(editableHtml).toContain("task-chevron-spacer");
    expect(editableHtml).toContain("—");

    const readonlyHtml = await renderTaskPanel({ tasks, readonly: true, locale: "en" });
    expect(readonlyHtml).not.toContain('class="task-actions-col"');
    expect(readonlyHtml).not.toContain("Actions");
  });

  it("removes leaf chevron spacer and hides empty elapsed/dependencies placeholders on mobile cards", async () => {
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
    // Empty elapsed and dependencies placeholders ("—") are not rendered on mobile cards
    expect(html).not.toContain("task-meta task-elapsed");
    expect(html).not.toContain("task-dependencies-cell");
    expect(html).not.toContain("—");
  });

  it("still renders non-empty elapsed time and dependency tags on mobile cards", async () => {
    stubMobileViewport(true);
    const prereq = taskFixture(1, {
      id: "task-1",
      title: "Prerequisite task",
      status: "done",
      startedAt: "2026-12-02T00:00:00Z",
      finishedAt: "2026-12-02T00:05:00Z",
    });
    const dependent = taskFixture(2, {
      id: "task-2",
      title: "Dependent task",
      status: "in_progress",
      dependsOnTaskIds: [prereq.id],
    });

    const html = await renderTaskPanel({ tasks: [prereq, dependent], locale: "en" });
    expect(html).toContain("task-elapsed");
    expect(html).toContain("5m");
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
});
