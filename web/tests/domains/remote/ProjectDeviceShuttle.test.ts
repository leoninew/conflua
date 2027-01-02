import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  createRenderer,
  createSSRApp,
  h,
  nextTick,
  ref,
  ssrContextKey,
  type Ref,
  type SetupContext,
} from "vue";
import { renderToString } from "vue/server-renderer";

import type { ShuttleDeviceEntry } from "@/domains/remote/projectShuttle";
import type { ProjectShuttleState } from "@/domains/remote/useProjectShuttle";
import { createAppI18n } from "@/i18n";
import { clearShortcutBinding, resetKeyboardShortcutsForTest } from "@/services/keyboardShortcuts";

let currentShuttle: ProjectShuttleState | undefined;
let openChangeHandlers: Array<(open: boolean) => void> = [];
let selectedHandlers: Array<() => void> = [];
let contentPropsList: Array<Record<string, unknown>> = [];
let rootPropsList: Array<Record<string, unknown>> = [];

vi.mock("@/domains/remote/useProjectShuttle", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  return {
    ...actual,
    useOptionalProjectShuttle: () => currentShuttle,
  };
});

vi.mock("reka-ui", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  const passthrough = (_props: Record<string, unknown>, { slots }: SetupContext) =>
    slots.default?.();

  const DropdownMenuRoot = (props: Record<string, unknown>, { attrs, slots }: SetupContext) => {
    rootPropsList.push({ ...props, ...attrs });
    const handler = attrs["onUpdate:open"];
    if (typeof handler === "function") {
      openChangeHandlers.push(handler as (open: boolean) => void);
    }
    return slots.default?.();
  };

  const DropdownMenuTrigger = (_props: Record<string, unknown>, { attrs, slots }: SetupContext) =>
    h("button", { type: "button", ...attrs }, slots.default?.());

  const DropdownMenuContent = (props: Record<string, unknown>, { attrs, slots }: SetupContext) => {
    contentPropsList.push({ ...props, ...attrs });
    return slots.default?.();
  };

  const DropdownMenuItem = (_props: Record<string, unknown>, { attrs, slots }: SetupContext) => {
    if (typeof attrs.onSelect === "function") {
      selectedHandlers.push(attrs.onSelect as () => void);
    }
    return h("div", { role: "menuitem", ...attrs }, slots.default?.());
  };

  return {
    ...actual,
    DropdownMenuRoot,
    DropdownMenuTrigger,
    DropdownMenuPortal: passthrough,
    DropdownMenuContent,
    DropdownMenuSeparator: () => h("hr"),
    DropdownMenuItem,
    TabsList: passthrough,
    TabsTrigger: passthrough,
  };
});

import ProjectDeviceShuttle from "@/domains/remote/ProjectDeviceShuttle.vue";
import RoomConversationHeader from "@/domains/room/RoomConversationHeader.vue";

function makeShuttleState(
  entries: ShuttleDeviceEntry[],
  overrides: Partial<{
    loading: boolean;
    refreshing: boolean;
    mode: ProjectShuttleState["mode"]["value"];
  }> = {},
): ProjectShuttleState {
  return {
    mode: ref(overrides.mode ?? "desktop") as unknown as ProjectShuttleState["mode"],
    visible: ref(entries.length >= 2) as unknown as ProjectShuttleState["visible"],
    loading: ref(overrides.loading ?? false) as unknown as ProjectShuttleState["loading"],
    repositoryKey: ref(
      "github.com/leoninew/dotrack",
    ) as unknown as ProjectShuttleState["repositoryKey"],
    repositoryShortName: ref(
      "leoninew/dotrack",
    ) as unknown as ProjectShuttleState["repositoryShortName"],
    entries: ref(entries) as unknown as ProjectShuttleState["entries"],
    deviceCount: ref(entries.length) as unknown as ProjectShuttleState["deviceCount"],
    refreshing: ref(overrides.refreshing ?? false),
    switchingKey: ref(null),
    refreshOnOpen: vi.fn(),
    refreshNow: vi.fn(),
    shuttleTo: vi.fn().mockResolvedValue(true),
  };
}

