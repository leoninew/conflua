import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  createRenderer,
  createSSRApp,
  h,
  nextTick,
  ref,
  ssrContextKey,
  type SetupContext,
} from "vue";
import { renderToString } from "vue/server-renderer";

import { createAppI18n } from "@/i18n";
import type { RemoteAccessStateSnapshot } from "@/services/remoteAccessBridge";
import { useToastsStore } from "@/stores/toasts";

const clipboard = vi.hoisted(() => ({ copyText: vi.fn<(text: string) => Promise<void>>() }));

vi.mock("@/utils/clipboard", () => clipboard);

const bridgeMocks = vi.hoisted(() => ({
  refresh: vi.fn(),
  saveLanConfig: vi.fn(),
  selectGateway: vi.fn<(id: string) => Promise<void>>(),
  setGatewayEnabled: vi.fn<(id: string, enabled: boolean) => Promise<void>>(),
  setEnabled: vi.fn(),
  addGateway: vi.fn(),
  updateGateway: vi.fn(),
  deleteGateway: vi.fn(),
}));

const bridgeAvailableRef = ref(true);
const bridgeSnapshotRef = ref<RemoteAccessStateSnapshot | null>(null);
const bridgeErrorRef = ref<string | null>(null);

vi.mock("@/services/remoteAccessBridge", () => ({
  useRemoteAccessBridge: () => ({
    available: bridgeAvailableRef,
    snapshot: bridgeSnapshotRef,
    error: bridgeErrorRef,
    refresh: bridgeMocks.refresh,
    saveLanConfig: bridgeMocks.saveLanConfig,
    selectGateway: (id: string) => bridgeMocks.selectGateway(id),
    setGatewayEnabled: (id: string, enabled: boolean) => bridgeMocks.setGatewayEnabled(id, enabled),
    setEnabled: bridgeMocks.setEnabled,
    addGateway: bridgeMocks.addGateway,
    updateGateway: bridgeMocks.updateGateway,
    deleteGateway: bridgeMocks.deleteGateway,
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

vi.mock("@/components/AppDialog.vue", () => ({
  default: {
    name: "AppDialog",
    props: {
      open: { type: Boolean, default: false },
      title: { type: String, default: "" },
      busy: { type: Boolean, default: false },
      contentClass: { type: String, default: "" },
    },
    emits: ["close"],
    setup(props: { open: boolean; title: string; contentClass?: string }, { slots }: SetupContext) {
      return () =>
        props.open
          ? h(
              "div",
              {
                role: "dialog",
                "data-dialog-title": props.title,
                class: props.contentClass,
              },
              slots.default?.(),
            )
          : null;
    },
  },
}));

type CapturedMenuItem = {
  menu: string;
  text: string;
  disabled: boolean;
  onSelect?: () => void;
};
const capturedMenus: Array<{ label: string; items: CapturedMenuItem[] }> = [];
const capturedSwitches: Array<{
  ariaLabel: string;
  modelValue: boolean;
  onUpdateModelValue?: (next: boolean) => void;
}> = [];
let currentMenuLabel = "";

vi.mock("reka-ui", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  const passthrough = (_props: Record<string, unknown>, { slots }: SetupContext) =>
    slots.default?.();

  return {
    ...actual,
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
        disabled: Boolean(props.disabled),
        onSelect: props.onSelect as (() => void) | undefined,
      });
      return h(
        "div",
        { role: "menuitem", "aria-disabled": props.disabled ? "true" : undefined },
        children,
      );
    },
    SwitchRoot: {
      name: "SwitchRoot",
      props: {
        modelValue: { type: Boolean, default: false },
        disabled: { type: Boolean, default: false },
        "onUpdate:modelValue": { type: Function, default: undefined },
      },
      setup(
        props: {
          modelValue: boolean;
          disabled: boolean;
          "onUpdate:modelValue"?: (v: boolean) => void;
        },
        { attrs, slots }: SetupContext,
      ) {
        return () => {
          const ariaLabel = typeof attrs["aria-label"] === "string" ? attrs["aria-label"] : "";
          capturedSwitches.push({
            ariaLabel,
            modelValue: props.modelValue,
            onUpdateModelValue: props["onUpdate:modelValue"],
          });
          return h(
            "button",
            {
              type: "button",
              role: "switch",
              "aria-checked": String(props.modelValue),
              disabled: props.disabled || undefined,
              ...attrs,
            },
            slots.default?.(),
          );
        };
      },
    },
    SwitchThumb: () => h("span"),
  };
});

import RemoteGatewaysCard from "@/domains/settings/RemoteGatewaysCard.vue";

interface MockNode {
  tag: string;
  props: Record<string, unknown>;
  parent: MockNode | null;
  children: MockNode[];
}

function createMockRenderer() {
  return createRenderer<MockNode, MockNode>({
    patchProp: (el, key, _prev, next) => {
      el.props[key] = next;
    },
    insert(child, parent, anchor) {
      child.parent = parent;
      if (anchor) {
        const index = parent.children.indexOf(anchor);
        if (index >= 0) {
          parent.children.splice(index, 0, child);
          return;
        }
      }
      parent.children.push(child);
    },
    remove(child) {
      if (!child.parent) {
        return;
      }
      const index = child.parent.children.indexOf(child);
      if (index >= 0) {
        child.parent.children.splice(index, 1);
      }
    },
    createElement: (tag) => ({ tag, props: {}, parent: null, children: [] }),
    createText: (text) => ({ tag: "#text", props: { text }, parent: null, children: [] }),
    createComment: (text) => ({ tag: "#comment", props: { text }, parent: null, children: [] }),
    setText: () => {},
    setElementText: () => {},
    parentNode: (node) => node.parent,
    nextSibling: (node) => {
      if (!node.parent) {
        return null;
      }
      const index = node.parent.children.indexOf(node);
      return index >= 0 ? (node.parent.children[index + 1] ?? null) : null;
    },
  });
}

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
        enabled: true,
        connectionStatus: "connected",
        lastError: null,
        connectedAt: "2026-12-18T12:00:00Z",
        pairingUrl: "https://conflua.preflite.cn/remote/pair?device=dev-box-01",
      },
      {
        id: "gw-2",
        label: "Corp Gate",
        url: "https://corp.example.com",
        enabled: true,
        connectionStatus: "error",
        lastError: "TLS handshake failed",
        connectedAt: null,
        pairingUrl: "https://corp.example.com/remote/pair?device=dev-box-01",
      },
      {
        id: "gw-3",
        label: "Backup Gate",
        url: "https://backup.example.com",
        enabled: false,
        connectionStatus: "disabled",
        lastError: null,
        connectedAt: null,
        pairingUrl: null,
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
    lastError: "Global legacy error should not duplicate",
    connectedAt: "2026-12-18T12:00:00Z",
    pendingPairings: [],
    grants: [],
    ...overrides,
  };
}

