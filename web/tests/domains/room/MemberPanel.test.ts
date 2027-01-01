import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  createRenderer,
  createSSRApp,
  h,
  nextTick,
  ref,
  ssrContextKey,
  type Component,
  type Ref,
  type SetupContext,
  type VNode,
} from "vue";
import { renderToString } from "vue/server-renderer";

import { createAppI18n } from "@/i18n";
import type { MemberGroup } from "@/services/roomApi";

import { isContextMenuOpen, resetContextMenuForTest, useContextMenu } from "@/services/contextMenu";
import { useToastsStore } from "@/stores/toasts";
import { copyText } from "@/utils/clipboard";
import { roomFixture } from "../../fixtures/room";

vi.mock("@/utils/clipboard", () => ({
  copyText: vi.fn().mockResolvedValue(undefined),
}));

type CapturedTreeItem = {
  id: string;
  onSelect?: (event: { preventDefault: () => void }) => void;
  onContextmenu?: (event: MouseEvent) => void;
};

type CapturedMenuItem = {
  menuLabel?: string;
  label: string;
  disabled: boolean;
  onSelect?: () => void;
};

const capturedTreeItems: CapturedTreeItem[] = [];
const capturedMenuItems: CapturedMenuItem[] = [];
const capturedMenuOpenStates: boolean[] = [];
let currentMenuLabel: string | undefined;

vi.mock("reka-ui", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  const passthrough = (_props: Record<string, unknown>, { slots }: SetupContext) =>
    slots.default?.();

  const TreeItem = (props: { value?: { key?: string } }, { attrs, slots }: SetupContext) => {
    const id = String(props.value?.key ?? "");
    const onSelect = attrs.onSelect as
      ((event: { preventDefault: () => void }) => void) | undefined;
    const onContextmenu = attrs.onContextmenu as ((event: MouseEvent) => void) | undefined;
    capturedTreeItems.push({ id, onSelect, onContextmenu });
    return h(
      "div",
      { class: attrs.class, "data-node-key": id },
      slots.default?.({ isExpanded: true, handleToggle: () => {} }),
    );
  };

  const DropdownMenuRoot = (props: { open?: boolean }, { slots }: SetupContext) => {
    capturedMenuOpenStates.push(Boolean(props.open));
    return h("div", { "data-menu-open": String(Boolean(props.open)) }, slots.default?.());
  };

  const DropdownMenuContent = (props: Record<string, unknown>, { attrs, slots }: SetupContext) => {
    const label = attrs["aria-label"] ?? props["aria-label"];
    currentMenuLabel = typeof label === "string" ? label : undefined;
    return h("div", slots.default?.());
  };

  const DropdownMenuItem = (props: Record<string, unknown>, { attrs, slots }: SetupContext) => {
    const rendered = slots.default?.() ?? [];
    const label = rendered
      .map((vnode) => (typeof vnode.children === "string" ? vnode.children : ""))
      .join("")
      .trim();
    const disabled = Boolean(props.disabled ?? attrs.disabled);
    const onSelect = attrs.onSelect as (() => void) | undefined;
    capturedMenuItems.push({ menuLabel: currentMenuLabel, label, disabled, onSelect });
    return h("button", { type: "button", disabled }, rendered);
  };

  return {
    ...actual,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuPortal: passthrough,
    DropdownMenuRoot,
    DropdownMenuTrigger: passthrough,
    TreeItem,
  };
});

import MemberPanel from "@/domains/room/MemberPanel.vue";

