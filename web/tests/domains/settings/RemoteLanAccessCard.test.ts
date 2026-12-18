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
import type {
  LanAccessState,
  LanConfigInput,
  RemoteAccessStateSnapshot,
} from "@/services/remoteAccessBridge";

const bridgeMocks = vi.hoisted(() => ({
  available: true,
  snapshot: null as RemoteAccessStateSnapshot | null,
  saveLanConfig: vi.fn<(input: LanConfigInput) => Promise<void>>(),
  refresh: vi.fn<(force?: boolean) => Promise<void>>(),
}));

const bridgeAvailableRef = ref(true);
const bridgeSnapshotRef = ref<RemoteAccessStateSnapshot | null>(null);

vi.mock("@/services/remoteAccessBridge", () => ({
  useRemoteAccessBridge: () => ({
    available: bridgeAvailableRef,
    snapshot: bridgeSnapshotRef,
    error: ref<string | null>(null),
    refresh: (force?: boolean) => bridgeMocks.refresh(force),
    saveLanConfig: (input: LanConfigInput) => bridgeMocks.saveLanConfig(input),
  }),
}));

vi.mock("@/components/QrCodeHoverTooltip.vue", () => ({
  default: {
    name: "QrCodeHoverTooltip",
    props: {
      value: { type: String, default: null },
      label: { type: String, required: true },
    },
    setup(props: { value?: string | null }, { slots }: SetupContext) {
      return () => h("div", { "data-qr-value": props.value ?? "" }, slots.default?.());
    },
  },
}));

vi.mock("reka-ui", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  return {
    ...actual,
    SwitchRoot: (
      props: { modelValue?: boolean; disabled?: boolean },
      { attrs, slots }: SetupContext,
    ) =>
      h(
        "button",
        {
          type: "button",
          role: "switch",
          "aria-checked": String(Boolean(props.modelValue)),
          disabled: props.disabled || undefined,
          ...attrs,
        },
        slots.default?.(),
      ),
    SwitchThumb: () => h("span"),
  };
});

import RemoteLanAccessCard from "@/domains/settings/RemoteLanAccessCard.vue";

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

function makeSnapshot(lan: LanAccessState): RemoteAccessStateSnapshot {
  return {
    config: {
      enabled: false,
      gateUrl: "",
      serverDeviceId: "dev-1",
      pairingUrl: null,
      hasDeviceSecret: false,
    },
    gateways: [],
    lan,
    connectionStatus: "disabled",
    lastError: null,
    connectedAt: null,
    pendingPairings: [],
    grants: [],
  };
}

async function renderCard(lan: LanAccessState): Promise<string> {
  bridgeAvailableRef.value = true;
  bridgeSnapshotRef.value = makeSnapshot(lan);
  const app = createSSRApp({ render: () => h(RemoteLanAccessCard) });
  app.use(createPinia());
  app.use(createAppI18n("zh-CN"));
  return renderToString(app);
}

