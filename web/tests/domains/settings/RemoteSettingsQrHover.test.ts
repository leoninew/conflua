import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createSSRApp, h, ref, type SetupContext } from "vue";
import { renderToString } from "vue/server-renderer";

import { createAppI18n } from "@/i18n";
import type { RemoteAccessStateSnapshot } from "@/services/remoteAccessBridge";

const bridgeState = vi.hoisted(() => ({
  available: true,
  snapshot: null as RemoteAccessStateSnapshot | null,
  error: null as string | null,
}));

const capturedQrTooltips: Array<{ value?: string | null; label?: string }> = [];

vi.mock("@/components/QrCodeHoverTooltip.vue", () => ({
  default: {
    name: "QrCodeHoverTooltip",
    props: {
      value: { type: String, default: null },
      label: { type: String, required: true },
    },
    setup(props: { value?: string | null; label: string }, { slots }: SetupContext) {
      return () => {
        capturedQrTooltips.push({
          value: props.value,
          label: props.label,
        });
        return h(
          "div",
          {
            "data-qr-tooltip": props.value ? "active" : "inactive",
            "data-qr-value": props.value ?? "",
            "data-qr-label": props.label,
          },
          slots.default?.(),
        );
      };
    },
  },
}));

vi.mock("@/services/remoteAccessBridge", () => ({
  useRemoteAccessBridge: () => ({
    available: ref(bridgeState.available),
    snapshot: ref(bridgeState.snapshot),
    error: ref(bridgeState.error),
    refresh: vi.fn(),
    saveLanConfig: vi.fn(),
    selectGateway: vi.fn(),
    setGatewayEnabled: vi.fn(),
    setEnabled: vi.fn(),
    addGateway: vi.fn(),
    updateGateway: vi.fn(),
    deleteGateway: vi.fn(),
  }),
}));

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
    DropdownMenuContent: () => null,
    DropdownMenuItem: () => null,
    SelectRoot: passthrough,
    SelectTrigger: (_props: Record<string, unknown>, { slots }: SetupContext) =>
      h("button", { type: "button" }, slots.default?.()),
    SelectValue: () => h("span"),
    SelectIcon: passthrough,
    SelectPortal: passthrough,
    SelectContent: () => null,
    SelectViewport: passthrough,
    SelectItem: passthrough,
    SelectItemText: passthrough,
    SwitchRoot: (_props: Record<string, unknown>, { attrs, slots }: SetupContext) =>
      h("button", { type: "button", role: "switch", ...attrs }, slots.default?.()),
    SwitchThumb: () => h("span"),
  };
});

