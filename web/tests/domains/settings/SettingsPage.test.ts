import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createSSRApp, h, ref, type SetupContext } from "vue";
import { createMemoryHistory, createRouter } from "vue-router";
import { renderToString } from "vue/server-renderer";

import { createAppI18n } from "@/i18n";
import type { AgentSetupItem } from "@/services/agentSetupApi";
import type * as remoteAccessBridge from "@/services/remoteAccessBridge";
import { resetRemoteContextForTest } from "@/services/remoteContext";
import { fetchSessionModels } from "@/services/roomApi";
import type * as roomApi from "@/services/roomApi";
import { useAgentSetupStore } from "@/stores/agentSetup";

const { remoteAccessAvailable, peerSwitcherAvailable } = vi.hoisted(() => ({
  remoteAccessAvailable: { value: false },
  peerSwitcherAvailable: { value: false },
}));

vi.mock("@/services/remoteAccessBridge", async (importOriginal) => {
  const actual = await importOriginal<typeof remoteAccessBridge>();
  return {
    ...actual,
    useRemoteAccessBridge: () => ({
      ...actual.useRemoteAccessBridge(),
      available: ref(remoteAccessAvailable.value),
      snapshot: ref(null),
    }),
  };
});

vi.mock("@/domains/remote/desktopPeerSwitcher", () => {
  const createState = () => ({
    available: ref(peerSwitcherAvailable.value),
    localLabel: ref(""),
    targets: ref([]),
    liveStatuses: ref({}),
    peersRevision: ref(0),
    managing: ref(false),
    localAddressesOpen: ref(false),
    addNavigateOnSuccess: ref(true),
    pairing: ref(undefined),
    pairingAutoStart: ref(false),
    pairingNavigateOnSuccess: ref(true),
    pairingDestination: ref(undefined),
    setLiveStatus: vi.fn(),
    pruneLiveStatuses: vi.fn(),
    probeTargetStatus: vi.fn(),
    notifyPeersChanged: vi.fn(),
    openAddDialog: vi.fn(),
    openLocalAddresses: vi.fn(),
    closeLocalAddresses: vi.fn(),
    openPairing: vi.fn(),
    closePairing: vi.fn(),
    select: vi.fn(),
  });
  return {
    useOptionalDesktopPeerSwitcher: createState,
    useDesktopPeerSwitcher: createState,
  };
});

vi.mock("reka-ui", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  const passthrough = (_props: Record<string, unknown>, { slots }: SetupContext) =>
    slots.default?.();

  return {
    ...actual,
    DialogRoot: (props: { open?: boolean }, { slots }: SetupContext) =>
      props.open ? h("div", { "data-dialog-open": "true" }, slots.default?.()) : null,
    DialogPortal: passthrough,
    DialogOverlay: () => h("div", { class: "dialog-overlay" }),
    DialogContent: (_props: Record<string, unknown>, { attrs, slots }: SetupContext) =>
      h("div", { role: "dialog", class: attrs.class }, slots.default?.()),
    DialogTitle: (_props: Record<string, unknown>, { slots }: SetupContext) =>
      h("h2", slots.default?.()),
    DialogClose: passthrough,
    DialogTrigger: passthrough,
    SelectRoot: passthrough,
    SelectTrigger: (_props: Record<string, unknown>, { slots }: SetupContext) =>
      h("button", { type: "button" }, slots.default?.()),
    SelectValue: (props: { placeholder?: string }) => h("span", props.placeholder ?? ""),
    SelectIcon: passthrough,
    SelectPortal: passthrough,
    SelectContent: passthrough,
    SelectViewport: passthrough,
    SelectItem: passthrough,
    SelectItemText: passthrough,
    SwitchRoot: (_props: Record<string, unknown>, { slots }: SetupContext) =>
      h("button", { type: "button", role: "switch" }, slots.default?.()),
    SwitchThumb: () => h("span"),
  };
});

vi.mock("@/services/roomApi", async (importOriginal) => ({
  ...(await importOriginal<typeof roomApi>()),
  fetchSessionModels: vi.fn(),
}));

import SettingsPage from "@/domains/settings/SettingsPage.vue";

function makeItem(
  runtime: AgentSetupItem["runtime"],
  overrides: Partial<AgentSetupItem> = {},
): AgentSetupItem {
  return {
    runtime,
    status: "installed",
    configuredPath: runtime === "antigravity" ? "agy" : runtime,
    resolvedPath: `C:\\bin\\${runtime}.exe`,
    detectedDefaultPath: null,
    version: "1.0.0",
    httpsProxy: null,
    prerequisites: [],
    guide: {
      docsUrl: `https://example.com/${runtime}`,
      recommended: {
        id: "native",
        shell: "powershell",
        command: `irm https://example.com/${runtime}/install.ps1 | iex`,
        sourceDomain: "example.com",
        targetDir: "%USERPROFILE%\\.local\\bin",
        requiresNode: false,
      },
      alternatives: [],
      loginCommand: `${runtime} login`,
      verifyCommand: `${runtime} --version`,
    },
    installJob: null,
    ...overrides,
  };
}