async function renderMemberPanel(
  options: {
    readonly?: boolean;
    tapOpensMenu?: boolean;
    batchClosingSessions?: boolean;
    allOffline?: boolean;
    groups?: MemberGroup[];
    onSelect?: ReturnType<typeof vi.fn>;
    onSelectGroup?: ReturnType<typeof vi.fn>;
    onViewMemberDetails?: ReturnType<typeof vi.fn>;
    onViewGroupDetails?: ReturnType<typeof vi.fn>;
    onCloseMemberSessions?: ReturnType<typeof vi.fn>;
    onFilterMemberMessages?: ReturnType<typeof vi.fn>;
  } = {},
): Promise<string> {
  capturedTreeItems.length = 0;
  capturedMenuItems.length = 0;
  capturedMenuOpenStates.length = 0;
  currentMenuLabel = undefined;
  const snapshot = roomFixture();
  if (options.groups) {
    snapshot.groups = options.groups;
  }
  snapshot.members[1]!.presence = "offline";
  if (options.allOffline) {
    for (const member of snapshot.members) {
      if (member.kind === "agent") {
        member.presence = "offline";
      }
    }
  }
  const app = createSSRApp({
    render: () =>
      h(MemberPanel, {
        readonly: options.readonly ?? false,
        tapOpensMenu: options.tapOpensMenu ?? false,
        snapshot,
        groups: options.groups,
        channelId: "channel-1",
        busy: false,
        interruptingMemberIds: [],
        resumingMemberIds: [],
        batchClosingSessions: options.batchClosingSessions ?? false,
        onSelect: options.onSelect,
        onSelectGroup: options.onSelectGroup,
        onViewMemberDetails: options.onViewMemberDetails,
        onViewGroupDetails: options.onViewGroupDetails,
        onCloseMemberSessions: options.onCloseMemberSessions,
        onFilterMemberMessages: options.onFilterMemberMessages,
      }),
  });
  app.use(createPinia());
  app.use(createAppI18n("zh-CN"));
  return renderToString(app);
}

type FakeNode = {
  type: string;
  props: Record<string, unknown>;
  children: FakeNode[];
  parent: FakeNode | null;
};

function mountMemberPanelSetup(options: {
  readonly?: boolean;
  tapOpensMenu?: boolean;
  roomId?: Ref<string>;
  channelId?: Ref<string>;
  onSelect?: ReturnType<typeof vi.fn>;
  onViewMemberDetails?: ReturnType<typeof vi.fn>;
}) {
  const createNode = (type: string): FakeNode => ({ type, props: {}, children: [], parent: null });
  const { createApp } = createRenderer<FakeNode, FakeNode>({
    patchProp(el, key, _prev, next) {
      el.props[key] = next;
    },
    insert(child, parent, anchor) {
      child.parent = parent;
      const idx = anchor ? parent.children.indexOf(anchor) : -1;
      if (idx >= 0) {
        parent.children.splice(idx, 0, child);
      } else {
        parent.children.push(child);
      }
    },
    remove(child) {
      if (!child.parent) {
        return;
      }
      const idx = child.parent.children.indexOf(child);
      if (idx >= 0) {
        child.parent.children.splice(idx, 1);
      }
      child.parent = null;
    },
    createElement: (type) => createNode(type),
    createText: () => createNode("#text"),
    createComment: () => createNode("#comment"),
    setText() {},
    setElementText() {},
    parentNode: (node) => node.parent,
    nextSibling(node) {
      if (!node.parent) {
        return null;
      }
      const idx = node.parent.children.indexOf(node);
      return idx >= 0 ? (node.parent.children[idx + 1] ?? null) : null;
    },
  });

  let setupState: Record<string, unknown> | undefined;
  const MemberPanelForMount = {
    ...MemberPanel,
    ssrRender: undefined,
    render() {
      return h("div");
    },
  } as unknown as Component;

  const root = createNode("root");
  const snapshot = roomFixture();
  const app = createApp({
    render: () =>
      h(MemberPanelForMount, {
        readonly: options.readonly ?? false,
        tapOpensMenu: options.tapOpensMenu ?? false,
        snapshot,
        roomId: options.roomId?.value ?? "room-1",
        channelId: options.channelId?.value ?? "channel-1",
        busy: false,
        interruptingMemberIds: [],
        resumingMemberIds: [],
        onSelect: options.onSelect,
        onViewMemberDetails: options.onViewMemberDetails,
        onVnodeMounted: (vnode: VNode) => {
          setupState = (vnode.component as unknown as { setupState?: Record<string, unknown> })
            ?.setupState;
        },
      }),
  });
  app.provide(ssrContextKey, { modules: new Set() });
  app.use(createPinia());
  app.use(createAppI18n("zh-CN"));
  app.mount(root);

  return {
    snapshot,
    setupState: setupState!,
    unmount: () => app.unmount(),
  };
}

