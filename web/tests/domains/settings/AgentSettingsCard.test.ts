import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createSSRApp, h, type SetupContext } from "vue";
import { renderToString } from "vue/server-renderer";

import { createAppI18n } from "@/i18n";
import type { AgentSetupItem } from "@/services/agentSetupApi";
import { enableRemoteMode, resetRemoteContextForTest } from "@/services/remoteContext";
import { fetchSessionModels } from "@/services/roomApi";
import type * as roomApi from "@/services/roomApi";
import { useAgentSetupStore } from "@/stores/agentSetup";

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
  };
});

vi.mock("@/services/roomApi", async (importOriginal) => ({
  ...(await importOriginal<typeof roomApi>()),
  fetchSessionModels: vi.fn(),
}));

import AgentInstallDialog from "@/domains/settings/AgentInstallDialog.vue";
import AgentSettingsCard from "@/domains/settings/AgentSettingsCard.vue";

function makeItem(
  runtime: AgentSetupItem["runtime"],
  overrides: Partial<AgentSetupItem> = {},
): AgentSetupItem {
  return {
    runtime,
    status: "missing",
    configuredPath: runtime === "antigravity" ? "agy" : runtime,
    resolvedPath: null,
    detectedDefaultPath: null,
    version: null,
    httpsProxy: null,
    prerequisites: [],
    guide: {
      docsUrl: "https://developers.openai.com/codex/cli/",
      recommended: {
        id: "native",
        shell: "powershell",
        command:
          'powershell -ExecutionPolicy ByPass -c "irm https://chatgpt.com/codex/install.ps1 | iex"',
        sourceDomain: "chatgpt.com",
        targetDir: "%LOCALAPPDATA%\\Programs\\OpenAI\\Codex\\bin",
        requiresNode: false,
      },
      alternatives: [
        {
          id: "npm",
          command: "npm install -g @openai/codex",
          requiresNode: true,
        },
      ],
      loginCommand: "codex login",
      verifyCommand: "codex login status",
    },
    installJob: null,
    ...overrides,
  };
}

async function renderCard(
  runtime: AgentSetupItem["runtime"],
  item: AgentSetupItem,
  options: {
    platform?: "windows" | "macos" | "linux";
    canInstall?: boolean;
    canOpenLoginTerminal?: boolean;
    remote?: boolean;
  } = {},
): Promise<string> {
  if (options.remote) {
    enableRemoteMode("pc-remote-01");
  }
  const pinia = createPinia();
  setActivePinia(pinia);
  const setupStore = useAgentSetupStore(pinia);
  setupStore.platform = options.platform ?? "windows";
  setupStore.canInstall = options.canInstall ?? true;
  setupStore.canOpenLoginTerminal = options.canOpenLoginTerminal ?? true;
  setupStore.items = { [runtime]: item };
  if (item.installJob) {
    setupStore.logsByRuntime = { [runtime]: [...item.installJob.logs] };
  }

  const app = createSSRApp({
    render: () =>
      h(AgentSettingsCard, {
        runtime,
        sectionId: `settings-${runtime}`,
        local: true,
        active: true,
      }),
  });
  app.use(pinia);
  app.use(createAppI18n("zh-CN"));
  return renderToString(app);
}

