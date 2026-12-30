import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createSSRApp, h, type SetupContext } from "vue";
import { renderToString } from "vue/server-renderer";

import { createAppI18n } from "@/i18n";

import { roomFixture } from "../../fixtures/room";

type CapturedTreeItem = {
  id: string;
  onSelect?: (event: { preventDefault: () => void }) => void;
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
    capturedTreeItems.push({ id, onSelect });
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
    onSelect?: ReturnType<typeof vi.fn>;
    onViewMemberDetails?: ReturnType<typeof vi.fn>;
    onCloseMemberSessions?: ReturnType<typeof vi.fn>;
    onFilterMemberMessages?: ReturnType<typeof vi.fn>;
  } = {},
): Promise<string> {
  capturedTreeItems.length = 0;
  capturedMenuItems.length = 0;
  capturedMenuOpenStates.length = 0;
  currentMenuLabel = undefined;
  const snapshot = roomFixture();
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
        channelId: "channel-1",
        busy: false,
        interruptingMemberIds: [],
        resumingMemberIds: [],
        batchClosingSessions: options.batchClosingSessions ?? false,
        onSelect: options.onSelect,
        onViewMemberDetails: options.onViewMemberDetails,
        onCloseMemberSessions: options.onCloseMemberSessions,
        onFilterMemberMessages: options.onFilterMemberMessages,
      }),
  });
  app.use(createPinia());
  app.use(createAppI18n("zh-CN"));
  return renderToString(app);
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
      "添加成员",
      "关闭所有会话",
      "批量恢复成员",
    ]);
    const closeAllItem = rootMenuItems[1]!;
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
    expect(rootMenuItems[1]!.label).toBe("正在关闭会话…");
    expect(rootMenuItems[1]!.disabled).toBe(true);

    await renderMemberPanel({ allOffline: true });
    rootMenuItems = capturedMenuItems.filter((item) => item.menuLabel?.includes("全部"));
    expect(rootMenuItems[1]!.label).toBe("关闭所有会话");
    expect(rootMenuItems[1]!.disabled).toBe(true);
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
});
