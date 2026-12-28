import { createPinia, setActivePinia } from "pinia";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { createSSRApp, h, type SetupContext } from "vue";
import { renderToString } from "vue/server-renderer";

import {
  buildSettingsDeviceGroups,
  type SettingsDeviceGroup,
} from "@/domains/settings/settingsDeviceGroups";
import type { UnifiedDeviceRow } from "@/domains/settings/unifiedDeviceTypes";
import { createAppI18n } from "@/i18n";
import { useToastsStore } from "@/stores/toasts";

const clipboard = vi.hoisted(() => ({ copyText: vi.fn<(text: string) => Promise<void>>() }));

vi.mock("@/utils/clipboard", () => clipboard);

type CapturedMenuItem = { text: string; onSelect?: () => void };
const menuItems: CapturedMenuItem[] = [];

vi.mock("reka-ui", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  const passthrough = (_props: Record<string, unknown>, { slots }: SetupContext) =>
    slots.default?.();

  return {
    ...actual,
    DropdownMenuRoot: passthrough,
    DropdownMenuTrigger: passthrough,
    DropdownMenuPortal: passthrough,
    DropdownMenuContent: passthrough,
    DropdownMenuItem: (props: Record<string, unknown>, { slots }: SetupContext) => {
      const children = slots.default?.() ?? [];
      const text = children
        .map((child) => (typeof child.children === "string" ? child.children : ""))
        .join("")
        .trim();
      menuItems.push({ text, onSelect: props.onSelect as (() => void) | undefined });
      return h("div", { role: "menuitem" }, children);
    },
  };
});

import SettingsDeviceGroupCard from "@/domains/settings/SettingsDeviceGroupCard.vue";

function makeDeviceRow(overrides: Partial<UnifiedDeviceRow>): UnifiedDeviceRow {
  return {
    id: "row-1",
    label: "Workstation",
    icon: "monitor-cloud",
    isLocalSelf: false,
    channels: [
      {
        id: "row-1",
        mode: "lan",
        origin: "http://10.126.126.2:9082",
        title: "http://10.126.126.2:9082",
        active: false,
        authorized: true,
      },
    ],
    address: "http://10.126.126.2:9082",
    isCurrent: false,
    canSwitch: true,
    canRefresh: true,
    canRename: true,
    canRemove: true,
    removeDisabled: false,
    statusBadge: "authorized",
    liveStatus: "online",
    source: "local-peer",
    serverDeviceId: "workstation-1",
    ...overrides,
  };
}

async function renderCard(
  group: SettingsDeviceGroup,
  options: {
    busy?: boolean;
    activeSwitchingId?: string | null;
    activeRefreshingId?: string | null;
  } = {},
): Promise<string> {
  const app = createSSRApp({
    render: () =>
      h(SettingsDeviceGroupCard, {
        group,
        busy: options.busy ?? false,
        activeSwitchingId: options.activeSwitchingId ?? null,
        activeRefreshingId: options.activeRefreshingId ?? null,
      }),
  });
  app.use(createAppI18n("zh-CN"));
  return renderToString(app);
}

function copyItems(): CapturedMenuItem[] {
  return menuItems.filter((item) => item.text === "复制地址");
}