describe("SettingsPage single-agent focus view", () => {
  beforeEach(() => {
    remoteAccessAvailable.value = false;
    peerSwitcherAvailable.value = false;
    resetRemoteContextForTest();
    setActivePinia(createPinia());
    vi.mocked(fetchSessionModels).mockResolvedValue([]);
  });

  afterEach(() => {
    resetRemoteContextForTest();
    vi.unstubAllGlobals();
    vi.resetAllMocks();
  });

  it("renders only the selected agent card and displays subtle nav hints for non-installed agents only", async () => {
    const pinia = createPinia();
    setActivePinia(pinia);
    const setupStore = useAgentSetupStore(pinia);
    setupStore.platform = "windows";
    setupStore.canInstall = true;
    setupStore.canOpenLoginTerminal = true;
    setupStore.items = {
      codex: makeItem("codex", { status: "installed", version: "0.118.0" }),
      antigravity: makeItem("antigravity", { status: "missing" }),
      grok: makeItem("grok", { status: "invalid_path" }),
      claude: makeItem("claude", {
        status: "missing",
        installJob: {
          jobId: "job_claude",
          runtime: "claude",
          status: "running",
          usingProxy: false,
          startedAt: "2026-12-17T01:00:00Z",
          finishedAt: null,
          exitCode: null,
          errorCode: null,
          errorMessage: null,
          logCursor: 0,
          logs: [],
          logsTruncated: false,
          pluginSyncTriggered: false,
        },
      }),
    };

    const router = createRouter({
      history: createMemoryHistory(),
      routes: [{ path: "/settings", component: SettingsPage }],
    });
    await router.push("/settings#settings-grok");
    await router.isReady();

    const app = createSSRApp({
      render: () => h(SettingsPage),
    });
    app.use(pinia);
    app.use(router);
    app.use(createAppI18n("zh-CN"));

    const html = await renderToString(app);

    // Only the selected agent card (#settings-grok) is mounted in #settings-agents
    expect(html).toContain('id="settings-grok"');
    expect(html).not.toContain('id="settings-codex"');
    expect(html).not.toContain('id="settings-antigravity"');
    expect(html).not.toContain('id="settings-claude"');

    // Left nav shows subtle hints for missing / invalid_path / running, and keeps installed clean
    expect(html).toMatch(
      /href="#settings-antigravity"[\s\S]*?<span class="settings-index-hint"[^>]*>未安装<\/span>/,
    );
    expect(html).toMatch(
      /href="#settings-grok"[\s\S]*?<span class="settings-index-hint"[^>]*>路径无效<\/span>/,
    );
    expect(html).toMatch(
      /href="#settings-claude"[\s\S]*?<span class="settings-index-hint"[^>]*>安装中<\/span>/,
    );
    const codexNavMatch = html.match(/href="#settings-codex"[\s\S]*?<\/a>/);
    expect(codexNavMatch?.[0]).not.toContain("settings-index-hint");
  });

  it("shows the shortcuts nav item and card on PC viewports and hides them on mobile viewports", async () => {
    remoteAccessAvailable.value = true;
    peerSwitcherAvailable.value = true;

    const pinia = createPinia();
    setActivePinia(pinia);
    const router = createRouter({
      history: createMemoryHistory(),
      routes: [{ path: "/settings", component: SettingsPage }],
    });
    await router.push("/settings#settings-shortcuts");
    await router.isReady();

    vi.stubGlobal("window", {
      matchMedia: () => ({
        matches: false,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      }),
    });

    const pcApp = createSSRApp({
      render: () => h(SettingsPage),
    });
    pcApp.use(pinia);
    pcApp.use(router);
    pcApp.use(createAppI18n("zh-CN"));
    const pcHtml = await renderToString(pcApp);

    expect(pcHtml).toContain('href="#settings-alerts"');
    expect(pcHtml).toContain('id="settings-alerts"');
    expect(pcHtml).toContain('href="#settings-shortcuts"');
    expect(pcHtml).toContain('id="settings-shortcuts"');
    const autoReadIndex = pcHtml.indexOf('id="settings-auto-read"');
    const alertsIndex = pcHtml.indexOf('id="settings-alerts"');
    const userNameIndex = pcHtml.indexOf('id="settings-user-name"');
    const aboutIndex = pcHtml.indexOf('id="settings-about"');
    const shortcutsNavIndex = pcHtml.indexOf('href="#settings-shortcuts"');
    const aboutNavIndex = pcHtml.indexOf('href="#settings-about"');
    const connectionNavIndex = pcHtml.indexOf('href="#settings-remote-lan"');
    expect(autoReadIndex).toBeGreaterThan(-1);
    expect(alertsIndex).toBeGreaterThan(autoReadIndex);
    expect(userNameIndex).toBeGreaterThan(alertsIndex);
    expect(aboutIndex).toBeGreaterThan(userNameIndex);
    expect(shortcutsNavIndex).toBeGreaterThan(aboutNavIndex);
    expect(connectionNavIndex).toBeGreaterThan(shortcutsNavIndex);

    vi.stubGlobal("window", {
      matchMedia: () => ({
        matches: true,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      }),
    });

    const mobileApp = createSSRApp({
      render: () => h(SettingsPage),
    });
    mobileApp.use(pinia);
    mobileApp.use(router);
    mobileApp.use(createAppI18n("zh-CN"));
    const mobileHtml = await renderToString(mobileApp);

    expect(mobileHtml).not.toContain('href="#settings-shortcuts"');
    expect(mobileHtml).not.toContain('id="settings-shortcuts"');
  });

  it("shows the desktop shell nav item and card only in desktop shell on non-mobile viewports", async () => {
    const pinia = createPinia();
    setActivePinia(pinia);
    const router = createRouter({
      history: createMemoryHistory(),
      routes: [{ path: "/settings", component: SettingsPage }],
    });
    await router.push("/settings#settings-desktop-shell");
    await router.isReady();

    // Regular browser (no desktop shell marker) hides desktop shell card
    vi.stubGlobal("window", {
      matchMedia: () => ({
        matches: false,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      }),
    });
    const browserApp = createSSRApp({
      render: () => h(SettingsPage),
    });
    browserApp.use(pinia);
    browserApp.use(router);
    browserApp.use(createAppI18n("zh-CN"));
    const browserHtml = await renderToString(browserApp);
    expect(browserHtml).not.toContain('href="#settings-desktop-shell"');
    expect(browserHtml).not.toContain('id="settings-desktop-shell"');

    // Desktop shell (Tauri marker present) + PC viewport shows desktop shell nav item and card
    vi.stubGlobal("window", {
      __confluaDesktopShell: { kind: "tauri", apiVersion: 1 },
      matchMedia: () => ({
        matches: false,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      }),
    });
    const desktopApp = createSSRApp({
      render: () => h(SettingsPage),
    });
    desktopApp.use(pinia);
    desktopApp.use(router);
    desktopApp.use(createAppI18n("zh-CN"));
    const desktopHtml = await renderToString(desktopApp);
    expect(desktopHtml).toContain('href="#settings-desktop-shell"');
    expect(desktopHtml).toContain('id="settings-desktop-shell"');
    const userNameIndex = desktopHtml.indexOf('id="settings-user-name"');
    const desktopShellIndex = desktopHtml.indexOf('id="settings-desktop-shell"');
    const aboutIndex = desktopHtml.indexOf('id="settings-about"');
    expect(desktopShellIndex).toBeGreaterThan(userNameIndex);
    expect(aboutIndex).toBeGreaterThan(desktopShellIndex);

    // Desktop shell on mobile viewport hides desktop shell nav item and card
    vi.stubGlobal("window", {
      __confluaDesktopShell: { kind: "tauri", apiVersion: 1 },
      matchMedia: () => ({
        matches: true,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      }),
    });
    const mobileDesktopApp = createSSRApp({
      render: () => h(SettingsPage),
    });
    mobileDesktopApp.use(pinia);
    mobileDesktopApp.use(router);
    mobileDesktopApp.use(createAppI18n("zh-CN"));
    const mobileDesktopHtml = await renderToString(mobileDesktopApp);
    expect(mobileDesktopHtml).not.toContain('href="#settings-desktop-shell"');
    expect(mobileDesktopHtml).not.toContain('id="settings-desktop-shell"');
  });

  it("renders an icon for every settings sidebar navigation item across general, connection, and agents groups", async () => {
    remoteAccessAvailable.value = true;
    peerSwitcherAvailable.value = true;

    const pinia = createPinia();
    setActivePinia(pinia);
    const router = createRouter({
      history: createMemoryHistory(),
      routes: [{ path: "/settings", component: SettingsPage }],
    });
    await router.push("/settings");
    await router.isReady();

    vi.stubGlobal("window", {
      __confluaDesktopShell: { kind: "tauri", apiVersion: 1 },
      matchMedia: () => ({
        matches: false,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      }),
    });

    const app = createSSRApp({
      render: () => h(SettingsPage),
    });
    app.use(pinia);
    app.use(router);
    app.use(createAppI18n("zh-CN"));
    const html = await renderToString(app);

    const expectedSectionIds = [
      "appearance",
      "language",
      "auto-read",
      "alerts",
      "user-name",
      "shortcuts",
      "desktop-shell",
      "about",
      "remote-lan",
      "remote-gateways",
      "remote-hosts",
      "remote-auth",
      "codex",
      "antigravity",
      "grok",
      "claude",
    ];

    for (const id of expectedSectionIds) {
      const linkMatch = html.match(
        new RegExp(
          `<a[^>]*href="#settings-${id}"[^>]*class="settings-index-link"[^>]*>[\\s\\S]*?<\\/a>`,
        ),
      );
      expect(linkMatch, `nav link for #settings-${id} should exist`).toBeTruthy();
      expect(linkMatch![0], `nav link for #settings-${id} should contain an icon`).toContain(
        "<svg",
      );
    }
  });
});
