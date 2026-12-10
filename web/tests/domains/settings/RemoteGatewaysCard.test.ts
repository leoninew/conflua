import { createPinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createSSRApp, h, ref, type Component } from "vue";
import { createMemoryHistory, createRouter } from "vue-router";
import { renderToString } from "vue/server-renderer";

import ConnectionsPage from "@/domains/remote/ConnectionsPage.vue";
import { provideDesktopPeerSwitcher } from "@/domains/remote/desktopPeerSwitcher";
import RemoteInstanceButton from "@/domains/remote/RemoteInstanceButton.vue";
import RemoteAuthSettingsCard from "@/domains/settings/RemoteAuthSettingsCard.vue";
import RemoteGatewaysCard from "@/domains/settings/RemoteGatewaysCard.vue";
import RemoteHostsSettingsCard from "@/domains/settings/RemoteHostsSettingsCard.vue";
import RemoteLanAccessCard from "@/domains/settings/RemoteLanAccessCard.vue";
import { i18n } from "@/i18n";
import type { RemoteAccessStateSnapshot } from "@/services/remoteAccessBridge";
import {
  enableLanMode,
  enableRemoteMode,
  markAuthorized,
  resetRemoteContextForTest,
} from "@/services/remoteContext";

const bridgeSnapshot = ref<RemoteAccessStateSnapshot | null>(null);
const bridgeAvailable = ref(true);

vi.mock("@/services/remoteAccessBridge", () => ({
  useRemoteAccessBridge: () => ({
    available: bridgeAvailable,
    snapshot: bridgeSnapshot,
    error: ref(null),
    refresh: vi.fn(),
    saveLanConfig: vi.fn(),
    setLanEnabled: vi.fn(),
    saveConfig: vi.fn(),
    setEnabled: vi.fn(),
    addGateway: vi.fn(),
    updateGateway: vi.fn(),
    selectGateway: vi.fn(),
    deleteGateway: vi.fn(),
    approve: vi.fn(),
    reject: vi.fn(),
    revoke: vi.fn(),
  }),
}));

async function renderComponent(
  component: Component,
  props: Record<string, unknown> = {},
  options: { path?: string; beforeRender?: () => void } = {},
): Promise<string> {
  const router = createRouter({
    history: createMemoryHistory(),
    routes: [
      { path: "/preferences", name: "preferences", component: { template: "<div />" } },
      { path: "/connections", name: "connections", component: { template: "<div />" } },
      { path: "/", name: "room", component: { template: "<div />" } },
    ],
  });
  await router.push(options.path ?? "/preferences");
  await router.isReady();
  const app = createSSRApp({
    setup() {
      options.beforeRender?.();
      return () => h(component, props);
    },
  });
  app.use(createPinia());
  app.use(i18n);
  app.use(router);
  return renderToString(app);
}