describe("SettingsDeviceGroupCard copy address menu item", () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    menuItems.length = 0;
    clipboard.copyText.mockReset();
    clipboard.copyText.mockResolvedValue(undefined);
  });

  it("copies the single endpoint address from the more menu", async () => {
    const group = buildSettingsDeviceGroups([
      makeDeviceRow({ id: "single-lan", label: "Office Box", serverDeviceId: "office-box" }),
    ])[0] as SettingsDeviceGroup;

    await renderCard(group);
    expect(menuItems.map((item) => item.text)).toEqual(["刷新", "复制地址", "重命名", "移除设备"]);

    copyItems()[0].onSelect?.();
    await Promise.resolve();
    await Promise.resolve();
    expect(clipboard.copyText).toHaveBeenCalledWith("http://10.126.126.2:9082");
    expect(useToastsStore().items.at(-1)).toMatchObject({
      tone: "success",
      message: { key: "remoteAccess.copied" },
    });
  });

  it("renders flat cards with right-side channel badges and copies each endpoint address", async () => {
    const groups = buildSettingsDeviceGroups([
      makeDeviceRow({
        id: "multi-lan",
        label: "Studio",
        serverDeviceId: "studio-01",
        channels: [
          {
            id: "multi-lan",
            mode: "lan",
            origin: "http://10.126.126.8:9082",
            title: "http://10.126.126.8:9082",
            active: false,
            authorized: true,
          },
        ],
        address: "http://10.126.126.8:9082",
      }),
      makeDeviceRow({
        id: "multi-gate",
        label: "Studio",
        serverDeviceId: "studio-01",
        liveStatus: "offline",
        channels: [
          {
            id: "multi-gate",
            mode: "gate",
            origin: "https://conflua.preflite.cn",
            title: "https://conflua.preflite.cn",
            active: false,
            authorized: true,
          },
        ],
        address: "https://conflua.preflite.cn",
      }),
    ]);
    expect(groups).toHaveLength(2);

    const lanHtml = await renderCard(groups[0]);
    const gateHtml = await renderCard(groups[1]);
    expect(lanHtml).toContain("remote-channel-badge");
    expect(lanHtml).toContain("局域网");
    expect(gateHtml).toContain("remote-channel-badge");
    expect(gateHtml).toContain("网关");
    expect(gateHtml).toContain("离线");

    const items = copyItems();
    expect(items).toHaveLength(2);

    items[0].onSelect?.();
    items[1].onSelect?.();
    await Promise.resolve();
    expect(clipboard.copyText.mock.calls).toEqual([
      ["http://10.126.126.8:9082"],
      ["https://conflua.preflite.cn/remote/pair?device=studio-01"],
    ]);
  });

  it("shows a copy failure toast when the clipboard write fails", async () => {
    clipboard.copyText.mockRejectedValue(new Error("denied"));
    const group = buildSettingsDeviceGroups([
      makeDeviceRow({ id: "single-lan", label: "Office Box", serverDeviceId: "office-box" }),
    ])[0] as SettingsDeviceGroup;

    await renderCard(group);
    copyItems()[0].onSelect?.();
    await Promise.resolve();
    await Promise.resolve();
    expect(useToastsStore().items.at(-1)).toMatchObject({
      tone: "error",
      message: { key: "remoteAccess.copyFailed" },
    });
  });

  it("renders refreshing status and disables menu when activeRefreshingId matches a remote device", async () => {
    const group = buildSettingsDeviceGroups([
      makeDeviceRow({ id: "active-gate", label: "Studio", isCurrent: true }),
    ])[0] as SettingsDeviceGroup;

    const html = await renderCard(group, { busy: true, activeRefreshingId: "active-gate" });
    expect(html).toContain("is-refreshing");
    expect(html).toContain("正在刷新…");
    expect(html).toContain('aria-busy="true"');
    expect(html).toContain("disabled");
  });

  it("renders refresh menu and refreshing status for standalone current local device only when canRefresh is true", async () => {
    const refreshableLocal = buildSettingsDeviceGroups([
      makeDeviceRow({
        id: "__local__",
        label: "本机",
        isLocalSelf: true,
        isCurrent: true,
        canSwitch: false,
        canRefresh: true,
        canRename: false,
        canRemove: false,
        channels: [],
        source: "local-self",
      }),
    ])[0] as SettingsDeviceGroup;

    const html = await renderCard(refreshableLocal, {
      busy: true,
      activeRefreshingId: "__local__",
    });
    expect(html).toContain("is-refreshing");
    expect(html).toContain("正在刷新…");
    expect(menuItems.map((item) => item.text)).toEqual(["刷新"]);

    menuItems.length = 0;
    const staticLocal = buildSettingsDeviceGroups([
      makeDeviceRow({
        id: "__local__",
        label: "本机",
        isLocalSelf: true,
        isCurrent: true,
        canSwitch: false,
        canRefresh: false,
        canRename: false,
        canRemove: false,
        channels: [],
        source: "local-self",
      }),
    ])[0] as SettingsDeviceGroup;
    const staticHtml = await renderCard(staticLocal);
    expect(staticHtml).not.toContain("entity-card-more");
    expect(menuItems).toEqual([]);
  });
});
