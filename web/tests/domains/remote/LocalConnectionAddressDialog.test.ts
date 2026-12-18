import { createPinia, setActivePinia } from "pinia";
import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  createRenderer,
  createSSRApp,
  h,
  ref,
  ssrContextKey,
  type Component,
  type SetupContext,
  type VNode,
} from "vue";
import { renderToString } from "vue/server-renderer";

import type { LocalConnectionAddressSnapshot } from "@/domains/remote/localConnectionAddresses";
import { createAppI18n } from "@/i18n";
import { renderQrSvg } from "@/utils/qrCode";

const bridgeSnapshot = ref<LocalConnectionAddressSnapshot | null>(null);
const bridgeError = ref<string | null>(null);
const bridgeRefresh = vi.fn().mockResolvedValue(undefined);
const copyTextMock = vi.fn().mockResolvedValue(undefined);
const routerPushMock = vi.fn().mockResolvedValue(undefined);

vi.mock("@/services/remoteAccessBridge", () => ({
  useRemoteAccessBridge: () => ({
    snapshot: bridgeSnapshot,
    error: bridgeError,
    refresh: bridgeRefresh,
  }),
}));

vi.mock("@/utils/clipboard", () => ({
  copyText: (...args: unknown[]) => copyTextMock(...args),
}));

vi.mock("vue-router", () => ({
  useRouter: () => ({
    push: routerPushMock,
  }),
}));

vi.mock("reka-ui", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  const passthrough = (_props: Record<string, unknown>, { slots }: SetupContext) =>
    slots.default?.();

  return {
    ...actual,
    TooltipProvider: passthrough,
    TooltipRoot: passthrough,
    TooltipTrigger: passthrough,
    TooltipPortal: passthrough,
    TooltipContent: (_props: Record<string, unknown>, { attrs, slots }: SetupContext) =>
      h("div", { role: "tooltip", class: attrs.class }, slots.default?.()),
    TooltipArrow: () => h("span", { class: "tooltip-arrow-stub" }),
  };
});

vi.mock("@/components/AppDialog.vue", () => ({
  default: {
    name: "AppDialog",
    props: { open: Boolean, title: String },
    setup(props: { open: boolean; title: string }, { slots }: SetupContext) {
      return () =>
        props.open ? h("div", { "data-dialog": props.title }, slots.default?.()) : null;
    },
  },
}));

vi.mock("@/components/AppIcon.vue", () => ({
  default: {
    name: "AppIcon",
    props: { name: { type: String, required: true } },
    render(this: { name: string }) {
      return h("span", { "data-icon": this.name });
    },
  },
}));

vi.mock("@/components/AppLoading.vue", () => ({
  default: {
    name: "AppLoading",
    setup(_props: Record<string, unknown>, { slots }: SetupContext) {
      return () => h("div", { class: "loading-stub" }, slots.default?.());
    },
  },
}));

vi.mock("@/components/AppSpinner.vue", () => ({
  default: {
    name: "AppSpinner",
    render: () => h("span", { "data-spinner": "true" }),
  },
}));

import LocalConnectionAddressDialog from "@/domains/remote/LocalConnectionAddressDialog.vue";

function makeSnapshot(
  overrides: Partial<LocalConnectionAddressSnapshot> = {},
): LocalConnectionAddressSnapshot {
  return {
    lan: {
      enabled: true,
      status: "listening",
      lastError: null,
      selectedHost: "192.168.1.20",
      addresses: [{ host: "192.168.1.20", label: "WLAN" }],
      pairingUrl: "http://192.168.1.20:9082",
    },
    config: {
      enabled: true,
      gateUrl: "https://gate.example.com",
      serverDeviceId: "pc-home-01",
      pairingUrl: "https://gate.example.com/remote/pair?device=pc-home-01",
    },
    connectionStatus: "connected",
    lastError: null,
    ...overrides,
  };
}