describe("RemoteLanAccessCard multi-adapter list and toggles", () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    bridgeAvailableRef.value = true;
    bridgeSnapshotRef.value = null;
    bridgeMocks.saveLanConfig.mockReset();
    bridgeMocks.saveLanConfig.mockResolvedValue(undefined);
    bridgeMocks.refresh.mockReset();
    bridgeMocks.refresh.mockResolvedValue(undefined);
  });

  afterEach(() => {
    vi.clearAllMocks();
  });

  it("folds disabled virtual adapters, shows enabled virtual and offline enabled adapters", async () => {
    const html = await renderCard({
      enabled: true,
      port: 9082,
      status: "listening",
      lastError: null,
      selectedHost: "192.168.1.10",
      enabledInterfaces: ["Ethernet", "Tailscale", "USB-Dongle"],
      pairingUrl: "http://192.168.1.10:9082",
      addresses: [
        {
          host: "192.168.1.10",
          label: "Ethernet",
          url: "http://192.168.1.10:9082",
          preferred: true,
          enabled: true,
          listening: true,
          isVirtual: false,
          error: null,
        },
        {
          host: "192.168.1.11",
          label: "Wi-Fi",
          url: "http://192.168.1.11:9082",
          preferred: false,
          enabled: false,
          listening: false,
          isVirtual: false,
          error: null,
        },
        {
          host: "100.64.0.5",
          label: "Tailscale",
          url: "http://100.64.0.5:9082",
          preferred: false,
          enabled: true,
          listening: true,
          isVirtual: true,
          error: null,
        },
        {
          host: "172.17.0.1",
          label: "vEthernet (WSL)",
          url: "http://172.17.0.1:9082",
          preferred: false,
          enabled: false,
          listening: false,
          isVirtual: true,
          error: null,
        },
      ],
    });

    // Physical adapters + enabled virtual adapter + offline enabled adapter are shown
    expect(html).toContain("Ethernet");
    expect(html).toContain("Wi-Fi");
    expect(html).toContain("Tailscale");
    expect(html).toContain("虚拟网卡");
    expect(html).toContain("USB-Dongle");
    expect(html).toContain("当前离线，未分配局域网地址");
    // Disabled virtual adapter is folded behind toggle button
    expect(html).not.toContain("vEthernet (WSL)");
    expect(html).toContain("显示虚拟网卡（1）");
    // Only the 2 listening adapters render QR and copy controls
    expect(html.match(/lan-adapter-qr-trigger/g)).toHaveLength(2);
    expect(html.match(/lan-adapter-copy/g)).toHaveLength(2);
  });

  it("renders empty state when no adapters exist and isolates row-level errors without duplicating identical lan.lastError", async () => {
    const emptyHtml = await renderCard({
      enabled: false,
      port: 9082,
      status: "disabled",
      lastError: null,
      selectedHost: null,
      enabledInterfaces: [],
      pairingUrl: null,
      addresses: [],
    });
    expect(emptyHtml).toContain("当前未检测到可用的局域网网卡。");

    const errorHtml = await renderCard({
      enabled: true,
      port: 9082,
      status: "error",
      lastError: "Port 9082 busy on Ethernet",
      selectedHost: "192.168.1.10",
      enabledInterfaces: ["Ethernet", "Wi-Fi"],
      pairingUrl: "http://192.168.1.11:9082",
      addresses: [
        {
          host: "192.168.1.10",
          label: "Ethernet",
          url: "http://192.168.1.10:9082",
          preferred: true,
          enabled: true,
          listening: false,
          isVirtual: false,
          error: "Port 9082 busy on Ethernet",
        },
        {
          host: "192.168.1.11",
          label: "Wi-Fi",
          url: "http://192.168.1.11:9082",
          preferred: false,
          enabled: true,
          listening: true,
          isVirtual: false,
          error: null,
        },
      ],
    });
    expect(errorHtml).toContain("连接错误");
    expect(errorHtml.match(/Port 9082 busy on Ethernet/g)).toHaveLength(1); // single role="alert" without duplicate global error
    expect(errorHtml.match(/lan-adapter-error/g)).toHaveLength(1);
    expect(errorHtml.match(/lan-adapter-qr-trigger/g)).toHaveLength(1);
  });

  it("toggles adapters with saveLanConfig({ interfaces, enabled }), handles disabling last/offline adapter, virtual expand, and port validation", async () => {
    bridgeSnapshotRef.value = makeSnapshot({
      enabled: true,
      port: 9082,
      status: "listening",
      lastError: null,
      selectedHost: "192.168.1.10",
      enabledInterfaces: ["Ethernet", "USB-Dongle"],
      pairingUrl: "http://192.168.1.10:9082",
      addresses: [
        {
          host: "192.168.1.10",
          label: "Ethernet",
          url: "http://192.168.1.10:9082",
          preferred: true,
          enabled: true,
          listening: true,
          isVirtual: false,
          error: null,
        },
        {
          host: "192.168.1.11",
          label: "Wi-Fi",
          url: "http://192.168.1.11:9082",
          preferred: false,
          enabled: false,
          listening: false,
          isVirtual: false,
          error: null,
        },
        {
          host: "172.17.0.1",
          label: "vEthernet (WSL)",
          url: "http://172.17.0.1:9082",
          preferred: false,
          enabled: false,
          listening: false,
          isVirtual: true,
          error: null,
        },
      ],
    });

    const renderer = createMockRenderer();
    const container: MockNode = { tag: "root", props: {}, parent: null, children: [] };
    let exposed: InstanceType<typeof RemoteLanAccessCard> | null = null;

    const CardMount = {
      ...RemoteLanAccessCard,
      ssrRender: undefined,
      render: () => h("div"),
    } as unknown as typeof RemoteLanAccessCard;

    const app = renderer.createApp({
      render: () =>
        h(CardMount, {
          ref: (instance: unknown) => {
            exposed = instance as InstanceType<typeof RemoteLanAccessCard> | null;
          },
        }),
    });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(createPinia());
    app.use(createAppI18n("zh-CN"));
    app.mount(container);
    await nextTick();

    // Enabling Wi-Fi appends in order
    exposed!.toggleAdapter("Wi-Fi", true);
    await Promise.resolve();
    await nextTick();
    expect(bridgeMocks.saveLanConfig).toHaveBeenLastCalledWith({
      interfaces: ["Ethernet", "USB-Dongle", "Wi-Fi"],
      enabled: true,
    });

    // Disabling offline adapter (case-insensitive) removes it while keeping remaining enabled
    exposed!.toggleAdapter("usb-dongle", false);
    await Promise.resolve();
    await nextTick();
    expect(bridgeMocks.saveLanConfig).toHaveBeenLastCalledWith({
      interfaces: ["Ethernet"],
      enabled: true,
    });

    // Disabling the last enabled adapter sends interfaces: [], enabled: false
    bridgeSnapshotRef.value = makeSnapshot({
      ...bridgeSnapshotRef.value!.lan!,
      enabledInterfaces: ["Ethernet"],
    });
    await nextTick();
    exposed!.toggleAdapter("Ethernet", false);
    await Promise.resolve();
    await nextTick();
    expect(bridgeMocks.saveLanConfig).toHaveBeenLastCalledWith({
      interfaces: [],
      enabled: false,
    });

    // Virtual adapter toggle state flips cleanly
    expect(exposed!.showVirtual).toBe(false);
    exposed!.showVirtual = true;
    await nextTick();
    expect(exposed!.showVirtual).toBe(true);

    // Invalid port sets error without calling saveLanConfig
    bridgeMocks.saveLanConfig.mockClear();
    exposed!.lanPort = "80";
    exposed!.flushPortSave();
    expect(exposed!.portError).toBeTruthy();
    expect(bridgeMocks.saveLanConfig).not.toHaveBeenCalled();

    // Valid new port saves { port }
    exposed!.lanPort = "9123";
    exposed!.flushPortSave();
    await Promise.resolve();
    await nextTick();
    expect(exposed!.portError).toBe("");
    expect(bridgeMocks.saveLanConfig).toHaveBeenCalledWith({ port: 9123 });

    app.unmount();
  });
});