async function renderCard(): Promise<string> {
  capturedMenus.length = 0;
  capturedSwitches.length = 0;
  const app = createSSRApp({ render: () => h(RemoteGatewaysCard) });
  app.use(createAppI18n("zh-CN"));
  return renderToString(app);
}

describe("RemoteGatewaysCard multi-gateway switches, menu, errors, and QR dialog", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    setActivePinia(createPinia());
    capturedMenus.length = 0;
    capturedSwitches.length = 0;
    bridgeAvailableRef.value = true;
    bridgeSnapshotRef.value = makeSnapshot();
    bridgeErrorRef.value = null;
    clipboard.copyText.mockReset();
    clipboard.copyText.mockResolvedValue(undefined);
    bridgeMocks.setGatewayEnabled.mockReset();
    bridgeMocks.setGatewayEnabled.mockResolvedValue(undefined);
    bridgeMocks.selectGateway.mockReset();
    bridgeMocks.selectGateway.mockResolvedValue(undefined);
  });

  afterEach(() => {
    vi.clearAllTimers();
    vi.useRealTimers();
  });

  it("renders static rows with per-gateway switches, inline shortcuts only on enabled rows, status badge only when non-connected, and per-row errors", async () => {
    const html = await renderCard();

    // Card body is static (no full-row click switch button)
    expect(html).not.toContain("entity-card-select");
    expect(html.match(/class="gateway-main"/g)).toHaveLength(3);

    // Inline shortcuts (QR + copy) appear only on the 2 enabled gateways
    expect(html.match(/gateway-inline-shortcuts/g)).toHaveLength(2);
    expect(html.match(/gateway-qr-trigger/g)).toHaveLength(2);
    expect(html.match(/gateway-copy/g)).toHaveLength(2);

    // 3 switches reflect independent enabled states
    expect(capturedSwitches.map((sw) => [sw.ariaLabel, sw.modelValue])).toEqual([
      ["切换 Primary Gate 网关状态", true],
      ["切换 Corp Gate 网关状态", true],
      ["切换 Backup Gate 网关状态", false],
    ]);

    // Status badge shown only for enabled non-connected gateway (Corp Gate: error)
    expect(html.match(/status-badge/g)).toHaveLength(1);
    expect(html).toContain("连接错误");

    // Per-gateway error renders inside failing row only; global snapshot.lastError is not rendered
    expect(html.match(/gateway-error/g)).toHaveLength(1);
    expect(html).toContain("TLS handshake failed");
    expect(html).not.toContain("Global legacy error should not duplicate");

    // Right-edge anchor order inside actions: [shortcuts] -> [switch] -> [more]
    const firstRowActions = html.slice(
      html.indexOf('data-gateway-id="gw-1"'),
      html.indexOf('data-gateway-id="gw-2"'),
    );
    expect(firstRowActions.indexOf("gateway-inline-shortcuts")).toBeLessThan(
      firstRowActions.indexOf("gateway-switch"),
    );
    expect(firstRowActions.indexOf("gateway-switch")).toBeLessThan(
      firstRowActions.indexOf("gateway-more"),
    );
  });

  it("builds menus by enabled state, disables delete for enabled gateways, and triggers refresh and independent switch toggles", async () => {
    await renderCard();

    expect(capturedMenus).toHaveLength(3);
    expect(capturedMenus[0].items.map((item) => [item.text, item.disabled])).toEqual([
      ["刷新", false],
      ["重命名", false],
      ["删除", true],
    ]);
    expect(capturedMenus[1].items.map((item) => [item.text, item.disabled])).toEqual([
      ["刷新", false],
      ["重命名", false],
      ["删除", true],
    ]);
    expect(capturedMenus[2].items.map((item) => [item.text, item.disabled])).toEqual([
      ["重命名", false],
      ["删除", false],
    ]);

    // Refresh calls selectGateway(id)
    capturedMenus[0].items[0].onSelect?.();
    await Promise.resolve();
    expect(bridgeMocks.selectGateway).toHaveBeenCalledWith("gw-1");

    // Independent Switch toggles call setGatewayEnabled(id, next)
    capturedSwitches[2].onUpdateModelValue?.(true);
    await Promise.resolve();
    expect(bridgeMocks.setGatewayEnabled).toHaveBeenCalledWith("gw-3", true);

    capturedSwitches[0].onUpdateModelValue?.(false);
    await Promise.resolve();
    expect(bridgeMocks.setGatewayEnabled).toHaveBeenCalledWith("gw-1", false);
  });

  it("opens the QR dialog for enabled gateways, copies its pairing URL, and closes automatically when disabled", async () => {
    const renderer = createMockRenderer();
    const container: MockNode = { tag: "root", props: {}, parent: null, children: [] };
    let exposed: InstanceType<typeof RemoteGatewaysCard> | null = null;

    const CardMount = {
      ...RemoteGatewaysCard,
      ssrRender: undefined,
      render: () => h("div"),
    } as unknown as typeof RemoteGatewaysCard;

    const app = renderer.createApp({
      render: () =>
        h(CardMount, {
          ref: (instance: unknown) => {
            exposed = instance as InstanceType<typeof RemoteGatewaysCard> | null;
          },
        }),
    });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(createPinia());
    app.use(createAppI18n("zh-CN"));
    app.mount(container);
    await nextTick();

    const corpGateway = bridgeSnapshotRef.value!.gateways![1];
    const disabledGateway = bridgeSnapshotRef.value!.gateways![2];

    expect(exposed!.qrTarget).toBeNull();

    // Disabled gateway cannot open QR dialog
    exposed!.openQrDialog(disabledGateway);
    await nextTick();
    expect(exposed!.qrTarget).toBeNull();

    // Enabled gateway opens QR dialog with exact pairing URL
    exposed!.openQrDialog(corpGateway);
    await nextTick();
    expect(exposed!.qrTarget).toEqual({
      id: "gw-2",
      label: "Corp Gate",
      url: "https://corp.example.com/remote/pair?device=dev-box-01",
    });

    // Copying from QR dialog copies the pairing URL
    await exposed!.copyAccessUrl(exposed!.qrTarget!.url);
    expect(clipboard.copyText).toHaveBeenCalledWith(
      "https://corp.example.com/remote/pair?device=dev-box-01",
    );

    // Disabling the gateway automatically closes the QR dialog and clears target state
    bridgeSnapshotRef.value = makeSnapshot({
      gateways: bridgeSnapshotRef.value!.gateways!.map((item) =>
        item.id === "gw-2" ? { ...item, enabled: false, pairingUrl: null } : item,
      ),
    });
    await nextTick();
    expect(exposed!.qrTarget).toBeNull();

    // Re-enabling the gateway does not spontaneously reopen the closed QR dialog
    bridgeSnapshotRef.value = makeSnapshot();
    await nextTick();
    expect(exposed!.qrTarget).toBeNull();

    app.unmount();
  });

  it("falls back smoothly to legacy config.enabled + config.gateUrl snapshots when gateways omit per-item fields", async () => {
    bridgeSnapshotRef.value = makeSnapshot({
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
      connectionStatus: "connecting",
      lastError: "Legacy gateway retrying",
    });

    const html = await renderCard();
    expect(capturedSwitches.map((sw) => sw.modelValue)).toEqual([true, false]);
    expect(html.match(/gateway-inline-shortcuts/g)).toHaveLength(1);
    expect(html).toContain("连接中");
    expect(html.match(/gateway-error/g)).toHaveLength(1);
    expect(html).toContain("Legacy gateway retrying");
  });

  it("shows a copy failure toast when copying a gateway pairing URL fails", async () => {
    clipboard.copyText.mockRejectedValue(new Error("denied"));
    const renderer = createMockRenderer();
    const container: MockNode = { tag: "root", props: {}, parent: null, children: [] };
    let exposed: InstanceType<typeof RemoteGatewaysCard> | null = null;

    const CardMount = {
      ...RemoteGatewaysCard,
      ssrRender: undefined,
      render: () => h("div"),
    } as unknown as typeof RemoteGatewaysCard;

    const pinia = createPinia();
    const app = renderer.createApp({
      render: () =>
        h(CardMount, {
          ref: (instance: unknown) => {
            exposed = instance as InstanceType<typeof RemoteGatewaysCard> | null;
          },
        }),
    });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(pinia);
    app.use(createAppI18n("zh-CN"));
    app.mount(container);
    await nextTick();

    await exposed!.copyAccessUrl("https://conflua.preflite.cn/remote/pair?device=dev-box-01");

    expect(useToastsStore(pinia).items.at(-1)).toMatchObject({
      tone: "error",
      message: { key: "remoteAccess.copyFailed" },
    });
    app.unmount();
  });
});
