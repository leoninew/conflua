import { createPinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createSSRApp, h, ref, type Component } from "vue";
import { createMemoryHistory, createRouter } from "vue-router";
import { renderToString } from "vue/server-renderer";

import { provideDesktopPeerSwitcher } from "@/domains/remote/desktopPeerSwitcher";
import RemoteInstanceButton from "@/domains/remote/RemoteInstanceButton.vue";
import RemoteAccessCard from "@/domains/settings/RemoteAccessCard.vue";
import RemoteAuthSettingsCard from "@/domains/settings/RemoteAuthSettingsCard.vue";
import RemoteHostsSettingsCard from "@/domains/settings/RemoteHostsSettingsCard.vue";
import { i18n } from "@/i18n";
import type { RemoteAccessStateSnapshot } from "@/services/remoteAccessBridge";
import {
  enableRemoteMode,
  markAuthorized,
  rememberSavedConnection,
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

  it("renders RemoteAccessCard gateway title without bottom address subline", async () => {
    vi.stubGlobal("window", {
      pywebview: { api: {} },
      location: { origin: "http://127.0.0.1:9082" },
    });

    const html = await renderComponent(RemoteAccessCard, { sectionId: "settings-remote-gateways" });

    expect(html).toContain(">网关<");
    expect(html).not.toContain("网关管理");
    expect(html).toContain("Public Gate");
    expect(html).toContain("status-badge");
    expect(html).toContain('data-tone="success"');
    expect(html).not.toContain("access-status-badge");
    expect(html).not.toContain("entity-card-sub");
    expect(html).not.toContain(">https://gate.example.com<");
  });

  it("renders RemoteHostsSettingsCard without bottom address subline and uses unified remote-mode-badge", async () => {
    vi.stubGlobal("window", {
      location: { origin: "https://gate.example.com", pathname: "/preferences", search: "" },
    });
    enableRemoteMode("pc-home-01");
    markAuthorized("pc-home-01");
    rememberSavedConnection({
      mode: "lan",
      url: "http://192.168.1.20:9082",
      origin: "http://192.168.1.20:9082",
      label: "Lab LAN",
    });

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
      expect(html).toContain("Lab LAN");
      expect(html).toContain("remote-mode-badge");
      expect(html).not.toContain("entity-mode-badge");
      expect(html).not.toContain("entity-card-sub");
      expect(html).not.toContain(">https://gate.example.com · pc-home-01<");
      expect(html).not.toContain(">http://192.168.1.20:9082<");
    }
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
    expect(authHtml).toContain("123456");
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
