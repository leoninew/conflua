import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createSSRApp, h, ref, type SetupContext } from "vue";
import { renderToString } from "vue/server-renderer";

import { createAppI18n } from "@/i18n";
import type { RemoteAccessStateSnapshot } from "@/services/remoteAccessBridge";
import { useToastsStore } from "@/stores/toasts";

const clipboard = vi.hoisted(() => ({ copyText: vi.fn<(text: string) => Promise<void>>() }));

vi.mock("@/utils/clipboard", () => clipboard);

const bridgeState = vi.hoisted(() => ({
  available: true,
  snapshot: null as RemoteAccessStateSnapshot | null,
  error: null as string | null,
}));

vi.mock("@/services/remoteAccessBridge", () => ({
  useRemoteAccessBridge: () => ({
    available: ref(bridgeState.available),
    snapshot: ref(bridgeState.snapshot),
    error: ref(bridgeState.error),
    refresh: vi.fn(),
    saveLanConfig: vi.fn(),
    selectGateway: vi.fn(),
    setEnabled: vi.fn(),
    addGateway: vi.fn(),
    updateGateway: vi.fn(),
    deleteGateway: vi.fn(),
  }),
}));

vi.mock("@/components/QrCodeHoverTooltip.vue", () => ({
  default: {
    name: "QrCodeHoverTooltip",
    props: {
      value: { type: String, default: null },
      label: { type: String, required: true },
    },
    setup(_props: Record<string, unknown>, { slots }: SetupContext) {
      return () => slots.default?.();
    },
  },
}));

type CapturedMenuItem = { menu: string; text: string; onSelect?: () => void };
const capturedMenus: Array<{ label: string; items: CapturedMenuItem[] }> = [];
let currentMenuLabel = "";

vi.mock("reka-ui", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  const passthrough = (_props: Record<string, unknown>, { slots }: SetupContext) =>
    slots.default?.();

  return {
    ...actual,
    DialogRoot: () => null,
    DialogPortal: passthrough,
    DialogOverlay: () => null,
    DialogContent: passthrough,
    DialogTitle: passthrough,
    DialogClose: passthrough,
    DialogTrigger: passthrough,
    DropdownMenuRoot: passthrough,
    DropdownMenuTrigger: passthrough,
    DropdownMenuPortal: passthrough,
    DropdownMenuContent: (_props: Record<string, unknown>, { attrs, slots }: SetupContext) => {
      const label = typeof attrs["aria-label"] === "string" ? attrs["aria-label"] : "";
      currentMenuLabel = label;
      capturedMenus.push({ label, items: [] });
      const children = slots.default?.() ?? [];
      currentMenuLabel = "";
      return h("div", { role: "menu", "aria-label": label }, children);
    },
    DropdownMenuItem: (props: Record<string, unknown>, { slots }: SetupContext) => {
      const children = slots.default?.() ?? [];
      const text = children
        .map((child) => (typeof child.children === "string" ? child.children : ""))
        .join("")
        .trim();
      capturedMenus.at(-1)?.items.push({
        menu: currentMenuLabel,
        text,
        onSelect: props.onSelect as (() => void) | undefined,
      });
      return h("div", { role: "menuitem" }, children);
    },
  };
});

import RemoteGatewaysCard from "@/domains/settings/RemoteGatewaysCard.vue";

function makeSnapshot(
  overrides: Partial<RemoteAccessStateSnapshot> = {},
): RemoteAccessStateSnapshot {
  return {
    config: {
      enabled: true,
      gateUrl: "https://conflua.preflite.cn",
      serverDeviceId: "dev-box-01",
      pairingUrl: "https://conflua.preflite.cn/remote/pair?device=dev-box-01",
      hasDeviceSecret: true,
    },
    gateways: [
      {
        id: "gw-1",
        label: "Primary Gate",
        url: "https://conflua.preflite.cn",
      },
      {
        id: "gw-2",
        label: "Backup Gate",
        url: "https://backup.example.com",
      },
    ],
    lan: {
      enabled: false,
      selectedHost: "",
      port: 9082,
      status: "disabled",
      pairingUrl: null,
      enabledInterfaces: [],
      addresses: [],
      lastError: null,
    },
    connectionStatus: "connected",
    lastError: null,
    connectedAt: "2026-12-17T12:00:00Z",
    pendingPairings: [],
    grants: [],
    ...overrides,
  };
}

async function renderCard(): Promise<string> {
  const app = createSSRApp({ render: () => h(RemoteGatewaysCard) });
  app.use(createAppI18n("zh-CN"));
  return renderToString(app);
}

describe("RemoteGatewaysCard copy address menu item", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    setActivePinia(createPinia());
    capturedMenus.length = 0;
    bridgeState.available = true;
    bridgeState.snapshot = makeSnapshot();
    bridgeState.error = null;
    clipboard.copyText.mockReset();
    clipboard.copyText.mockResolvedValue(undefined);
  });

  afterEach(() => {
    vi.clearAllTimers();
    vi.useRealTimers();
  });

  it("shows copy address only in the active gateway more menu and copies its pairing URL", async () => {
    await renderCard();

    expect(capturedMenus).toHaveLength(2);
    expect(capturedMenus[0].items.map((item) => item.text)).toEqual([
      "复制地址",
      "刷新",
      "停用",
      "重命名",
      "删除",
    ]);
    expect(capturedMenus[1].items.map((item) => item.text)).toEqual(["重命名", "删除"]);

    capturedMenus[0].items[0].onSelect?.();
    await Promise.resolve();
    await Promise.resolve();

    expect(clipboard.copyText).toHaveBeenCalledWith(
      "https://conflua.preflite.cn/remote/pair?device=dev-box-01",
    );
    expect(useToastsStore().items.at(-1)).toMatchObject({
      tone: "success",
      message: { key: "remoteAccess.copied" },
    });
  });

  it("omits copy address from all gateway menus when gateway access is disabled", async () => {
    bridgeState.snapshot = makeSnapshot({
      config: {
        enabled: false,
        gateUrl: "",
        serverDeviceId: "dev-box-01",
        pairingUrl: null,
        hasDeviceSecret: false,
      },
    });

    await renderCard();

    expect(capturedMenus).toHaveLength(2);
    expect(capturedMenus[0].items.map((item) => item.text)).toEqual(["重命名", "删除"]);
    expect(capturedMenus[1].items.map((item) => item.text)).toEqual(["重命名", "删除"]);
  });

  it("shows a copy failure toast when copying from the gateway menu fails", async () => {
    clipboard.copyText.mockRejectedValue(new Error("denied"));

    await renderCard();
    capturedMenus[0].items[0].onSelect?.();
    await Promise.resolve();
    await Promise.resolve();

    expect(useToastsStore().items.at(-1)).toMatchObject({
      tone: "error",
      message: { key: "remoteAccess.copyFailed" },
    });
  });
});