import RemoteGatewaysCard from "@/domains/settings/RemoteGatewaysCard.vue";
import RemoteLanAccessCard from "@/domains/settings/RemoteLanAccessCard.vue";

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
    ],
    lan: {
      enabled: true,
      selectedHost: "10.126.126.2",
      port: 9082,
      status: "listening",
      pairingUrl: "http://10.126.126.2:9082/",
      enabledInterfaces: ["Ethernet"],
      addresses: [
        {
          host: "10.126.126.2",
          label: "Ethernet",
          url: "http://10.126.126.2:9082",
          preferred: true,
          enabled: true,
          listening: true,
          isVirtual: false,
          error: null,
        },
        {
          host: "192.168.1.50",
          label: "Wi-Fi",
          url: "http://192.168.1.50:9082",
          preferred: false,
          enabled: false,
          listening: false,
          isVirtual: false,
          error: null,
        },
      ],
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

describe("Settings connection cards hover QR tooltips", () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    capturedQrTooltips.length = 0;
    bridgeState.available = true;
    bridgeState.snapshot = makeSnapshot();
    bridgeState.error = null;
  });

  afterEach(() => {
    vi.clearAllMocks();
  });

  it("renders .lan-adapter-qr-trigger with QrCodeHoverTooltip only for listening adapters on RemoteLanAccessCard", async () => {
    const activeApp = createSSRApp({ render: () => h(RemoteLanAccessCard) });
    activeApp.use(createPinia());
    activeApp.use(createAppI18n("zh-CN"));
    const activeHtml = await renderToString(activeApp);

    expect(activeHtml.match(/lan-adapter-qr-trigger/g)).toHaveLength(1);
    expect(capturedQrTooltips).toEqual([
      {
        value: "http://10.126.126.2:9082",
        label: "Ethernet 连接二维码",
      },
    ]);
    expect(activeHtml).toContain("lucide-qr-code");

    // Enabled but not listening, and disabled adapters must not render QR trigger
    capturedQrTooltips.length = 0;
    bridgeState.snapshot = makeSnapshot({
      lan: {
        enabled: true,
        selectedHost: "10.126.126.2",
        port: 9082,
        status: "error",
        pairingUrl: null,
        enabledInterfaces: ["Ethernet"],
        addresses: [
          {
            host: "10.126.126.2",
            label: "Ethernet",
            url: "http://10.126.126.2:9082",
            preferred: true,
            enabled: true,
            listening: false,
            isVirtual: false,
            error: "Address already in use",
          },
          {
            host: "192.168.1.50",
            label: "Wi-Fi",
            url: "http://192.168.1.50:9082",
            preferred: false,
            enabled: false,
            listening: false,
            isVirtual: false,
            error: null,
          },
        ],
        lastError: "Address already in use",
      },
    });
    const nonListeningApp = createSSRApp({ render: () => h(RemoteLanAccessCard) });
    nonListeningApp.use(createPinia());
    nonListeningApp.use(createAppI18n("zh-CN"));
    const nonListeningHtml = await renderToString(nonListeningApp);

    expect(capturedQrTooltips).toHaveLength(0);
    expect(nonListeningHtml).not.toContain("lan-adapter-qr-trigger");
    expect(nonListeningHtml).not.toContain("lucide-qr-code");
  });

  it("renders QR hover and copy actions only on the active gateway row in RemoteGatewaysCard", async () => {
    bridgeState.snapshot = makeSnapshot({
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
    });
    const activeApp = createSSRApp({ render: () => h(RemoteGatewaysCard) });
    activeApp.use(createPinia());
    activeApp.use(createAppI18n("zh-CN"));
    const activeHtml = await renderToString(activeApp);

    expect(activeHtml.match(/gateway-qr-trigger/g)).toHaveLength(1);
    expect(activeHtml.match(/gateway-copy/g)).toHaveLength(1);
    expect(activeHtml).toContain("https://conflua.preflite.cn");
    expect(activeHtml).toContain("https://backup.example.com");
    expect(capturedQrTooltips).toEqual([
      {
        value: "https://conflua.preflite.cn/remote/pair?device=dev-box-01",
        label: "Primary Gate 连接二维码",
      },
    ]);
    expect(activeHtml).toContain("lucide-qr-code");

    bridgeState.snapshot = makeSnapshot({
      connectionStatus: "connecting",
    });
    const connectingApp = createSSRApp({ render: () => h(RemoteGatewaysCard) });
    connectingApp.use(createPinia());
    connectingApp.use(createAppI18n("zh-CN"));
    const connectingHtml = await renderToString(connectingApp);
    expect(connectingHtml).toContain("连接中");

    capturedQrTooltips.length = 0;
    bridgeState.snapshot = makeSnapshot({
      config: {
        enabled: false,
        gateUrl: "",
        serverDeviceId: "dev-box-01",
        pairingUrl: null,
        hasDeviceSecret: false,
      },
    });
    const disabledApp = createSSRApp({ render: () => h(RemoteGatewaysCard) });
    disabledApp.use(createPinia());
    disabledApp.use(createAppI18n("zh-CN"));
    const disabledHtml = await renderToString(disabledApp);

    expect(capturedQrTooltips).toHaveLength(0);
    expect(disabledHtml.match(/gateway-qr-trigger/g) ?? []).toHaveLength(0);
    expect(disabledHtml.match(/gateway-copy/g) ?? []).toHaveLength(0);

    // Multi-gateway concurrent state: 2 enabled gateways + 1 disabled gateway
    capturedQrTooltips.length = 0;
    bridgeState.snapshot = makeSnapshot({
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
          connectionStatus: "connecting",
          lastError: null,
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
    });
    const multiApp = createSSRApp({ render: () => h(RemoteGatewaysCard) });
    multiApp.use(createPinia());
    multiApp.use(createAppI18n("zh-CN"));
    const multiHtml = await renderToString(multiApp);

    expect(multiHtml.match(/gateway-qr-trigger/g)).toHaveLength(2);
    expect(multiHtml.match(/gateway-copy/g)).toHaveLength(2);
    expect(multiHtml).toContain("连接中");
    expect(capturedQrTooltips).toEqual([
      {
        value: "https://conflua.preflite.cn/remote/pair?device=dev-box-01",
        label: "Primary Gate 连接二维码",
      },
      {
        value: "https://corp.example.com/remote/pair?device=dev-box-01",
        label: "Corp Gate 连接二维码",
      },
    ]);
  });
});