async function renderDialog(locale: "zh-CN" | "en" = "zh-CN"): Promise<string> {
  const app = createSSRApp({
    render: () =>
      h(LocalConnectionAddressDialog, {
        open: true,
        localLabel: "Studio PC",
      }),
  });
  app.use(createPinia());
  app.use(createAppI18n(locale));
  return renderToString(app);
}

describe("LocalConnectionAddressDialog compact list with hover QR tooltips", () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    bridgeSnapshot.value = null;
    bridgeError.value = null;
    bridgeRefresh.mockClear();
    copyTextMock.mockReset();
    copyTextMock.mockResolvedValue(undefined);
    routerPushMock.mockReset();
    routerPushMock.mockResolvedValue(undefined);
  });

  it("renders compact LAN & GATE list rows without QR card, encoding exact standard URLs in hover tooltips", async () => {
    const lanUrl = "http://192.168.1.20:9082";
    const gateUrl = "https://gate.example.com/remote/pair?device=pc-home-01";
    bridgeSnapshot.value = makeSnapshot();

    const html = await renderDialog("zh-CN");
    expect(html).toContain('class="local-address-endpoints" aria-label="Studio PC"');
    expect(html).toContain(lanUrl);
    expect(html).toContain(gateUrl);
    expect((html.match(/local-address-qr-trigger/g) ?? []).length).toBe(2);
    expect((html.match(/local-address-copy/g) ?? []).length).toBe(2);
    expect(html).toContain('aria-label="局域网 连接二维码"');
    expect(html).toContain('aria-label="网关 连接二维码"');
    expect(html).toContain('aria-label="复制局域网连接地址"');
    expect(html).toContain('aria-label="复制网关连接地址"');
    expect(html).toContain(renderQrSvg(lanUrl).pathData);
    expect(html).toContain(renderQrSvg(gateUrl).pathData);
    expect(html).toContain("width:156px;height:156px;");
    expect(html).not.toContain("token=");
  });

  it("renders a row with hover QR and copy action for each enabled LAN adapter alongside GATE", async () => {
    const wlanUrl = "http://192.168.1.20:9082";
    const ethUrl = "http://10.0.0.5:9082";
    const gateUrl = "https://gate.example.com/remote/pair?device=pc-home-01";
    bridgeSnapshot.value = makeSnapshot({
      lan: {
        enabled: true,
        status: "listening",
        lastError: null,
        selectedHost: "192.168.1.20",
        enabledInterfaces: ["192.168.1.20", "10.0.0.5"],
        addresses: [
          {
            host: "192.168.1.20",
            label: "WLAN",
            url: wlanUrl,
            preferred: true,
            enabled: true,
            listening: true,
            isVirtual: false,
            error: null,
          },
          {
            host: "10.0.0.5",
            label: "Ethernet",
            url: ethUrl,
            preferred: false,
            enabled: true,
            listening: false,
            isVirtual: false,
            error: "Address already in use",
          },
          {
            host: "192.168.56.1",
            label: "VirtualBox",
            url: "http://192.168.56.1:9082",
            preferred: false,
            enabled: false,
            listening: false,
            isVirtual: true,
            error: null,
          },
        ],
        pairingUrl: wlanUrl,
      },
    });

    const html = await renderDialog("zh-CN");
    expect(html).toContain(wlanUrl);
    expect(html).toContain(ethUrl);
    expect(html).toContain(gateUrl);
    expect(html).not.toContain("http://192.168.56.1:9082");
    expect(html).toContain("WLAN");
    expect(html).toContain("Ethernet");
    expect(html).toContain("Address already in use");
    expect(html).toContain('aria-label="局域网 · WLAN 连接二维码"');
    expect(html).toContain('aria-label="局域网 · Ethernet 连接二维码"');
    expect(html).toContain('aria-label="复制局域网 · WLAN连接地址"');
    expect(html).toContain('aria-label="复制局域网 · Ethernet连接地址"');
    expect((html.match(/local-address-qr-trigger/g) ?? []).length).toBe(3);
    expect((html.match(/local-address-copy/g) ?? []).length).toBe(3);
    expect(html).toContain(renderQrSvg(wlanUrl).pathData);
    expect(html).toContain(renderQrSvg(ethUrl).pathData);
    expect(html).toContain(renderQrSvg(gateUrl).pathData);
  });

  it("renders a row with tag, status, hover QR, copy action, and row error for each enabled gateway", async () => {
    const defaultUrl = "https://conflua.preflite.cn/remote/pair?device=pc-home-01";
    const corpUrl = "https://gate.corp.example/remote/pair?device=pc-home-01";
    bridgeSnapshot.value = makeSnapshot({
      config: {
        enabled: true,
        gateUrl: "https://conflua.preflite.cn",
        serverDeviceId: "pc-home-01",
        pairingUrl: defaultUrl,
      },
      gateways: [
        {
          id: "gw-1",
          label: "Default Gate",
          url: "https://conflua.preflite.cn",
          enabled: true,
          connectionStatus: "connected",
          lastError: null,
          connectedAt: "2026-12-18T12:00:00Z",
          pairingUrl: defaultUrl,
        },
        {
          id: "gw-2",
          label: "Corp Gate",
          url: "https://gate.corp.example",
          enabled: true,
          connectionStatus: "error",
          lastError: "Gateway timeout",
          connectedAt: null,
          pairingUrl: corpUrl,
        },
        {
          id: "gw-3",
          label: "Backup Gate",
          url: "https://gate.backup.example",
          enabled: false,
          connectionStatus: "disabled",
          lastError: null,
          connectedAt: null,
          pairingUrl: null,
        },
      ],
    });

    const html = await renderDialog("zh-CN");
    expect(html).toContain(defaultUrl);
    expect(html).toContain(corpUrl);
    expect(html).not.toContain("https://gate.backup.example");
    expect(html).toContain("Default Gate");
    expect(html).toContain("Corp Gate");
    expect(html).toContain("Gateway timeout");
    expect(html).toContain('aria-label="网关 · Default Gate 连接二维码"');
    expect(html).toContain('aria-label="网关 · Corp Gate 连接二维码"');
    expect(html).toContain('aria-label="复制网关 · Default Gate连接地址"');
    expect(html).toContain('aria-label="复制网关 · Corp Gate连接地址"');
    // 1 LAN + 2 enabled GATE rows
    expect((html.match(/local-address-qr-trigger/g) ?? []).length).toBe(3);
    expect((html.match(/local-address-copy/g) ?? []).length).toBe(3);
    expect(html).toContain(renderQrSvg(defaultUrl).pathData);
    expect(html).toContain(renderQrSvg(corpUrl).pathData);
  });

  it("falls back to single unavailable LAN row when all multi-adapter entries are disabled", async () => {
    bridgeSnapshot.value = makeSnapshot({
      lan: {
        enabled: false,
        status: "disabled",
        lastError: null,
        selectedHost: null,
        enabledInterfaces: [],
        addresses: [
          {
            host: "192.168.1.20",
            label: "WLAN",
            url: "http://192.168.1.20:9082",
            preferred: true,
            enabled: false,
            listening: false,
            isVirtual: false,
            error: null,
          },
        ],
        pairingUrl: null,
      },
    });

    const html = await renderDialog("zh-CN");
    expect(html).toContain("局域网访问已停用，可在连接设置中开启。");
    expect(html).not.toContain("http://192.168.1.20:9082");
    expect((html.match(/local-address-qr-trigger/g) ?? []).length).toBe(1);
    expect((html.match(/local-address-copy/g) ?? []).length).toBe(1);
  });

  it("omits QR triggers and copy buttons on unavailable rows while keeping connecting status and messages", async () => {
    const gateUrl = "https://gate.example.com/remote/pair?device=pc-home-01";
    bridgeSnapshot.value = makeSnapshot({
      lan: {
        enabled: false,
        status: "disabled",
        lastError: null,
        selectedHost: null,
        addresses: [],
        pairingUrl: null,
      },
      config: {
        enabled: true,
        gateUrl: "https://gate.example.com",
        serverDeviceId: "pc-home-01",
        pairingUrl: gateUrl,
      },
      connectionStatus: "connecting",
    });

    const partialHtml = await renderDialog("zh-CN");
    expect(partialHtml).toContain("局域网访问已停用，可在连接设置中开启。");
    expect(partialHtml).toContain('data-spinner="true"');
    expect((partialHtml.match(/local-address-qr-trigger/g) ?? []).length).toBe(1);
    expect((partialHtml.match(/local-address-copy/g) ?? []).length).toBe(1);
    expect(partialHtml).toContain(renderQrSvg(gateUrl).pathData);

    // Both unavailable -> zero QR triggers, zero QR SVGs, both unavailable hints shown
    bridgeSnapshot.value = makeSnapshot({
      lan: {
        enabled: false,
        status: "disabled",
        lastError: null,
        selectedHost: null,
        addresses: [],
        pairingUrl: null,
      },
      config: {
        enabled: false,
        gateUrl: "",
        serverDeviceId: "",
        pairingUrl: null,
      },
      connectionStatus: "disconnected",
    });

    const emptyHtml = await renderDialog("en");
    expect(emptyHtml).not.toContain("local-address-qr-trigger");
    expect(emptyHtml).not.toContain("local-address-copy");
    expect(emptyHtml).not.toContain('role="img"');
    expect(emptyHtml).toContain("LAN access is disabled. Enable it in Connection settings.");
    expect(emptyHtml).toContain(
      "GATE access is disabled. Enable a gateway in Connection settings.",
    );
  });

  it("copies addresses and closes dialog before navigating to connection settings", async () => {
    const lanUrl = "http://192.168.1.20:9082";
    bridgeSnapshot.value = makeSnapshot();

    interface MockNode {
      tag: string;
      parent: MockNode | null;
      children: MockNode[];
    }
    const renderer = createRenderer<MockNode, MockNode>({
      patchProp: () => undefined,
      insert(child, parent, anchor) {
        child.parent = parent;
        if (anchor) {
          const index = parent.children.indexOf(anchor);
          if (index !== -1) {
            parent.children.splice(index, 0, child);
            return;
          }
        }
        parent.children.push(child);
      },
      remove(child) {
        const parent = child.parent;
        if (parent) {
          const index = parent.children.indexOf(child);
          if (index !== -1) {
            parent.children.splice(index, 1);
          }
          child.parent = null;
        }
      },
      createElement: (tag): MockNode => ({ tag, parent: null, children: [] }),
      createText: (): MockNode => ({ tag: "#text", parent: null, children: [] }),
      createComment: (): MockNode => ({ tag: "#comment", parent: null, children: [] }),
      setText: () => undefined,
      setElementText: () => undefined,
      parentNode: (node) => node.parent,
      nextSibling: (node) => {
        const parent = node.parent;
        if (!parent) {
          return null;
        }
        const index = parent.children.indexOf(node);
        return index >= 0 && index + 1 < parent.children.length ? parent.children[index + 1] : null;
      },
    });

    const onClose = vi.fn();
    let setupState: Record<string, unknown> | undefined;
    const DialogForMount = {
      ...LocalConnectionAddressDialog,
      ssrRender: undefined,
      render: () => null,
    } as unknown as Component;

    const app = renderer.createApp({
      render: () =>
        h(DialogForMount, {
          open: true,
          onClose,
          onVnodeMounted: (vnode: VNode) => {
            setupState = (vnode.component as unknown as { setupState?: Record<string, unknown> })
              ?.setupState;
          },
        }),
    });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(createPinia());
    app.use(createAppI18n("zh-CN"));
    app.mount({ tag: "root", parent: null, children: [] });

    await (setupState?.copyAddress as (url: string) => Promise<void>)(lanUrl);
    expect(copyTextMock).toHaveBeenCalledWith(lanUrl);
    expect(setupState?.copiedUrl).toBe(lanUrl);

    (setupState?.openConnectionSettings as () => void)();
    expect(onClose).toHaveBeenCalledTimes(1);
    expect(routerPushMock).toHaveBeenCalledWith({
      name: "preferences",
      hash: "#settings-remote-lan",
    });
  });
});