describe("MemberPanel presence visibility", () => {
  beforeEach(() => {
    setActivePinia(createPinia());
  });

  afterEach(() => {
    vi.clearAllMocks();
  });

  it("renders agent member status labels in active channels", async () => {
    const html = await renderMemberPanel({ readonly: false });
    expect(html).toContain("前端 Worker");
    expect(html).toContain("后端 Worker");
    expect(html).toContain("sidebar-member-status");
    expect(html).toContain("忙碌");
    expect(html).toContain("离线");
    expect(html).toContain("空闲");
  });

  it("renders sidebar.unbound for unbound agent members while keeping unknown for bound unknown agents", () => {
    const mount = mountMemberPanelSetup({ readonly: false });
    const memberStatus = mount.setupState.memberStatus as (
      member: (typeof mount.snapshot.members)[number],
    ) => { presence: string; pending: boolean; labelKey: string };
    const baseAgent = mount.snapshot.members[0]!;

    expect(
      memberStatus({
        ...baseAgent,
        kind: "agent",
        sessionId: null,
        presence: "unknown",
      }),
    ).toEqual({
      presence: "unknown",
      pending: false,
      labelKey: "sidebar.unbound",
    });

    expect(
      memberStatus({
        ...baseAgent,
        kind: "agent",
        sessionId: "sess-bound",
        presence: "unknown",
      }),
    ).toEqual({
      presence: "unknown",
      pending: false,
      labelKey: "sidebar.unknown",
    });

    mount.unmount();
  });

  it("omits agent member status labels in archived readonly channels", async () => {
    const html = await renderMemberPanel({ readonly: true });
    expect(html).toContain("前端 Worker");
    expect(html).toContain("后端 Worker");
    expect(html).not.toContain("sidebar-member-status");
    expect(html).not.toContain("sidebar-member-controls");
    expect(html).not.toContain("忙碌");
    expect(html).not.toContain("离线");
    expect(html).not.toContain("空闲");
  });
});

