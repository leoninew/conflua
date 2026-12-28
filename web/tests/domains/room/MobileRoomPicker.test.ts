import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createSSRApp, h, type SetupContext } from "vue";
import { renderToString } from "vue/server-renderer";

import { createAppI18n } from "@/i18n";
import { appCacheKey } from "@/services/cacheKeys";
import { resetRemoteContextForTest } from "@/services/remoteContext";
import type { Room } from "@/services/roomApi";

const pushMock = vi.hoisted(() => vi.fn());

vi.mock("vue-router", () => ({
  useRouter: () => ({ push: pushMock }),
}));

vi.mock("reka-ui", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  const passthrough = (_props: Record<string, unknown>, { slots }: SetupContext) =>
    slots.default?.();

  const renderDiv =
    (role?: string) =>
    (_props: Record<string, unknown>, { attrs, slots }: SetupContext) =>
      h("div", { ...attrs, ...(role ? { role } : {}) }, slots.default?.());

  return {
    ...actual,
    DialogClose: passthrough,
    DialogContent: renderDiv("dialog"),
    DialogOverlay: passthrough,
    DialogPortal: passthrough,
    DialogRoot: passthrough,
    DialogTitle: renderDiv(),
    DialogTrigger: passthrough,
    DropdownMenuCheckboxItem: renderDiv("menuitemcheckbox"),
    DropdownMenuContent: renderDiv("menu"),
    DropdownMenuItem: renderDiv("menuitem"),
    DropdownMenuItemIndicator: passthrough,
    DropdownMenuPortal: passthrough,
    DropdownMenuRadioGroup: renderDiv(),
    DropdownMenuRadioItem: renderDiv("menuitemradio"),
    DropdownMenuRoot: passthrough,
    DropdownMenuSeparator: () => h("hr"),
    DropdownMenuTrigger: passthrough,
  };
});

import MobileRoomPicker from "@/domains/room/MobileRoomPicker.vue";

function memoryStorage(): Storage {
  const values = new Map<string, string>();
  return {
    get length() {
      return values.size;
    },
    key: (index) => [...values.keys()][index] ?? null,
    getItem: (key) => values.get(key) ?? null,
    setItem: (key, value) => void values.set(key, value),
    removeItem: (key) => void values.delete(key),
    clear: () => values.clear(),
  };
}

function makeRoom(id: string, name: string, createdAt?: string): Room {
  return {
    id,
    name,
    workspacePath: `/workspace/${id}`,
    rawWorkspacePath: `/workspace/${id}`,
    description: "",
    ...(createdAt ? { createdAt } : {}),
  };
}

function extractRenderedProjectNames(html: string): string[] {
  return [...html.matchAll(/class="mobile-project-name"[^>]*>([^<]+)</g)].map(
    (match) => match[1] ?? "",
  );
}

