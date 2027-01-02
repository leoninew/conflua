import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  createRenderer,
  createSSRApp,
  h,
  nextTick,
  ref,
  ssrContextKey,
  type Component,
  type SetupContext,
  type VNode,
} from "vue";
import { renderToString } from "vue/server-renderer";

import { createAppI18n } from "@/i18n";
import { appCacheKey } from "@/services/cacheKeys";
import { resetRemoteContextForTest } from "@/services/remoteContext";
import type { Room } from "@/services/roomApi";

type CapturedMenuItem = {
  menuLabel?: string;
  label: string;
  disabled: boolean;
  onSelect?: () => void;
};

const capturedMenuItems: CapturedMenuItem[] = [];
let currentMenuLabel: string | undefined;

function extractVNodeText(nodes: readonly VNode[] | undefined): string {
  if (!nodes) {
    return "";
  }
  return nodes
    .map((node) => {
      if (typeof node.children === "string") {
        return node.children;
      }
      if (Array.isArray(node.children)) {
        return extractVNodeText(node.children as VNode[]);
      }
      return "";
    })
    .join("")
    .trim();
}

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
    DropdownMenuContent: (props: Record<string, unknown>, { attrs, slots }: SetupContext) => {
      const label = attrs["aria-label"] ?? props["aria-label"];
      currentMenuLabel = typeof label === "string" ? label : undefined;
      return h("div", { ...attrs, role: "menu" }, slots.default?.());
    },
    DropdownMenuItem: (props: Record<string, unknown>, { attrs, slots }: SetupContext) => {
      const rendered = slots.default?.() ?? [];
      const disabled = Boolean(props.disabled ?? attrs.disabled);
      const onSelect = attrs.onSelect ?? props.onSelect;
      capturedMenuItems.push({
        menuLabel: currentMenuLabel,
        label: extractVNodeText(rendered),
        disabled,
        onSelect: typeof onSelect === "function" ? (onSelect as () => void) : undefined,
      });
      return h(
        "div",
        {
          ...attrs,
          role: "menuitem",
          ...(disabled ? { "data-disabled": "" } : {}),
        },
        rendered,
      );
    },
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
import ProjectSortMenu from "@/domains/room/ProjectSortMenu.vue";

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

interface MockNode {
  tag: string;
  parent: MockNode | null;
  children: MockNode[];
}

function mountMobileRoomPicker(renderProps: () => Record<string, unknown>) {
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

  let setupState: Record<string, unknown> | undefined;
  let exposed: InstanceType<typeof MobileRoomPicker> | null = null;
  const PickerMount = {
    ...MobileRoomPicker,
    ssrRender: undefined,
    render: () => null,
  } as unknown as Component;

  const app = renderer.createApp({
    setup: () => () =>
      h(PickerMount, {
        ...renderProps(),
        ref: (instance: unknown) => {
          exposed = instance as InstanceType<typeof MobileRoomPicker> | null;
        },
        onVnodeMounted: (vnode: VNode) => {
          setupState = (vnode.component as unknown as { setupState?: Record<string, unknown> })
            ?.setupState;
        },
      }),
  });
  app.provide(ssrContextKey, { modules: new Set() });
  app.use(createAppI18n("zh-CN"));
  app.mount({ tag: "root", parent: null, children: [] });

  return {
    app,
    exposed: exposed!,
    state: setupState!,
  };
}