const sampleEntries: ShuttleDeviceEntry[] = [
  {
    key: "local",
    label: "Workstation",
    isCurrentDevice: true,
    modeIcon: "monitor",
    liveStatus: "online",
    rooms: [
      {
        id: "r-local",
        name: "Dotrack",
        workspacePath: "D:/src/dotrack",
        rawWorkspacePath: "D:/src/dotrack",
        pathSummary: "src/dotrack",
        isCurrentRoom: true,
      },
    ],
    switchPayload: { kind: "local" },
  },
  {
    key: "device:0cafebdf-vm9agY",
    label: "0cafebdf-vm9agY",
    isCurrentDevice: false,
    modeIcon: "globe",
    liveStatus: "online",
    rooms: [
      {
        id: "r-remote",
        name: "Dotrack",
        workspacePath: "/workspace/dotrack",
        rawWorkspacePath: "/workspace/dotrack",
        pathSummary: "workspace/dotrack",
        isCurrentRoom: false,
      },
    ],
    switchPayload: {
      kind: "desktop-peer",
      targetId: "peer-1",
      targetIds: ["peer-1"],
      serverDeviceId: "0cafebdf-vm9agY",
    },
  },
];

describe("ProjectDeviceShuttle", () => {
  beforeEach(() => {
    currentShuttle = undefined;
    openChangeHandlers = [];
    selectedHandlers = [];
    contentPropsList = [];
    rootPropsList = [];
    resetKeyboardShortcutsForTest();
    vi.stubGlobal("navigator", {
      platform: "Win32",
      userAgent: "Mozilla/5.0 (Windows NT 10.0; Win64; x64)",
    });
  });

  afterEach(() => {
    resetKeyboardShortcutsForTest();
    vi.unstubAllGlobals();
    vi.clearAllMocks();
  });

  it("renders desktop trigger inside DropdownMenuRoot with shortcut hints and delegates selection", async () => {
    const shuttle = makeShuttleState(sampleEntries);
    currentShuttle = shuttle;

    const app = createSSRApp({
      render: () => h(ProjectDeviceShuttle, { variant: "desktop" }),
    });
    app.use(createAppI18n("zh-CN"));
    const html = await renderToString(app);

    expect(html).toContain("icon-button project-shuttle-trigger");
    expect(html).toContain('title="设备穿梭 · leoninew/dotrack (Ctrl + Shift + K)"');
    expect(html).toContain('aria-keyshortcuts="Control+Shift+K"');
    expect("loop" in (contentPropsList[0] ?? {})).toBe(true);
    expect(typeof contentPropsList[0]?.onKeydown).toBe("function");
    expect(typeof contentPropsList[0]?.onPointermove).toBe("function");
    expect(html).toContain("project-shuttle-refresh-button");
    expect(html).toContain("0cafebdf-vm9agY");
    expect(html).toContain("Workstation");

    openChangeHandlers[0]?.(true);
    expect(shuttle.refreshOnOpen).toHaveBeenCalledTimes(1);

    // Current room selection is ignored; peer device selection calls shuttleTo.
    selectedHandlers[0]?.();
    expect(shuttle.shuttleTo).not.toHaveBeenCalled();
    selectedHandlers[1]?.();
    expect(shuttle.shuttleTo).toHaveBeenCalledWith(sampleEntries[1], sampleEntries[1].rooms[0]);
  });

  it("renders multi-room devices as flat two-line items and shows offline text status", async () => {
    currentShuttle = makeShuttleState([
      {
        ...sampleEntries[0],
        rooms: [
          sampleEntries[0].rooms[0],
          {
            id: "r-local-2",
            name: "Dotrack Worktree",
            workspacePath: "D:/src/dotrack-wt",
            rawWorkspacePath: "D:/src/dotrack-wt",
            pathSummary: "src/dotrack-wt",
            isCurrentRoom: false,
          },
        ],
      },
      {
        ...sampleEntries[1],
        liveStatus: "offline",
      },
    ]);

    const app = createSSRApp({
      render: () => h(ProjectDeviceShuttle, { variant: "desktop" }),
    });
    app.use(createAppI18n("zh-CN"));
    const html = await renderToString(app);

    expect(html.match(/role="menuitem"/g)).toHaveLength(3);
    expect(html.match(/class="project-shuttle-item-label"[^>]*>Workstation<\/span>/g)).toHaveLength(
      2,
    );
    expect(html).toContain("src/dotrack");
    expect(html).toContain("src/dotrack-wt");
    expect(html).toContain('aria-current="true"');
    expect(html).toContain('data-status="offline"');
    expect(html).toContain("离线");
    expect(html).toContain('aria-label="0cafebdf-vm9agY · /workspace/dotrack · 离线"');
    expect(html).toContain('title="0cafebdf-vm9agY · /workspace/dotrack · 离线"');
  });

  it("shows the refresh button in Android mode as well", async () => {
    currentShuttle = makeShuttleState(sampleEntries, { mode: "android", refreshing: true });

    const app = createSSRApp({
      render: () => h(ProjectDeviceShuttle, { variant: "desktop" }),
    });
    app.use(createAppI18n("zh-CN"));
    const html = await renderToString(app);

    expect(html).toContain("project-shuttle-refresh-button");
    expect(html).toContain("is-spinning");
    expect(html).toContain('aria-label="正在刷新设备状态…"');
  });

  it("renders a loading spinner icon while project devices are initially loading", async () => {
    currentShuttle = makeShuttleState([], { loading: true });

    const app = createSSRApp({
      render: () => h(ProjectDeviceShuttle, { variant: "desktop" }),
    });
    app.use(createAppI18n("zh-CN"));
    const html = await renderToString(app);

    expect(html).toContain("project-shuttle-trigger is-loading");
    expect(html).toContain('aria-busy="true"');
    expect(html).toContain('title="正在加载可用设备…"');
    expect(html).not.toContain("project-shuttle-menu");
  });

  it("renders nothing when shuttle is hidden", async () => {
    currentShuttle = makeShuttleState([sampleEntries[0]]);

    const app = createSSRApp({
      render: () => h(ProjectDeviceShuttle, { variant: "desktop" }),
    });
    app.use(createAppI18n("en"));
    const html = await renderToString(app);

    expect(html).toBe("<!---->");
  });

  it("keeps desktop shuttle icon to the right of search and shows details expand toggle only when collapsed", async () => {
    currentShuttle = makeShuttleState(sampleEntries);
    const baseProps = {
      mobile: false,
      activeMainTab: "chat" as const,
      searchActive: false,
      searchResultsOpen: false,
      searchLoading: false,
      searchResultCount: 0,
      searchHasMore: false,
      searchActiveIndex: -1,
      searchText: "",
      searchDisabled: false,
      drawerOpen: false,
      detailsVisible: true,
      isArchivedChannel: false,
      taskCreateDisabled: false,
    };

    const expandedPanelApp = createSSRApp({
      render: () => h(RoomConversationHeader, { ...baseProps, searchExpanded: false }),
    });
    expandedPanelApp.use(createAppI18n("zh-CN"));
    const expandedPanelHtml = await renderToString(expandedPanelApp);
    const searchButtonIndex = expandedPanelHtml.indexOf("search-toggle");
    const collapsedShuttleIndex = expandedPanelHtml.indexOf("project-shuttle-trigger");
    expect(searchButtonIndex).toBeGreaterThan(-1);
    expect(collapsedShuttleIndex).toBeGreaterThan(searchButtonIndex);
    expect(expandedPanelHtml).not.toContain("details-toggle");

    const collapsedPanelApp = createSSRApp({
      render: () =>
        h(RoomConversationHeader, { ...baseProps, searchExpanded: false, detailsVisible: false }),
    });
    collapsedPanelApp.use(createAppI18n("zh-CN"));
    const collapsedPanelHtml = await renderToString(collapsedPanelApp);
    const collapsedSearchIdx = collapsedPanelHtml.indexOf("search-toggle");
    const collapsedShuttleIdx = collapsedPanelHtml.indexOf("project-shuttle-trigger");
    const detailsToggleIdx = collapsedPanelHtml.indexOf("details-toggle");
    expect(collapsedShuttleIdx).toBeGreaterThan(collapsedSearchIdx);
    expect(detailsToggleIdx).toBeGreaterThan(collapsedShuttleIdx);

    const expandedSearchApp = createSSRApp({
      render: () => h(RoomConversationHeader, { ...baseProps, searchExpanded: true }),
    });
    expandedSearchApp.use(createAppI18n("zh-CN"));
    const expandedSearchHtml = await renderToString(expandedSearchApp);
    const searchBoxIndex = expandedSearchHtml.indexOf("conversation-search-actions");
    const expandedShuttleIndex = expandedSearchHtml.indexOf("project-shuttle-trigger");
    expect(searchBoxIndex).toBeGreaterThan(-1);
    expect(expandedShuttleIndex).toBeGreaterThan(searchBoxIndex);
    expect(expandedSearchHtml).not.toContain("details-toggle");

    currentShuttle = makeShuttleState([sampleEntries[0]]);
    const singleDeviceExpandedPanelApp = createSSRApp({
      render: () => h(RoomConversationHeader, { ...baseProps, searchExpanded: true }),
    });
    singleDeviceExpandedPanelApp.use(createAppI18n("zh-CN"));
    const singleDeviceExpandedPanelHtml = await renderToString(singleDeviceExpandedPanelApp);
    expect(singleDeviceExpandedPanelHtml).not.toContain("conversation-title-actions");

    const singleDeviceCollapsedPanelApp = createSSRApp({
      render: () =>
        h(RoomConversationHeader, { ...baseProps, searchExpanded: true, detailsVisible: false }),
    });
    singleDeviceCollapsedPanelApp.use(createAppI18n("zh-CN"));
    const singleDeviceCollapsedPanelHtml = await renderToString(singleDeviceCollapsedPanelApp);
    expect(singleDeviceCollapsedPanelHtml).toContain("conversation-title-actions");
    expect(singleDeviceCollapsedPanelHtml).toContain("details-toggle");
  });

  it("renders git-graph-toggle right after shuttle on desktop regular rooms and hides it on mobile or directMode", async () => {
    currentShuttle = makeShuttleState(sampleEntries);
    const baseProps = {
      mobile: false,
      activeMainTab: "chat" as const,
      searchExpanded: false,
      searchActive: false,
      searchResultsOpen: false,
      searchLoading: false,
      searchResultCount: 0,
      searchHasMore: false,
      searchActiveIndex: -1,
      searchText: "",
      searchDisabled: false,
      drawerOpen: false,
      detailsVisible: false,
      isArchivedChannel: false,
      taskCreateDisabled: false,
      showGitGraphAction: true,
    };

    const desktopApp = createSSRApp({
      render: () => h(RoomConversationHeader, baseProps),
    });
    desktopApp.use(createAppI18n("zh-CN"));
    const desktopHtml = await renderToString(desktopApp);
    const searchIdx = desktopHtml.indexOf("search-toggle");
    const shuttleIdx = desktopHtml.indexOf("project-shuttle-trigger");
    const gitGraphIdx = desktopHtml.indexOf('data-testid="room-open-git-graph"');
    const detailsIdx = desktopHtml.indexOf("details-toggle");
    expect(searchIdx).toBeGreaterThan(-1);
    expect(shuttleIdx).toBeGreaterThan(searchIdx);
    expect(gitGraphIdx).toBeGreaterThan(shuttleIdx);
    expect(detailsIdx).toBeGreaterThan(gitGraphIdx);
    expect(desktopHtml).toContain("git-graph-toggle");
    expect(desktopHtml).toContain('aria-label="打开 Git Graph"');
    expect(desktopHtml.slice(gitGraphIdx, detailsIdx)).toContain("lucide-git-branch");

    // Keeps title actions visible solely for git-graph when search is expanded, single-device, and details open
    currentShuttle = makeShuttleState([sampleEntries[0]]);
    const gitGraphOnlyApp = createSSRApp({
      render: () =>
        h(RoomConversationHeader, {
          ...baseProps,
          searchExpanded: true,
          detailsVisible: true,
        }),
    });
    gitGraphOnlyApp.use(createAppI18n("zh-CN"));
    const gitGraphOnlyHtml = await renderToString(gitGraphOnlyApp);
    expect(gitGraphOnlyHtml).toContain("conversation-title-actions");
    expect(gitGraphOnlyHtml).toContain('data-testid="room-open-git-graph"');

    const mobileApp = createSSRApp({
      render: () => h(RoomConversationHeader, { ...baseProps, mobile: true }),
    });
    mobileApp.use(createAppI18n("zh-CN"));
    const mobileHtml = await renderToString(mobileApp);
    expect(mobileHtml).not.toContain('data-testid="room-open-git-graph"');

    const directApp = createSSRApp({
      render: () => h(RoomConversationHeader, { ...baseProps, directMode: true }),
    });
    directApp.use(createAppI18n("zh-CN"));
    const directHtml = await renderToString(directApp);
    expect(directHtml).not.toContain('data-testid="room-open-git-graph"');
  });

  it("switches to files view and waits for first-time desktop workspace activation before opening Git Graph tab", async () => {
    const { effectScope } = await import("vue");
    const { useWorkspaceMultiRoot } = await import("@/domains/workspace/useWorkspaceMultiRoot");

    const desktopWorkspaceActivatedRoomId = ref("");
    const sidebarView = ref<"channels" | "files">("channels");
    const currentRoomId = ref<string | undefined>("room-1");
    const mobile = ref(false);
    const isDirectCurrentRoom = ref(false);

    const scope = effectScope();
    const workspaceStore = scope.run(() =>
      useWorkspaceMultiRoot({
        roomId: () =>
          desktopWorkspaceActivatedRoomId.value === currentRoomId.value
            ? (currentRoomId.value ?? "")
            : "",
        autoLoad: false,
        autoLoadChanges: false,
      }),
    )!;

    async function handleOpenGitGraphFromHeader(): Promise<void> {
      const roomId = currentRoomId.value;
      if (mobile.value || isDirectCurrentRoom.value || !roomId) {
        return;
      }
      const needsDesktopActivation = desktopWorkspaceActivatedRoomId.value !== roomId;
      desktopWorkspaceActivatedRoomId.value = roomId;
      sidebarView.value = "files";
      if (needsDesktopActivation) {
        await nextTick();
        if (currentRoomId.value !== roomId || mobile.value) {
          return;
        }
      }
      workspaceStore.openGitGraph();
    }

    await handleOpenGitGraphFromHeader();
    expect(sidebarView.value).toBe("files");
    expect(desktopWorkspaceActivatedRoomId.value).toBe("room-1");
    expect(workspaceStore.tabs.value.some((tab) => tab.viewKind === "git-graph")).toBe(true);
    expect(workspaceStore.activeTab.value?.viewKind).toBe("git-graph");

    scope.stop();
  });

  it("omits empty shortcut suffix when cancelled and keeps mobile trigger free of PC shortcut", async () => {
    currentShuttle = makeShuttleState(sampleEntries);
    clearShortcutBinding("shuttle-project-device");

    const desktopApp = createSSRApp({
      render: () => h(ProjectDeviceShuttle, { variant: "desktop" }),
    });
    desktopApp.use(createAppI18n("zh-CN"));
    const desktopHtml = await renderToString(desktopApp);
    expect(desktopHtml).toContain('title="设备穿梭 · leoninew/dotrack"');

    resetKeyboardShortcutsForTest();
    const mobileApp = createSSRApp({
      render: () => h(ProjectDeviceShuttle, { variant: "mobile" }),
    });
    mobileApp.use(createAppI18n("zh-CN"));
    const mobileHtml = await renderToString(mobileApp);
    expect(mobileHtml).toContain('title="设备穿梭 · leoninew/dotrack"');
  });

  it("toggles desktop menu via shortcut, ignores single-device projects, and manages focus", async () => {
    let keydownHandlers: Array<(event: KeyboardEvent) => void> = [];
    const previousFocus = {
      isConnected: true,
      focus: vi.fn(),
    } as unknown as HTMLElement;

    vi.stubGlobal("window", {
      matchMedia: () => ({
        matches: false,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      }),
      addEventListener: (type: string, handler: (event: KeyboardEvent) => void) => {
        if (type === "keydown") {
          keydownHandlers.push(handler);
        }
      },
      removeEventListener: (type: string, handler: (event: KeyboardEvent) => void) => {
        if (type === "keydown") {
          keydownHandlers = keydownHandlers.filter((item) => item !== handler);
        }
      },
    });
    vi.stubGlobal("HTMLElement", class {});
    Object.setPrototypeOf(
      previousFocus,
      (globalThis as unknown as { HTMLElement: { prototype: object } }).HTMLElement.prototype,
    );
    vi.stubGlobal("document", {
      activeElement: previousFocus,
      querySelector: () => null,
    });

    const shuttle = makeShuttleState(sampleEntries);
    currentShuttle = shuttle;

    interface MockNode {
      tag: string;
      parent: MockNode | null;
      children: MockNode[];
    }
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

    const ShuttleMount = {
      ...ProjectDeviceShuttle,
      render: () => null,
    } as unknown as typeof ProjectDeviceShuttle;
    let exposed: InstanceType<typeof ProjectDeviceShuttle> | null = null;
    const container: MockNode = { tag: "root", parent: null, children: [] };
    const app = renderer.createApp({
      render: () =>
        h(ShuttleMount, {
          variant: "desktop",
          ref: (instance: unknown) => {
            exposed = instance as InstanceType<typeof ProjectDeviceShuttle> | null;
          },
        }),
    });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(createAppI18n("zh-CN"));
    app.mount(container);

    // Single-device project ignores shortcut
    (shuttle.visible as unknown as Ref<boolean>).value = false;
    const ignoredEvent = {
      code: "KeyK",
      key: "K",
      ctrlKey: true,
      shiftKey: true,
      metaKey: false,
      altKey: false,
      repeat: false,
      isComposing: false,
      keyCode: 0,
      preventDefault: vi.fn(),
      stopPropagation: vi.fn(),
    } as unknown as KeyboardEvent;
    keydownHandlers.forEach((fn) => fn(ignoredEvent));
    expect(ignoredEvent.preventDefault).not.toHaveBeenCalled();

    // Multi-device project opens menu on Ctrl+Shift+K
    (shuttle.visible as unknown as Ref<boolean>).value = true;
    const openEvent = {
      code: "KeyK",
      key: "K",
      ctrlKey: true,
      shiftKey: true,
      metaKey: false,
      altKey: false,
      repeat: false,
      isComposing: false,
      keyCode: 0,
      preventDefault: vi.fn(),
      stopPropagation: vi.fn(),
    } as unknown as KeyboardEvent;
    keydownHandlers.forEach((fn) => fn(openEvent));
    await nextTick();
    expect(openEvent.preventDefault).toHaveBeenCalledOnce();
    expect(exposed!.desktopMenuOpen).toBe(true);
    expect(shuttle.refreshOnOpen).toHaveBeenCalledOnce();

    // Focuses current item on open-auto-focus and restores previousFocus on close-auto-focus
    const activeItem = { focus: vi.fn() } as unknown as HTMLElement;
    const menuEl = {
      querySelector: vi.fn((selector: string) =>
        selector.includes('aria-current="true"') ? activeItem : null,
      ),
    } as unknown as HTMLElement;
    Object.setPrototypeOf(
      menuEl,
      (globalThis as unknown as { HTMLElement: { prototype: object } }).HTMLElement.prototype,
    );
    const openFocusEvent = {
      target: menuEl,
      currentTarget: menuEl,
      preventDefault: vi.fn(),
    } as unknown as Event;
    exposed!.handleDesktopOpenAutoFocus(openFocusEvent);
    expect(openFocusEvent.preventDefault).toHaveBeenCalledOnce();
    expect(activeItem.focus).toHaveBeenCalledOnce();

    // Pressing ArrowDown/Home/End activates keyboardNavActive; pointermove and close reset it
    expect(exposed!.keyboardNavActive).toBe(false);
    exposed!.handleDesktopMenuKeydown({
      key: "ArrowDown",
      altKey: true,
      ctrlKey: false,
      metaKey: false,
      isComposing: false,
    } as KeyboardEvent);
    expect(exposed!.keyboardNavActive).toBe(false);

    exposed!.handleDesktopMenuKeydown({
      key: "ArrowUp",
      altKey: false,
      ctrlKey: false,
      metaKey: false,
      isComposing: false,
    } as KeyboardEvent);
    expect(exposed!.keyboardNavActive).toBe(true);

    exposed!.handleDesktopMenuPointerMove();
    expect(exposed!.keyboardNavActive).toBe(false);

    exposed!.handleDesktopMenuKeydown({
      key: "Home",
      altKey: false,
      ctrlKey: false,
      metaKey: false,
      isComposing: false,
    } as KeyboardEvent);
    expect(exposed!.keyboardNavActive).toBe(true);

    // Pressing shortcut again closes menu, resets keyboardNavActive, and restores previous focus
    keydownHandlers.forEach((fn) => fn(openEvent));
    await nextTick();
    expect(exposed!.desktopMenuOpen).toBe(false);
    expect(exposed!.keyboardNavActive).toBe(false);
    const closeFocusEvent = { preventDefault: vi.fn() } as unknown as Event;
    exposed!.handleDesktopCloseAutoFocus(closeFocusEvent);
    expect(closeFocusEvent.preventDefault).toHaveBeenCalledOnce();
    expect(previousFocus.focus).toHaveBeenCalledOnce();

    app.unmount();
  });
});