describe("AgentSettingsCard & AgentInstallDialog", () => {
  beforeEach(() => {
    resetRemoteContextForTest();
    setActivePinia(createPinia());
  });

  afterEach(() => {
    resetRemoteContextForTest();
    vi.resetAllMocks();
  });

  it("expands install guide and skips loading models when CLI is missing", async () => {
    const html = await renderCard("codex", makeItem("codex", { status: "missing" }));

    expect(html).toContain("未检测到");
    expect(html).toContain("推荐安装方式（Windows）");
    expect(html).toContain("无需 Node.js / npm");
    expect(html).toContain("https://chatgpt.com/codex/install.ps1");
    expect(html).toContain("一键安装");
    expect(html).toContain("codex login");
    expect(html).toContain("尚未检测到 Codex CLI");
    expect(fetchSessionModels).not.toHaveBeenCalled();
  });

  it("collapses install guide by default when CLI is installed with version and resolved path", async () => {
    vi.mocked(fetchSessionModels).mockResolvedValue([]);
    const html = await renderCard(
      "codex",
      makeItem("codex", {
        status: "installed",
        resolvedPath: "C:\\Users\\demo\\AppData\\Local\\Programs\\OpenAI\\Codex\\bin\\codex.exe",
        version: "0.118.0",
      }),
    );

    expect(html).toContain("已安装");
    expect(html).toContain("v0.118.0");
    expect(html).toContain(
      "C:\\Users\\demo\\AppData\\Local\\Programs\\OpenAI\\Codex\\bin\\codex.exe",
    );
    expect(html).toContain("安装指南 / 重装");
    expect(html).not.toContain("推荐安装方式（Windows）");
  });

  it("offers one-click detected default path recovery and skips models when path is invalid", async () => {
    const html = await renderCard(
      "codex",
      makeItem("codex", {
        status: "invalid_path",
        configuredPath: "C:\\broken\\codex.exe",
        detectedDefaultPath: "C:\\Users\\demo\\.codex\\bin\\codex.exe",
      }),
    );

    expect(html).toContain("路径无效");
    expect(html).toContain("使用检测路径");
    expect(html).toContain("当前 Codex CLI 路径无效");
    expect(fetchSessionModels).not.toHaveBeenCalled();
  });

  it("degrades to read-only guide in remote mode or when canInstall is false", async () => {
    const html = await renderCard(
      "claude",
      makeItem("claude", {
        status: "missing",
        prerequisites: [
          {
            id: "git-bash",
            satisfied: false,
            required: true,
            docsUrl: "https://git-scm.com/downloads/win",
          },
        ],
      }),
      { canInstall: false, canOpenLoginTerminal: false, remote: true },
    );

    expect(html).toContain("Windows 运行 Claude Code 需要 Git Bash");
    expect(html).toContain("一键安装仅支持在本机桌面端操作");
    expect(html).not.toContain(">一键安装<");
    expect(html).not.toContain("打开终端登录");
  });

  it("keeps guide expanded and shows progress, proxy tag, cancel button, and logs during running install", async () => {
    const html = await renderCard(
      "codex",
      makeItem("codex", {
        status: "installed",
        installJob: {
          jobId: "job_live",
          runtime: "codex",
          status: "running",
          usingProxy: true,
          startedAt: "2026-12-17T01:00:00Z",
          finishedAt: null,
          exitCode: null,
          errorCode: null,
          errorMessage: null,
          logCursor: 2,
          logs: ["Downloading installer...", "Installing binary..."],
          logsTruncated: false,
          pluginSyncTriggered: false,
        },
      }),
    );

    expect(html).toContain("安装中…");
    expect(html).toContain("已通过代理");
    expect(html).toContain("Downloading installer...");
    expect(html).toContain("Installing binary...");
    expect(html).toContain("取消");
  });

  it("renders AgentInstallDialog with command, domain, target dir, unsaved proxy notice, and cancel default focus target", async () => {
    const item = makeItem("codex");
    const app = createSSRApp({
      render: () =>
        h(AgentInstallDialog, {
          open: true,
          agentName: "Codex",
          isReinstall: false,
          guide: item.guide,
          platform: "windows",
          savedProxy: "",
          draftProxy: "http://127.0.0.1:7897",
          draftProxyInvalid: false,
          submitting: false,
          error: null,
        }),
    });
    app.use(createPinia());
    app.use(createAppI18n("zh-CN"));

    const html = await renderToString(app);
    expect(html).toContain("安装 Codex");
    expect(html).toContain("chatgpt.com");
    expect(html).toContain("%LOCALAPPDATA%\\Programs\\OpenAI\\Codex\\bin");
    expect(html).toContain("https://chatgpt.com/codex/install.ps1");
    expect(html).toContain("检测到未保存的 HTTPS_PROXY（http://127.0.0.1:7897）");
    expect(html).toContain("保存代理并安装");
    expect(html).toContain("data-agent-install-cancel");
  });

  it("disables install confirmation in AgentInstallDialog when draft proxy is invalid", async () => {
    const item = makeItem("codex");
    const app = createSSRApp({
      render: () =>
        h(AgentInstallDialog, {
          open: true,
          agentName: "Codex",
          isReinstall: true,
          guide: item.guide,
          platform: "windows",
          savedProxy: "",
          draftProxy: "not-a-proxy",
          draftProxyInvalid: true,
          submitting: false,
          error: null,
        }),
    });
    app.use(createPinia());
    app.use(createAppI18n("zh-CN"));

    const html = await renderToString(app);
    expect(html).toContain("重新安装 / 更新 Codex");
    expect(html).toContain("当前输入的 HTTPS_PROXY 格式无效");
    expect(html).toMatch(/disabled[^>]*>[\s\S]*?允许并安装/);
  });
});