describe("MobileRoomPicker", () => {
  let local: Storage;

  beforeEach(() => {
    resetRemoteContextForTest();
    local = memoryStorage();
    vi.stubGlobal("window", { localStorage: local });
  });

  afterEach(() => {
    pushMock.mockReset();
    resetRemoteContextForTest();
    vi.unstubAllGlobals();
  });

  it("hides the sort control when there is at most one project", async () => {
    const app = createSSRApp({
      render: () =>
        h(MobileRoomPicker, {
          rooms: [makeRoom("r1", "Conflua")],
          activeRoomId: "r1",
          hasActivity: () => false,
        }),
    });
    app.use(createAppI18n("zh-CN"));

    const html = await renderToString(app);
    expect(html).not.toContain("mobile-project-sort-trigger");
    expect(extractRenderedProjectNames(html)).toEqual(["Conflua"]);
  });

  it("renders projects in persisted name order with unread-first priority and accessible sort labels", async () => {
    local.setItem(
      appCacheKey("mobile-projects-sort"),
      JSON.stringify({ mode: "name-asc", unreadFirst: true }),
    );
    const rooms = [
      makeRoom("r1", "Zebra"),
      makeRoom("r2", "Alpha"),
      makeRoom("r3", "Delta"),
      makeRoom("r4", "Bravo"),
    ];
    const unread = new Set(["r3"]);

    const app = createSSRApp({
      render: () =>
        h(MobileRoomPicker, {
          rooms,
          activeRoomId: "r1",
          hasActivity: (roomId) => unread.has(roomId),
        }),
    });
    app.use(createAppI18n("zh-CN"));

    const html = await renderToString(app);
    expect(html).toContain("mobile-project-sort-trigger is-active");
    expect(html).toContain('aria-label="项目排序：A-Z，未读优先"');
    expect(html).toContain(">A-Z<");
    expect(html).toContain("名称正序（A → Z）");
    expect(html).toContain("名称倒序（Z → A）");
    expect(html).toContain("创建时间正序");
    expect(html).toContain("创建时间倒序");
    expect(html).toContain("未读优先");
    expect(extractRenderedProjectNames(html)).toEqual(["Delta", "Alpha", "Bravo", "Zebra"]);
  });

  it("supports English labels and descending name sorting", async () => {
    local.setItem(
      appCacheKey("mobile-projects-sort"),
      JSON.stringify({ mode: "name-desc", unreadFirst: false }),
    );
    const rooms = [makeRoom("r1", "app-2"), makeRoom("r2", "app-10"), makeRoom("r3", "Beta")];

    const app = createSSRApp({
      render: () =>
        h(MobileRoomPicker, {
          rooms,
          activeRoomId: "r1",
          hasActivity: () => false,
        }),
    });
    app.use(createAppI18n("en"));

    const html = await renderToString(app);
    expect(html).toContain('aria-label="Sort projects: Z-A"');
    expect(html).toContain("Default order");
    expect(html).toContain("Name (A → Z)");
    expect(html).toContain("Name (Z → A)");
    expect(html).toContain("Created (oldest first)");
    expect(html).toContain("Created (newest first)");
    expect(html).toContain("Unread first");
    expect(extractRenderedProjectNames(html)).toEqual(["Beta", "app-10", "app-2"]);
  });

  it("renders projects sorted by created time ascending and descending", async () => {
    const rooms = [
      makeRoom("r1", "Middle", "2026-06-01T00:00:00Z"),
      makeRoom("r2", "Newest", "2026-12-01T00:00:00Z"),
      makeRoom("r3", "Oldest", "2026-01-01T00:00:00Z"),
    ];

    local.setItem(
      appCacheKey("mobile-projects-sort"),
      JSON.stringify({ mode: "created-asc", unreadFirst: false }),
    );
    const ascApp = createSSRApp({
      render: () =>
        h(MobileRoomPicker, {
          rooms,
          activeRoomId: "r1",
          hasActivity: () => false,
        }),
    });
    ascApp.use(createAppI18n("zh-CN"));
    const ascHtml = await renderToString(ascApp);
    expect(ascHtml).toContain('aria-label="项目排序：最早"');
    expect(ascHtml).toContain(">最早<");
    expect(extractRenderedProjectNames(ascHtml)).toEqual(["Oldest", "Middle", "Newest"]);

    local.setItem(
      appCacheKey("mobile-projects-sort"),
      JSON.stringify({ mode: "created-desc", unreadFirst: false }),
    );
    const descApp = createSSRApp({
      render: () =>
        h(MobileRoomPicker, {
          rooms,
          activeRoomId: "r1",
          hasActivity: () => false,
        }),
    });
    descApp.use(createAppI18n("zh-CN"));
    const descHtml = await renderToString(descApp);
    expect(descHtml).toContain('aria-label="项目排序：最新"');
    expect(descHtml).toContain(">最新<");
    expect(extractRenderedProjectNames(descHtml)).toEqual(["Newest", "Middle", "Oldest"]);
  });

  it("shows Mark as read in unread room menus and Mark all as read in footer only when unread exists", async () => {
    const rooms = [makeRoom("r1", "Alpha"), makeRoom("r2", "Beta")];

    const cleanApp = createSSRApp({
      render: () =>
        h(MobileRoomPicker, {
          rooms,
          activeRoomId: "r1",
          hasActivity: () => false,
          hasUnread: () => false,
          hasAnyUnread: false,
        }),
    });
    cleanApp.use(createAppI18n("zh-CN"));
    const cleanHtml = await renderToString(cleanApp);
    expect(cleanHtml).not.toContain("标记已读");
    expect(cleanHtml).not.toContain("全部标为已读");

    const unreadZhApp = createSSRApp({
      render: () =>
        h(MobileRoomPicker, {
          rooms,
          activeRoomId: "r1",
          hasActivity: (id) => id === "r2",
          hasUnread: (id) => id === "r2",
          hasAnyUnread: true,
        }),
    });
    unreadZhApp.use(createAppI18n("zh-CN"));
    const unreadZhHtml = await renderToString(unreadZhApp);
    expect(unreadZhHtml).toContain("标记已读");
    expect(unreadZhHtml).toContain("全部标为已读");
    expect(unreadZhHtml).toContain("mobile-project-mark-all-btn");

    const unreadEnApp = createSSRApp({
      render: () =>
        h(MobileRoomPicker, {
          rooms,
          activeRoomId: "r1",
          hasActivity: (id) => id === "r2",
          hasUnread: (id) => id === "r2",
          hasAnyUnread: true,
        }),
    });
    unreadEnApp.use(createAppI18n("en"));
    const unreadEnHtml = await renderToString(unreadEnApp);
    expect(unreadEnHtml).toContain("Mark as read");
    expect(unreadEnHtml).toContain("Mark all as read");
  });
});