describe("Remote settings cards and unified mode badges", () => {
  beforeEach(() => {
    resetRemoteContextForTest();
    i18n.global.locale.value = "zh-CN";
    bridgeAvailable.value = true;
    bridgeSnapshot.value = {
      lan: {
        enabled: true,
        port: 9082,
        status: "listening",
        lastError: null,
        selectedHost: "192.168.1.10",
        addresses: [
          {
            host: "192.168.1.10",
            label: "Wi-Fi",
            url: "http://192.168.1.10:9082",
            preferred: true,
          },
        ],
        pairingUrl: "http://192.168.1.10:9082",
      },
      config: {
        enabled: true,
        gateUrl: "https://gate.example.com",
        instanceId: "pc-local-01",
        hasInstanceSecret: true,
        pairingUrl: "https://gate.example.com/remote?instance=pc-local-01",
      },
      gateways: [{ id: "gw-1", label: "Public Gate", url: "https://gate.example.com" }],
      connectionStatus: "connected",
      lastError: null,
      connectedAt: "2026-12-10T05:00:00Z",
      pendingPairings: [
        {
          accessMode: "gate",
          requestId: "req-1",
          instanceId: "pc-local-01",
          deviceLabel: "iPhone",
          fingerprint: "fp-1",
          confirmCode: "123456",
          receivedAt: "2026-12-10T05:00:00Z",
          expiresAt: "2026-12-10T05:03:00Z",
        },
      ],
      grants: [
        {
          accessMode: "lan",
          grantId: "grant-1",
          instanceId: "pc-local-01",
          deviceLabel: "Android",
          fingerprint: "fp-2",
          createdAt: "2026-12-10T04:00:00Z",
          firstUsedAt: null,
          lastSeenAt: null,
          revokedAt: null,
          status: "active",
        },
      ],
    };
  });

  afterEach(() => {
    resetRemoteContextForTest();
    i18n.global.locale.value = "en";
    vi.unstubAllGlobals();
  });

  it("renders RemoteLanAccessCard for PC local LAN settings and hides it when bridge is unavailable", async () => {
    vi.stubGlobal("window", {
      pywebview: { api: {} },
      location: { origin: "http://127.0.0.1:9082" },
    });

    const pcHtml = await renderComponent(RemoteLanAccessCard);
    expect(pcHtml).toContain('id="settings-remote-lan"');
    expect(pcHtml).toContain("局域网");
    expect(pcHtml).toContain('data-tone="success"');
    expect(pcHtml).toContain("9082");

    bridgeAvailable.value = false;
    const remoteHtml = await renderComponent(RemoteLanAccessCard);
    expect(remoteHtml).not.toContain('id="settings-remote-lan"');
  });

  it("renders RemoteGatewaysCard gateway title without bottom address subline", async () => {
    vi.stubGlobal("window", {
      pywebview: { api: {} },
      location: { origin: "http://127.0.0.1:9082" },
    });

    const html = await renderComponent(RemoteGatewaysCard, {
      sectionId: "settings-remote-gateways",
    });

    expect(html).toContain(">网关<");
    expect(html).not.toContain("网关管理");
    expect(html).toContain("Public Gate");
    expect(html).toContain("status-badge");
    expect(html).toContain('data-tone="success"');
    expect(html).not.toContain("access-status-badge");
    expect(html).not.toContain("entity-card-sub");
    expect(html).not.toContain(">https://gate.example.com<");
  });

  it("renders RemoteHostsSettingsCard for active Gate and LAN gateways without bottom address sublines", async () => {
    bridgeAvailable.value = false;
    vi.stubGlobal("window", {
      location: { origin: "https://gate.example.com", pathname: "/connections", search: "" },
    });
    enableRemoteMode("pc-home-01");
    markAuthorized("pc-home-01");

    for (const standalone of [false, true]) {
      const html = await renderComponent(
        RemoteHostsSettingsCard,
        { sectionId: "settings-remote-hosts", standalone },
        {
          beforeRender: () => {
            provideDesktopPeerSwitcher(ref(false), ref(false), vi.fn());
          },
        },
      );

      expect(html).toContain("pc-home-01");
      expect(html).toContain("remote-mode-badge");
      expect(html).not.toContain("entity-mode-badge");
      expect(html).not.toContain("entity-card-sub");
      expect(html).not.toContain(">https://gate.example.com · pc-home-01<");
    }

    // Remote LAN mode only shows the active LAN device and excludes other Android LAN gateways
    resetRemoteContextForTest();
    vi.stubGlobal("window", {
      location: {
        origin: "http://192.168.1.20:9082",
        hostname: "192.168.1.20",
        pathname: "/connections",
        search: "",
      },
      __confluaAndroidShell: {
        getShellInfo: () =>
          JSON.stringify({
            apiVersion: 3,
            platform: "android",
            appVersion: "1.5.0",
            deviceLabel: "Pixel",
            defaultGatewayOrigin: "https://gate.example.com",
            activeGateway: {
              id: "gw-lan-1",
              label: "Office LAN",
              origin: "http://192.168.1.20:9082",
            },
            gateways: [
              { id: "gw-lan-1", label: "Office LAN", origin: "http://192.168.1.20:9082" },
              { id: "gw-lan-2", label: "Studio LAN", origin: "http://192.168.1.21:9082" },
            ],
            gatewayCount: 2,
          }),
        selectGateway: vi.fn(),
        addGateway: vi.fn(),
        renameGateway: vi.fn(),
        removeGateway: vi.fn(),
        restoreDefaultGateway: vi.fn(),
      },
    });
    enableLanMode("pc-office-01", "Office Desk");

    const lanHtml = await renderComponent(
      RemoteHostsSettingsCard,
      { sectionId: "connections-devices", standalone: true },
      {
        beforeRender: () => {
          provideDesktopPeerSwitcher(ref(false), ref(false), vi.fn());
        },
      },
    );
    expect(lanHtml).toContain("Office Desk");
    expect(lanHtml).toContain("remote-mode-badge");
    expect(lanHtml).not.toContain("Studio LAN");
  });

  it("renders ConnectionsPage with top Gateways section (no LAN inbound card) and bottom Connected devices section", async () => {
    vi.stubGlobal("window", {
      pywebview: { api: {} },
      location: { origin: "http://127.0.0.1:9082", pathname: "/connections", search: "" },
    });

    const html = await renderComponent(
      ConnectionsPage,
      {},
      {
        path: "/connections",
        beforeRender: () => {
          provideDesktopPeerSwitcher(ref(true), ref(false), vi.fn());
        },
      },
    );

    expect(html).toContain('id="connections-gateways"');
    expect(html).toContain('id="connections-devices"');
    expect(html).toContain(">网关<");
    expect(html).toContain(">已连接设备<");
    expect(html).toContain("Public Gate");
    expect(html).not.toContain('id="settings-remote-lan"');
  });

  it("uses unified remote-mode-badge across RemoteAuthSettingsCard and RemoteInstanceButton", async () => {
    vi.stubGlobal("window", {
      pywebview: { api: {} },
      location: { origin: "http://127.0.0.1:9082" },
    });
    const authHtml = await renderComponent(RemoteAuthSettingsCard, {
      sectionId: "settings-remote-auth",
    });
    expect(authHtml).toContain("remote-mode-badge");
    expect(authHtml).toContain('class="status-badge" data-tone="warning"');
    expect(authHtml).toContain("123456");
    expect(authHtml).toContain("remote-pending-info");
    expect(authHtml).not.toContain("remote-pending-fp");
    expect(authHtml).not.toContain("pending-count-badge");
    expect(authHtml).not.toContain("source-badge");

    resetRemoteContextForTest();
    vi.stubGlobal("window", {
      location: { origin: "https://gate.example.com", pathname: "/", search: "" },
    });
    enableRemoteMode("pc-home-01");
    markAuthorized("pc-home-01");
    const buttonHtml = await renderComponent(RemoteInstanceButton);
    expect(buttonHtml).toContain("remote-mode-badge");
    expect(buttonHtml).not.toContain("remote-instance-mode-tag");
  });
});
