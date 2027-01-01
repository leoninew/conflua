import { describe, expect, it } from "vitest";
import { createSSRApp, h } from "vue";
import { renderToString } from "vue/server-renderer";

import SettingsNav from "@/domains/settings/SettingsNav.vue";
import {
  buildSettingsNavGroups,
  resolveActiveAgentRuntime,
  resolveAgentNavHint,
  resolveSettingsCardVisibility,
} from "@/domains/settings/settingsNavigation";
import { createAppI18n } from "@/i18n";
import type { AgentSetupItem } from "@/services/agentSetupApi";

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

describe("Settings navigation, card visibility, and agent status hints", () => {
  it("resolves focused agent runtime and displays nav hints only for non-installed or running agents", async () => {
    expect(resolveActiveAgentRuntime("grok")).toBe("grok");
    expect(resolveActiveAgentRuntime("unknown")).toBe("codex");
    expect(resolveActiveAgentRuntime(undefined)).toBe("codex");

    const agentItems: Partial<Record<AgentSetupItem["runtime"], AgentSetupItem>> = {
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

    expect(resolveAgentNavHint(agentItems.codex)).toBeUndefined();
    expect(resolveAgentNavHint(agentItems.antigravity)).toBe("settings.agentSetup.navHintMissing");
    expect(resolveAgentNavHint(agentItems.grok)).toBe("settings.agentSetup.navHintInvalidPath");
    expect(resolveAgentNavHint(agentItems.claude)).toBe("settings.agentSetup.navHintInstalling");

    const groups = buildSettingsNavGroups({
      showDesktopShellCard: false,
      showExternalEditorCard: false,
      showShortcutsCard: true,
      remoteAccessAvailable: false,
      showRemoteHostsCard: false,
      pendingCount: 0,
      agentItems,
    });

    const app = createSSRApp({
      render: () =>
        h(SettingsNav, {
          label: "设置索引",
          groups,
          activeGroup: "agents",
          activeId: "grok",
        }),
    });
    app.use(createAppI18n("zh-CN"));
    const html = await renderToString(app);

    expect(html).toMatch(/href="#settings-grok"[^>]*aria-current="location"/);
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

  it("gates shortcuts, desktop shell, external editor, and connection cards by viewport and shell capabilities", () => {
    const pcBrowser = resolveSettingsCardVisibility({
      mobile: false,
      androidShell: false,
      desktopShell: false,
      canOpenLocalDesktopWorkspace: false,
      remoteAccessAvailable: true,
      peerSwitcherAvailable: true,
    });
    expect(pcBrowser).toEqual({
      showRemoteHostsCard: true,
      hasConnectionGroup: true,
      showShortcutsCard: true,
      showDesktopShellCard: false,
      showExternalEditorCard: false,
    });

    const pcDesktop = resolveSettingsCardVisibility({
      mobile: false,
      androidShell: false,
      desktopShell: true,
      canOpenLocalDesktopWorkspace: true,
      remoteAccessAvailable: false,
      peerSwitcherAvailable: false,
    });
    expect(pcDesktop).toEqual({
      showRemoteHostsCard: false,
      hasConnectionGroup: false,
      showShortcutsCard: true,
      showDesktopShellCard: true,
      showExternalEditorCard: true,
    });

    const mobileDesktop = resolveSettingsCardVisibility({
      mobile: true,
      androidShell: false,
      desktopShell: true,
      canOpenLocalDesktopWorkspace: true,
      remoteAccessAvailable: true,
      peerSwitcherAvailable: false,
    });
    expect(mobileDesktop.showShortcutsCard).toBe(false);
    expect(mobileDesktop.showDesktopShellCard).toBe(false);
    expect(mobileDesktop.showExternalEditorCard).toBe(false);
    expect(mobileDesktop.hasConnectionGroup).toBe(true);

    const android = resolveSettingsCardVisibility({
      mobile: false,
      androidShell: true,
      desktopShell: false,
      canOpenLocalDesktopWorkspace: false,
      remoteAccessAvailable: false,
      peerSwitcherAvailable: false,
    });
    expect(android.showShortcutsCard).toBe(false);

    const pcGroups = buildSettingsNavGroups({
      showDesktopShellCard: true,
      showExternalEditorCard: true,
      showShortcutsCard: true,
      remoteAccessAvailable: true,
      showRemoteHostsCard: true,
      pendingCount: 2,
      agentItems: {},
    });
    expect(pcGroups.map((group) => group.id)).toEqual([
      "general",
      "shortcuts",
      "connection",
      "agents",
    ]);
    expect(pcGroups[0]!.items.map((item) => item.id)).toEqual([
      "appearance",
      "language",
      "auto-read",
      "alerts",
      "user-name",
      "desktop-shell",
      "external-editor",
      "about",
    ]);
    expect(pcGroups[2]!.items.find((item) => item.id === "remote-auth")?.badge).toBe(2);

    const mobileGroups = buildSettingsNavGroups({
      showDesktopShellCard: false,
      showExternalEditorCard: false,
      showShortcutsCard: false,
      remoteAccessAvailable: false,
      showRemoteHostsCard: false,
      pendingCount: 0,
      agentItems: {},
    });
    expect(mobileGroups.map((group) => group.id)).toEqual(["general", "agents"]);
    expect(mobileGroups[0]!.items.map((item) => item.id)).not.toContain("desktop-shell");
  });

  it("renders an icon for every SettingsNav link across general, shortcuts, connection, and agents groups", async () => {
    const groups = buildSettingsNavGroups({
      showDesktopShellCard: true,
      showExternalEditorCard: false,
      showShortcutsCard: true,
      remoteAccessAvailable: true,
      showRemoteHostsCard: true,
      pendingCount: 0,
      agentItems: {},
    });

    const app = createSSRApp({
      render: () =>
        h(SettingsNav, {
          label: "设置索引",
          groups,
          activeGroup: "general",
          activeId: "appearance",
        }),
    });
    app.use(createAppI18n("zh-CN"));
    const html = await renderToString(app);

    const expectedSectionIds = [
      "appearance",
      "language",
      "auto-read",
      "alerts",
      "user-name",
      "desktop-shell",
      "about",
      "shortcuts",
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