describe("MemberPanel member node click behavior", () => {
  beforeEach(() => {
    setActivePinia(createPinia());
  });

  afterEach(() => {
    vi.clearAllMocks();
  });

  it("selects agent member on desktop click without opening details and exposes view-details in both human and agent row menus", async () => {
    const onSelect = vi.fn();
    const onViewMemberDetails = vi.fn();
    await renderMemberPanel({ tapOpensMenu: false, onSelect, onViewMemberDetails });

    const memberItem = capturedTreeItems.find((item) => item.id === "member:frontend-worker");
    expect(memberItem?.onSelect).toBeTypeOf("function");

    const humanMenuItems = capturedMenuItems.filter((item) => item.menuLabel?.includes("用户"));
    const frontendMenuItems = capturedMenuItems.filter((item) =>
      item.menuLabel?.includes("前端 Worker"),
    );
    expect(humanMenuItems.map((item) => item.label)).toEqual(["查看详情", "过滤消息"]);
    expect(frontendMenuItems.map((item) => item.label)).toEqual([
      "查看详情",
      "发消息",
      "查看活动",
      "过滤消息",
      "打断",
      "复制会话 ID",
    ]);
    expect(capturedMenuOpenStates.every((open) => !open)).toBe(true);

    memberItem!.onSelect!({ preventDefault: vi.fn() });

    expect(onSelect).toHaveBeenCalledOnce();
    expect(onSelect).toHaveBeenCalledWith("frontend-worker");
    expect(onViewMemberDetails).not.toHaveBeenCalled();

    humanMenuItems.find((item) => item.label === "查看详情")?.onSelect?.();
    frontendMenuItems.find((item) => item.label === "查看详情")?.onSelect?.();
    expect(onViewMemberDetails).toHaveBeenCalledTimes(2);
    expect(onViewMemberDetails.mock.calls[0]?.[0]).toMatchObject({ kind: "human" });
    expect(onViewMemberDetails.mock.calls[1]?.[0]).toMatchObject({ id: "frontend-worker" });
  });

  it("opens the row action menu instead of details on mobile tap and exposes view-details inside the menu", async () => {
    const onViewMemberDetails = vi.fn();
    await renderMemberPanel({ tapOpensMenu: true, onViewMemberDetails });

    const memberItem = capturedTreeItems.find((item) => item.id === "member:frontend-worker");
    expect(memberItem?.onSelect).toBeTypeOf("function");

    memberItem!.onSelect!({ preventDefault: vi.fn() });
    expect(onViewMemberDetails).not.toHaveBeenCalled();

    const viewDetailsItem = capturedMenuItems.find(
      (item) => item.menuLabel?.includes("前端 Worker") && item.label === "查看详情",
    );
    expect(viewDetailsItem).toBeDefined();
    viewDetailsItem!.onSelect?.();

    expect(onViewMemberDetails).toHaveBeenCalledOnce();
    expect(onViewMemberDetails.mock.calls[0]?.[0]).toMatchObject({ id: "frontend-worker" });
  });

  it("still opens member details on mobile tap when the channel is archived readonly", async () => {
    const onViewMemberDetails = vi.fn();
    await renderMemberPanel({ readonly: true, tapOpensMenu: true, onViewMemberDetails });

    const memberItem = capturedTreeItems.find((item) => item.id === "member:frontend-worker");
    expect(memberItem?.onSelect).toBeTypeOf("function");

    memberItem!.onSelect!({ preventDefault: vi.fn() });

    expect(onViewMemberDetails).toHaveBeenCalledOnce();
    expect(onViewMemberDetails.mock.calls[0]?.[0]).toMatchObject({ id: "frontend-worker" });
  });

  it("opens the human member menu on mobile active tap, opens details on mobile readonly tap, and selects on desktop click", () => {
    const onSelect = vi.fn();
    const onViewMemberDetails = vi.fn();

    const activeMount = mountMemberPanelSetup({
      tapOpensMenu: true,
      readonly: false,
      onSelect,
      onViewMemberDetails,
    });
    const humanMember = activeMount.snapshot.members.find((item) => item.kind === "human")!;
    const selectHumanActive = activeMount.setupState.selectHumanMember as (
      member: typeof humanMember,
    ) => void;
    selectHumanActive(humanMember);
    expect(onSelect).not.toHaveBeenCalled();
    expect(onViewMemberDetails).not.toHaveBeenCalled();
    expect(activeMount.setupState.openMenuKey).toBe(`member:${humanMember.id}`);
    selectHumanActive(humanMember);
    expect(activeMount.setupState.openMenuKey).toBeNull();
    activeMount.unmount();

    const readonlyMount = mountMemberPanelSetup({
      tapOpensMenu: true,
      readonly: true,
      onSelect,
      onViewMemberDetails,
    });
    const selectHumanReadonly = readonlyMount.setupState.selectHumanMember as (
      member: typeof humanMember,
    ) => void;
    selectHumanReadonly(humanMember);
    expect(onSelect).not.toHaveBeenCalled();
    expect(onViewMemberDetails).toHaveBeenCalledOnce();
    expect(onViewMemberDetails.mock.calls[0]?.[0]).toMatchObject({ kind: "human" });
    readonlyMount.unmount();

    const desktopMount = mountMemberPanelSetup({
      tapOpensMenu: false,
      readonly: false,
      onSelect,
      onViewMemberDetails,
    });
    const selectHumanDesktop = desktopMount.setupState.selectHumanMember as (
      member: typeof humanMember,
    ) => void;
    selectHumanDesktop(humanMember);
    expect(onSelect).toHaveBeenCalledOnce();
    expect(onSelect).toHaveBeenCalledWith(humanMember.id);
    expect(desktopMount.setupState.openMenuKey).toBeNull();
    desktopMount.unmount();
  });

  it("exposes leading view-details in folder menus and supports mobile tap for root and group folders", async () => {
    const group: MemberGroup = { id: "group-1", name: "研发组", parentGroupId: null };
    const onSelectGroup = vi.fn();
    const onViewGroupDetails = vi.fn();

    await renderMemberPanel({
      tapOpensMenu: true,
      groups: [group],
      onSelectGroup,
      onViewGroupDetails,
    });

    const rootItem = capturedTreeItems.find((item) => item.id === "root");
    const groupItem = capturedTreeItems.find((item) => item.id === "group:group-1");
    expect(rootItem?.onSelect).toBeTypeOf("function");
    expect(groupItem?.onSelect).toBeTypeOf("function");

    rootItem!.onSelect!({ preventDefault: vi.fn() });
    groupItem!.onSelect!({ preventDefault: vi.fn() });
    expect(onSelectGroup).not.toHaveBeenCalled();
    expect(onViewGroupDetails).not.toHaveBeenCalled();

    const rootViewDetails = capturedMenuItems.find(
      (item) => item.menuLabel?.includes("全部") && item.label === "查看详情",
    );
    const groupMenuItems = capturedMenuItems.filter((item) => item.menuLabel?.includes("研发组"));
    expect(rootViewDetails).toBeDefined();
    expect(groupMenuItems[0]?.label).toBe("查看详情");

    rootViewDetails!.onSelect?.();
    groupMenuItems[0]!.onSelect?.();
    expect(onViewGroupDetails).toHaveBeenNthCalledWith(1, null);
    expect(onViewGroupDetails).toHaveBeenNthCalledWith(2, group);

    onViewGroupDetails.mockClear();
    await renderMemberPanel({
      readonly: true,
      tapOpensMenu: true,
      groups: [group],
      onSelectGroup,
      onViewGroupDetails,
    });
    capturedTreeItems.find((item) => item.id === "root")!.onSelect!({ preventDefault: vi.fn() });
    capturedTreeItems.find((item) => item.id === "group:group-1")!.onSelect!({
      preventDefault: vi.fn(),
    });
    expect(onSelectGroup).not.toHaveBeenCalled();
    expect(onViewGroupDetails).toHaveBeenNthCalledWith(1, null);
    expect(onViewGroupDetails).toHaveBeenNthCalledWith(2, group);
  });
});

