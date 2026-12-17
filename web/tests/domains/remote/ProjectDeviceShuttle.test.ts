import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createSSRApp, h, ref, type SetupContext } from "vue";
import { renderToString } from "vue/server-renderer";

import type { ShuttleDeviceEntry } from "@/domains/remote/projectShuttle";
import type { ProjectShuttleState } from "@/domains/remote/useProjectShuttle";
import { createAppI18n } from "@/i18n";

let currentShuttle: ProjectShuttleState | undefined;
let openChangeHandlers: Array<(open: boolean) => void> = [];
let selectedHandlers: Array<() => void> = [];
let tooltipRenderCount = 0;

vi.mock("@/domains/remote/useProjectShuttle", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  return {
    ...actual,
    useOptionalProjectShuttle: () => currentShuttle,
  };
});

vi.mock("@/components/AppTooltip.vue", () => ({
  default: {
    name: "AppTooltip",
    setup(_props: Record<string, unknown>, { slots }: SetupContext) {
      tooltipRenderCount += 1;
      return () => slots.default?.();
    },
  },
}));

vi.mock("reka-ui", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  const passthrough = (_props: Record<string, unknown>, { slots }: SetupContext) =>
    slots.default?.();

  const DropdownMenuRoot = (_props: Record<string, unknown>, { attrs, slots }: SetupContext) => {
    const handler = attrs["onUpdate:open"];
    if (typeof handler === "function") {
      openChangeHandlers.push(handler as (open: boolean) => void);
    }
    return slots.default?.();
  };

  const DropdownMenuTrigger = (_props: Record<string, unknown>, { attrs, slots }: SetupContext) =>
    h("button", { type: "button", ...attrs }, slots.default?.());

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
    DropdownMenuContent: passthrough,
    DropdownMenuSeparator: () => h("hr"),
    DropdownMenuGroup: passthrough,
    DropdownMenuLabel: passthrough,
    DropdownMenuItem,
    TabsList: passthrough,
    TabsTrigger: passthrough,
  };
});

import ProjectDeviceShuttle from "@/domains/remote/ProjectDeviceShuttle.vue";
import RoomConversationHeader from "@/domains/room/RoomConversationHeader.vue";

function makeShuttleState(
  entries: ShuttleDeviceEntry[],
  overrides: Partial<{ loading: boolean; refreshing: boolean }> = {},
): ProjectShuttleState {
  return {
    mode: ref("desktop") as unknown as ProjectShuttleState["mode"],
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
    tooltipRenderCount = 0;
  });

  afterEach(() => {
    vi.clearAllMocks();
  });

  it("renders desktop trigger directly inside DropdownMenuRoot without Tooltip PopperRoot shadowing", async () => {
    const shuttle = makeShuttleState(sampleEntries);
    currentShuttle = shuttle;

    const app = createSSRApp({
      render: () => h(ProjectDeviceShuttle, { variant: "desktop" }),
    });
    app.use(createAppI18n("zh-CN"));
    const html = await renderToString(app);

    // Must not wrap DropdownMenuTrigger in AppTooltip, which shadows DropdownMenu's PopperRoot.
    expect(tooltipRenderCount).toBe(0);
    expect(html).toContain("icon-button project-shuttle-trigger");
    expect(html).toContain('title="同项目设备 · leoninew/dotrack"');
    expect(html).not.toContain("project-shuttle-trigger-label");
    expect(html).not.toContain("project-shuttle-trigger-count");
    expect(html).not.toContain("跨设备");
    expect(html).toContain("project-shuttle-refresh-button");
    expect(html).not.toContain("is-spinning");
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

    expect(html).not.toContain("project-shuttle-trigger");
    expect(tooltipRenderCount).toBe(0);
  });

  it("keeps desktop shuttle icon to the right of search in both collapsed and expanded header states", async () => {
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
      isArchivedChannel: false,
      taskCreateDisabled: false,
    };

    const collapsedApp = createSSRApp({
      render: () => h(RoomConversationHeader, { ...baseProps, searchExpanded: false }),
    });
    collapsedApp.use(createAppI18n("zh-CN"));
    const collapsedHtml = await renderToString(collapsedApp);
    const searchButtonIndex = collapsedHtml.indexOf("search-toggle");
    const collapsedShuttleIndex = collapsedHtml.indexOf("project-shuttle-trigger");
    expect(searchButtonIndex).toBeGreaterThan(-1);
    expect(collapsedShuttleIndex).toBeGreaterThan(searchButtonIndex);

    const expandedApp = createSSRApp({
      render: () => h(RoomConversationHeader, { ...baseProps, searchExpanded: true }),
    });
    expandedApp.use(createAppI18n("zh-CN"));
    const expandedHtml = await renderToString(expandedApp);
    const searchBoxIndex = expandedHtml.indexOf("conversation-search-actions");
    const expandedShuttleIndex = expandedHtml.indexOf("project-shuttle-trigger");
    expect(searchBoxIndex).toBeGreaterThan(-1);
    expect(expandedShuttleIndex).toBeGreaterThan(searchBoxIndex);
    expect(expandedHtml).not.toContain("is-details-only");

    currentShuttle = makeShuttleState([sampleEntries[0]]);
    const singleDeviceExpandedApp = createSSRApp({
      render: () => h(RoomConversationHeader, { ...baseProps, searchExpanded: true }),
    });
    singleDeviceExpandedApp.use(createAppI18n("zh-CN"));
    const singleDeviceExpandedHtml = await renderToString(singleDeviceExpandedApp);
    expect(singleDeviceExpandedHtml).toContain("is-details-only");
  });
});
