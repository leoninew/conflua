import { createPinia, setActivePinia } from "pinia";
import { beforeEach, describe, expect, it, vi } from "vitest";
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

import type { LocalConnectionAddressSnapshot } from "@/domains/remote/localConnectionAddresses";
import { createAppI18n } from "@/i18n";
import { renderQrSvg } from "@/utils/qrCode";

const bridgeSnapshot = ref<LocalConnectionAddressSnapshot | null>(null);
const bridgeError = ref<string | null>(null);
const bridgeRefresh = vi.fn().mockResolvedValue(undefined);
const copyTextMock = vi.fn().mockResolvedValue(undefined);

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
    push: vi.fn(),
  }),
}));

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

describe("LocalConnectionAddressDialog simplified single-card layout", () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    bridgeSnapshot.value = null;
    bridgeError.value = null;
    bridgeRefresh.mockClear();
    copyTextMock.mockReset();
    copyTextMock.mockResolvedValue(undefined);
  });

  it("omits redundant list/channel-pill/hint and renders unavailable message without QR when no URL is available", async () => {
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

    const html = await renderDialog("zh-CN");
    expect(html).not.toContain("local-address-group");
    expect(html).not.toContain("local-address-qr-channel");
    expect(html).not.toContain("local-address-qr-hint");
    expect(html).toContain("local-address-qr-card");
    expect(html).toContain("local-address-qr-tabs");
    expect(html).not.toContain('role="img"');
    expect(html).not.toContain("local-address-copy");
    expect(html).toContain("device-live-status");
    expect(html).toContain("局域网访问已停用，可在连接设置中开启。");
  });

  it("renders status indicator, copy button, and exact raw URL inside QR card without redundant elements", async () => {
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

    const html = await renderDialog("zh-CN");
    const expectedSvg = renderQrSvg(gateUrl);
    expect(html).not.toContain("local-address-group");
    expect(html).not.toContain("local-address-qr-channel");
    expect(html).not.toContain("local-address-qr-hint");
    expect(html).toContain("local-address-qr-card");
    expect(html).toContain("local-address-qr-tabs");
    expect(html).toContain('aria-label="网关 连接二维码"');
    expect(html).toContain(expectedSvg.pathData);
    expect(html).toContain('data-spinner="true"');
    expect(html).toContain('aria-label="复制网关连接地址"');
    expect(html).toContain('data-icon="copy"');
    expect(html).toContain(gateUrl);
    expect(html).not.toContain("token=");
  });

  it("prioritizes online LAN > online GATE > first available URL by default", async () => {
    const lanUrl = "http://192.168.1.20:9082";
    const gateUrl = "https://gate.example.com/remote/pair?device=pc-home-01";

    // Both online -> defaults to LAN
    bridgeSnapshot.value = makeSnapshot();
    const lanDefaultHtml = await renderDialog("en");
    expect(lanDefaultHtml).toContain("local-address-qr-tabs");
    expect(lanDefaultHtml).toContain('aria-label="LAN connection QR code"');
    expect(lanDefaultHtml).toContain(renderQrSvg(lanUrl).pathData);
    expect(lanDefaultHtml).toContain('aria-label="Copy LAN connection address"');

    // LAN offline/error with URL present, GATE online -> defaults to GATE
    bridgeSnapshot.value = makeSnapshot({
      lan: {
        enabled: true,
        status: "error",
        lastError: "Port unavailable",
        selectedHost: "192.168.1.20",
        addresses: [{ host: "192.168.1.20", label: "WLAN" }],
        pairingUrl: lanUrl,
      },
      connectionStatus: "connected",
    });
    const gatePreferredHtml = await renderDialog("en");
    expect(gatePreferredHtml).toContain('aria-label="GATE connection QR code"');
    expect(gatePreferredHtml).toContain(renderQrSvg(gateUrl).pathData);
    expect(gatePreferredHtml).toContain('aria-label="Copy GATE connection address"');
  });

  it("switches between LAN and GATE interactively, copies active URL, shows unavailable state on disabled tab, and resets on reopen", async () => {
    const lanUrl = "http://192.168.1.20:9082";
    const gateUrl = "https://gate.example.com/remote/pair?device=pc-home-01";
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

    const open = ref(true);
    let setupState: Record<string, unknown> | undefined;
    const DialogForMount = {
      ...LocalConnectionAddressDialog,
      ssrRender: undefined,
      render: () => null,
    } as unknown as Component;

    const app = renderer.createApp({
      render: () =>
        h(DialogForMount, {
          open: open.value,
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

    expect(setupState?.activeQrChannel).toBe("lan");
    expect(setupState?.activeQrUrl).toBe(lanUrl);
    expect(setupState?.activeStatusLabel).toBe("在线");

    (setupState?.selectQrChannel as (ch: "lan" | "gate") => void)("gate");
    await nextTick();
    expect(setupState?.activeQrChannel).toBe("gate");
    expect(setupState?.activeQrUrl).toBe(gateUrl);
    expect(setupState?.activeStatusLabel).toBe("在线");

    await (setupState?.copyAddress as (url: string) => Promise<void>)(gateUrl);
    expect(copyTextMock).toHaveBeenCalledWith(gateUrl);
    expect(setupState?.copiedUrl).toBe(gateUrl);

    // Switching to an unavailable channel stays on that tab and exposes its unavailable message
    bridgeSnapshot.value = makeSnapshot({
      config: {
        enabled: false,
        gateUrl: "",
        serverDeviceId: "",
        pairingUrl: null,
      },
      connectionStatus: "disconnected",
    });
    await nextTick();
    expect(setupState?.activeQrChannel).toBe("gate");
    expect(setupState?.activeQrUrl).toBeNull();
    expect(setupState?.activeUnavailableMessage).toBe("网关访问已停用，可在连接设置中启用网关。");

    // Reopening resets selected tab to highest-priority available channel (LAN)
    open.value = false;
    await nextTick();
    open.value = true;
    await nextTick();
    expect(setupState?.activeQrChannel).toBe("lan");
    expect(setupState?.activeQrUrl).toBe(lanUrl);
  });
});