describe("MobileRoomPicker", () => {
  let local: Storage;

  beforeEach(() => {
    resetRemoteContextForTest();
    local = memoryStorage();
    capturedMenuItems.length = 0;
    currentMenuLabel = undefined;
    vi.stubGlobal("window", { localStorage: local });
  });

  afterEach(() => {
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
    expect(html).toContain("显示折叠项目");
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
    expect(html).toContain("Show collapsed projects");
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

  it("hides collapsed projects by default, keeps the sort entry visible with unread cues, and disables collapse on the last visible project", async () => {
    const rooms = [makeRoom("r1", "Alpha"), makeRoom("r2", "Beta")];
    const onCollapse = vi.fn();

    const zhApp = createSSRApp({
      render: () =>
        h(MobileRoomPicker, {
          rooms,
          activeRoomId: "r1",
          hasActivity: (roomId) => roomId === "r2",
          collapsedRoomIds: new Set(["r2"]),
          canCollapseRoom: () => false,
          onCollapse,
        }),
    });
    zhApp.use(createAppI18n("zh-CN"));
    const zhHtml = await renderToString(zhApp);

    expect(extractRenderedProjectNames(zhHtml)).toEqual(["Alpha"]);
    expect(zhHtml).toContain("mobile-project-sort-trigger");
    expect(zhHtml).toContain("mobile-project-sort-collapsed-dot");
    expect(zhHtml).toContain("mobile-project-sort-collapsed-option-dot");
    expect(zhHtml).toContain('aria-label="项目排序：默认 · 折叠项目有新消息"');
    expect(zhHtml).toContain('aria-label="显示折叠项目（1） · 折叠项目有新消息"');
    expect(zhHtml).toContain("显示折叠项目（1）");
    const alphaCollapse = capturedMenuItems.find(
      (item) => item.menuLabel === "管理项目：Alpha" && item.label === "折叠",
    );
    expect(alphaCollapse?.disabled).toBe(true);
    alphaCollapse?.onSelect?.();
    expect(onCollapse).not.toHaveBeenCalled();

    capturedMenuItems.length = 0;
    const enApp = createSSRApp({
      render: () =>
        h(MobileRoomPicker, {
          rooms,
          activeRoomId: "r1",
          hasActivity: (roomId) => roomId === "r2",
          collapsedRoomIds: new Set(["r2"]),
          canCollapseRoom: () => false,
        }),
    });
    enApp.use(createAppI18n("en"));
    const enHtml = await renderToString(enApp);
    expect(enHtml).toContain("Show collapsed projects (1)");
    expect(enHtml).toContain(
      'aria-label="Show collapsed projects (1) · collapsed projects have new messages"',
    );
    expect(enHtml).toContain(
      'aria-label="Sort projects: Default · collapsed projects have new messages"',
    );
  });

  it("toggles showing collapsed projects without persisting, penetrates search, emits collapse/uncollapse/select, and resets on reopen", async () => {
    const rooms = [makeRoom("r1", "Alpha"), makeRoom("r2", "Beta"), makeRoom("r3", "Gamma")];
    const collapsed = ref(new Set(["r2"]));
    const onSelect = vi.fn();
    const onCollapse = vi.fn();
    const onUncollapse = vi.fn();

    const { app, exposed, state } = mountMobileRoomPicker(() => ({
      rooms,
      activeRoomId: "r1",
      hasActivity: (roomId: string) => roomId === "r2",
      collapsedRoomIds: collapsed.value,
      canCollapseRoom: (roomId: string) => !collapsed.value.has(roomId),
      onSelect,
      onCollapse,
      onUncollapse,
    }));

    const displayedNames = () => (state.displayedRooms as Room[]).map((room) => room.name);

    // Open sheet: hides collapsed Beta by default and flags hidden collapsed unread activity
    exposed.openSheet();
    await nextTick();
    expect(state.open).toBe(true);
    expect(state.showCollapsed).toBe(false);
    expect(displayedNames()).toEqual(["Alpha", "Gamma"]);
    expect(state.hasHiddenCollapsedActivity).toBe(true);

    // Toggle "显示折叠项目" on -> shows Beta, clears hidden unread dot, highlights button, announces, does not persist
    (state.handleToggleShowCollapsed as (checked: boolean) => void)(true);
    await nextTick();
    expect(state.showCollapsed).toBe(true);
    expect(displayedNames()).toEqual(["Alpha", "Beta", "Gamma"]);
    expect((state.isRoomCollapsed as (roomId: string) => boolean)("r2")).toBe(true);
    expect(state.hasHiddenCollapsedActivity).toBe(false);
    expect(state.sortAnnouncement).toBe("已显示折叠项目，共 3 个项目");
    expect(local.getItem(appCacheKey("mobile-projects-sort"))).toBeNull();

    const activeSortMenuApp = createSSRApp({
      render: () =>
        h(ProjectSortMenu, {
          variant: "mobile",
          open: false,
          sortPreference: { mode: "default", unreadFirst: false },
          isCustomSort: false,
          showCollapsed: true,
          collapsedCount: 1,
          hasHiddenCollapsedActivity: false,
        }),
    });
    activeSortMenuApp.use(createAppI18n("zh-CN"));
    const activeSortMenuHtml = await renderToString(activeSortMenuApp);
    expect(activeSortMenuHtml).toContain("mobile-project-sort-trigger is-active");
    expect(activeSortMenuHtml).toContain('aria-label="项目排序：默认 · 含折叠项目"');

    // Row actions emit uncollapse / collapse while keeping the sheet open
    (state.triggerUncollapse as (room: Room) => void)(rooms[1]);
    expect(onUncollapse).toHaveBeenCalledWith(rooms[1]);
    expect(state.open).toBe(true);

    (state.triggerCollapse as (room: Room) => void)(rooms[0]);
    expect(onCollapse).toHaveBeenCalledWith(rooms[0]);
    expect(state.open).toBe(true);

    // Selecting a collapsed room emits select and closes the sheet
    (state.selectRoom as (room: Room) => void)(rooms[1]);
    await nextTick();
    expect(onSelect).toHaveBeenCalledWith(rooms[1]);
    expect(state.open).toBe(false);

    // Reopening resets showCollapsed to false (Beta hidden again)
    exposed.openSheet();
    await nextTick();
    expect(state.showCollapsed).toBe(false);
    expect(displayedNames()).toEqual(["Alpha", "Gamma"]);

    // Search penetrates collapsed projects even while showCollapsed is false
    state.searchQuery = "beta";
    await nextTick();
    expect(displayedNames()).toEqual(["Beta"]);
    expect((state.isRoomCollapsed as (roomId: string) => boolean)("r2")).toBe(true);

    app.unmount();
  });

  it("pins built-in direct room first with localized name without chat icon, hides edit/collapse/delete actions, hides empty menu button, and supports localized search", async () => {
    local.setItem(
      appCacheKey("mobile-projects-sort"),
      JSON.stringify({ mode: "name-desc", unreadFirst: false }),
    );
    const directRoom: Room = {
      ...makeRoom("direct-1", "Chats"),
      roomKind: "direct",
    };
    const rooms = [makeRoom("r1", "Zebra"), makeRoom("r2", "Alpha"), directRoom];

    const app = createSSRApp({
      render: () =>
        h(MobileRoomPicker, {
          rooms,
          activeRoomId: "direct-1",
          collapsedRoomIds: new Set(["direct-1"]),
          hasActivity: () => false,
        }),
    });
    const i18n = createAppI18n("zh-CN");
    app.use(i18n);

    const html = await renderToString(app);
    expect(html).not.toContain("mobile-room-trigger-direct-icon");
    expect(html).not.toContain("mobile-project-direct-icon");
    expect(extractRenderedProjectNames(html)).toEqual(["对话", "Zebra", "Alpha"]);

    const directMenuLabel = i18n.global.t("navigation.manageRoom", { name: "对话" });
    expect(html).not.toContain(`aria-label="${directMenuLabel}"`);
    const directMenu = capturedMenuItems.filter((item) => item.menuLabel === directMenuLabel);
    expect(directMenu).toEqual([]);

    const zebraMenuLabel = i18n.global.t("navigation.manageRoom", { name: "Zebra" });
    const zebraMenu = capturedMenuItems.filter((item) => item.menuLabel === zebraMenuLabel);
    expect(zebraMenu.map((item) => item.label)).toEqual(["编辑", "折叠", "删除"]);

    // When direct room has unread activity, "..." menu button renders with only "标记已读" (no "编辑")
    capturedMenuItems.length = 0;
    const unreadApp = createSSRApp({
      render: () =>
        h(MobileRoomPicker, {
          rooms,
          activeRoomId: "r1",
          collapsedRoomIds: new Set(["direct-1"]),
          hasActivity: (roomId) => roomId === "direct-1",
          hasUnread: (roomId) => roomId === "direct-1",
        }),
    });
    unreadApp.use(i18n);
    const unreadHtml = await renderToString(unreadApp);
    expect(unreadHtml).toContain(`aria-label="${directMenuLabel}"`);
    expect(
      capturedMenuItems
        .filter((item) => item.menuLabel === directMenuLabel)
        .map((item) => item.label),
    ).toEqual(["标记已读"]);

    // Interactive search matches localized name "对话" and triggerEdit ignores direct rooms
    const onEdit = vi.fn();
    const mounted = mountMobileRoomPicker(() => ({
      rooms,
      activeRoomId: "r1",
      collapsedRoomIds: new Set(["direct-1"]),
      hasActivity: () => false,
      onEdit,
    }));
    try {
      (mounted.state.triggerEdit as (room: Room) => void)(directRoom);
      expect(onEdit).not.toHaveBeenCalled();

      mounted.state.searchQuery = "对话";
      await nextTick();
      const filtered = mounted.state.displayedRooms as Room[];
      expect(filtered.map((room) => room.id)).toEqual(["direct-1"]);
    } finally {
      mounted.app.unmount();
    }
  });
});