describe("MemberPanel folder batch session close menu", () => {
  beforeEach(() => {
    setActivePinia(createPinia());
  });

  afterEach(() => {
    vi.clearAllMocks();
  });

  it("renders Close all sessions directly above Resume offline members and emits closable members", async () => {
    const onCloseMemberSessions = vi.fn();
    await renderMemberPanel({ onCloseMemberSessions });

    const rootMenuItems = capturedMenuItems.filter((item) => item.menuLabel?.includes("全部"));
    expect(rootMenuItems.map((item) => item.label)).toEqual([
      "查看详情",
      "添加成员",
      "关闭所有会话",
      "批量恢复成员",
    ]);
    const closeAllItem = rootMenuItems[2]!;
    expect(closeAllItem.disabled).toBe(false);

    closeAllItem.onSelect?.();

    expect(onCloseMemberSessions).toHaveBeenCalledOnce();
    expect(onCloseMemberSessions.mock.calls[0]?.[0].map((m: { id: string }) => m.id)).toEqual([
      "test-worker",
    ]);
  });

  it("disables Close all sessions when batchClosingSessions is active or no closable members exist", async () => {
    await renderMemberPanel({ batchClosingSessions: true });
    let rootMenuItems = capturedMenuItems.filter((item) => item.menuLabel?.includes("全部"));
    expect(rootMenuItems[2]!.label).toBe("正在关闭会话…");
    expect(rootMenuItems[2]!.disabled).toBe(true);

    await renderMemberPanel({ allOffline: true });
    rootMenuItems = capturedMenuItems.filter((item) => item.menuLabel?.includes("全部"));
    expect(rootMenuItems[2]!.label).toBe("关闭所有会话");
    expect(rootMenuItems[2]!.disabled).toBe(true);
  });

  it("exposes Filter messages in both human and agent member menus and emits filterMemberMessages", async () => {
    const onFilterMemberMessages = vi.fn();
    await renderMemberPanel({ onFilterMemberMessages });

    const humanFilter = capturedMenuItems.find(
      (item) => item.menuLabel?.includes("用户") && item.label === "过滤消息",
    );
    const agentFilter = capturedMenuItems.find(
      (item) => item.menuLabel?.includes("前端 Worker") && item.label === "过滤消息",
    );
    expect(humanFilter).toBeDefined();
    expect(agentFilter).toBeDefined();

    humanFilter!.onSelect?.();
    agentFilter!.onSelect?.();

    expect(onFilterMemberMessages).toHaveBeenCalledTimes(2);
    expect(onFilterMemberMessages.mock.calls[0]?.[0]).toMatchObject({ kind: "human" });
    expect(onFilterMemberMessages.mock.calls[1]?.[0]).toMatchObject({ id: "frontend-worker" });
  });

  it("renders safely when snapshot is temporarily undefined during uncached channel load", async () => {
    const app = createSSRApp({
      render: () =>
        h(MemberPanel, {
          snapshot: undefined,
          channelId: "ch-uncached",
          members: [],
          groups: [],
          busy: true,
          interruptingMemberIds: [],
          resumingMemberIds: [],
        }),
    });
    app.use(createPinia());
    app.use(createAppI18n("zh-CN"));

    const html = await renderToString(app);
    expect(html).toContain("sidebar-member-list");
  });

  it("resets open menus, drag state, and root folder collapse when switching channels or rooms without remounting", async () => {
    const roomId = ref("room-1");
    const channelId = ref("ch-1");
    const mounted = mountMemberPanelSetup({
      roomId,
      channelId,
    });
    const { setupState } = mounted;

    expect(setupState.expandedKeys).toContain("root");

    // Collapse root, open a member menu, and start a drag in ch-1
    setupState.expandedKeys = [];
    setupState.openMenuKey = "member:frontend-worker";
    setupState.draggingKey = "member:frontend-worker";
    await nextTick();
    expect(setupState.expandedKeys).toEqual([]);
    expect(setupState.openMenuKey).toBe("member:frontend-worker");
    expect(setupState.draggingKey).toBe("member:frontend-worker");

    // Switch channel -> root re-expands and menu/drag state clears
    channelId.value = "ch-2";
    await nextTick();
    expect(setupState.expandedKeys).toContain("root");
    expect(setupState.openMenuKey).toBeNull();
    expect(setupState.draggingKey).toBeUndefined();

    // Collapse root again and switch room -> also resets cleanly
    setupState.expandedKeys = [];
    setupState.openMenuKey = "root";
    roomId.value = "room-2";
    await nextTick();
    expect(setupState.expandedKeys).toContain("root");
    expect(setupState.openMenuKey).toBeNull();

    mounted.unmount();
  });

  it("opens context menu without switching selection, exposes readonly actions in archived channels, and copies session ID", async () => {
    vi.stubGlobal("window", {
      matchMedia: () => ({
        matches: false,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      }),
    });
    const onSelect = vi.fn();
    const onSelectGroup = vi.fn();
    const pinia = createPinia();
    setActivePinia(pinia);

    capturedTreeItems.length = 0;
    const snapshot = roomFixture();
    const agent = snapshot.members[0]!;
    const activeApp = createSSRApp({
      render: () =>
        h(MemberPanel, {
          readonly: false,
          snapshot,
          channelId: "channel-1",
          busy: false,
          interruptingMemberIds: [],
          resumingMemberIds: [],
          onSelect,
          onSelectGroup,
        }),
    });
    activeApp.use(pinia);
    activeApp.use(createAppI18n("zh-CN"));
    await renderToString(activeApp);

    const agentNode = capturedTreeItems.find((item) => item.id === `member:${agent.id}`);
    agentNode?.onContextmenu?.({
      clientX: 80,
      clientY: 120,
      currentTarget: null,
      preventDefault: vi.fn(),
      stopPropagation: vi.fn(),
    } as unknown as MouseEvent);

    expect(isContextMenuOpen()).toBe(true);
    expect(onSelect).not.toHaveBeenCalled();
    expect(onSelectGroup).not.toHaveBeenCalled();

    const copyItem = useContextMenu().state.items.find((item) => item.id === "copySessionId");
    expect(copyItem).toBeDefined();
    if (copyItem && copyItem.kind !== "separator" && copyItem.kind !== "submenu") {
      await copyItem.onSelect();
    }
    expect(copyText).toHaveBeenCalledWith(agent.sessionId);
    expect(useToastsStore(pinia).items.at(-1)?.message.key).toBe("sidebar.sessionIdCopied");

    // Archived readonly mode hides write actions on right-click while retaining read-only entries
    resetContextMenuForTest();
    capturedTreeItems.length = 0;
    const readonlyApp = createSSRApp({
      render: () =>
        h(MemberPanel, {
          readonly: true,
          snapshot,
          channelId: "channel-1",
          busy: false,
          interruptingMemberIds: [],
          resumingMemberIds: [],
          onSelect,
          onSelectGroup,
        }),
    });
    readonlyApp.use(pinia);
    readonlyApp.use(createAppI18n("zh-CN"));
    await renderToString(readonlyApp);

    const readonlyAgentNode = capturedTreeItems.find((item) => item.id === `member:${agent.id}`);
    readonlyAgentNode?.onContextmenu?.({
      clientX: 80,
      clientY: 120,
      currentTarget: null,
      preventDefault: vi.fn(),
      stopPropagation: vi.fn(),
    } as unknown as MouseEvent);
    expect(useContextMenu().state.items.map((item) => item.id ?? item.kind)).toEqual([
      "viewDetails",
      "filterMessages",
      "sidebar-sep-2",
      "copySessionId",
    ]);

    const readonlyRootNode = capturedTreeItems.find((item) => item.id === "root");
    readonlyRootNode?.onContextmenu?.({
      clientX: 80,
      clientY: 120,
      currentTarget: null,
      preventDefault: vi.fn(),
      stopPropagation: vi.fn(),
    } as unknown as MouseEvent);
    expect(useContextMenu().state.items.map((item) => item.id)).toEqual(["viewDetails"]);

    resetContextMenuForTest();
    vi.unstubAllGlobals();
  });
});
