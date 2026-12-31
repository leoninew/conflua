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
import { usePreferencesStore } from "@/stores/preferences";
import { runtimeModelCacheKey, useRuntimeModelsStore } from "@/stores/runtimeModels";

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

import AgentLifecyclePanel, {
  type AgentPanelTab,
} from "@/domains/settings/AgentLifecyclePanel.vue";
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
    savedProxy?: string;
    initialTab?: AgentPanelTab;
    models?: roomApi.SessionModelOption[];
    selectedModels?: string[];
    defaultModel?: string;
    modelReasoningEfforts?: Record<string, string>;
  } = {},
): Promise<string> {
  if (options.remote) {
    enableRemoteMode("pc-remote-01");
  }
  const pinia = createPinia();
  setActivePinia(pinia);
  const setupStore = useAgentSetupStore(pinia);
  const preferencesStore = usePreferencesStore(pinia);
  if (options.savedProxy) {
    preferencesStore.agents[runtime].HTTPS_PROXY = options.savedProxy;
  }
  if (options.selectedModels) {
    preferencesStore.agents[runtime].models = [...options.selectedModels];
  }
  if (options.defaultModel !== undefined) {
    preferencesStore.agents[runtime].defaultModel = options.defaultModel;
  }
  if (options.modelReasoningEfforts !== undefined) {
    preferencesStore.agents[runtime].modelReasoningEfforts = { ...options.modelReasoningEfforts };
  }
  if (options.models) {
    const runtimeModelsStore = useRuntimeModelsStore(pinia);
    runtimeModelsStore.entries[runtimeModelCacheKey(runtime, { local: true })] = {
      models: options.models,
      loadedAt: Date.now(),
      loading: false,
      error: null,
    };
  }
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
        initialTab: options.initialTab,
      }),
  });
  app.use(pinia);
  app.use(createAppI18n("zh-CN"));
  return renderToString(app);
}

async function renderLifecyclePanel(
  item: AgentSetupItem,
  options: {
    mode?: "install" | "update" | "login";
    agentName?: string;
    canInstall?: boolean;
    canOpenLoginTerminal?: boolean;
    activeAction?: "install" | "update";
    sessionJobId?: string | null;
    logs?: string[];
  } = {},
): Promise<string> {
  const app = createSSRApp({
    render: () =>
      h(AgentLifecyclePanel, {
        mode: options.mode ?? "install",
        agentName: options.agentName ?? "Codex",
        item,
        logs: options.logs ?? item.installJob?.logs ?? [],
        canInstall: options.canInstall ?? true,
        canOpenLoginTerminal: options.canOpenLoginTerminal ?? true,
        activeAction: options.activeAction ?? "install",
        sessionJobId: options.sessionJobId ?? item.installJob?.jobId ?? null,
        startingInstall: false,
        cancellingInstall: false,
        openingLoginTerminal: false,
        controlsDisabled: false,
        error: null,
      }),
  });
  app.use(createPinia());
  app.use(createAppI18n("zh-CN"));
  return renderToString(app);
}

describe("AgentSettingsCard & AgentLifecyclePanel (in-page tabs, no modal)", () => {
  beforeEach(() => {
    resetRemoteContextForTest();
    setActivePinia(createPinia());
  });

  afterEach(() => {
    resetRemoteContextForTest();
    vi.resetAllMocks();
  });

  it("defaults missing agent directly to in-page Install tab without modal or duplicate proxy field and skips model loading", async () => {
    const html = await renderCard("codex", makeItem("codex", { status: "missing" }), {
      savedProxy: "http://127.0.0.1:7897",
    });

    expect(html).toContain("未安装");
    expect(html).toContain("重新检测");
    expect(html).toContain('role="tablist"');
    expect(html).toContain(">配置<");
    expect(html).toContain(">安装<");
    expect(html).toContain(">更新<");
    expect(html).toContain(">登录<");
    expect(html).toContain("官方一键安装");
    expect(html).toContain("手动安装");
    expect(html).toContain("chatgpt.com");
    expect(html).toContain("%LOCALAPPDATA%\\Programs\\OpenAI\\Codex\\bin");
    expect(html).toContain("安装命令");
    expect(html).toContain("https://chatgpt.com/codex/install.ps1");
    expect(html).toContain("允许并安装");
    expect(html).toMatch(
      /agent-lifecycle-cmd-row[\s\S]*https:\/\/chatgpt\.com\/codex\/install\.ps1[\s\S]*remote-text-link agent-lifecycle-cmd-action[\s\S]*允许并安装/,
    );
    expect(html).not.toContain("primary-button");
    expect(html).toContain("已安装？手动指定路径");
    expect(html).not.toContain("HTTPS_PROXY");
    expect(html).not.toContain('role="dialog"');
    expect(html).not.toContain("Windows · powershell");
    expect(html).not.toContain("Node.js");
    expect(html).not.toContain("codex login");
    expect(fetchSessionModels).not.toHaveBeenCalled();
  });

  it("defaults installed agent to in-page Config tab with visible path, permission, proxy, and models", async () => {
    vi.mocked(fetchSessionModels).mockResolvedValue([]);
    const html = await renderCard(
      "codex",
      makeItem("codex", {
        status: "installed",
        resolvedPath: "C:\\Users\\demo\\AppData\\Local\\Programs\\OpenAI\\Codex\\bin\\codex.exe",
        version: "0.118.0",
      }),
      { savedProxy: "http://127.0.0.1:7897" },
    );

    expect(html).toContain("已安装");
    expect(html).toContain("v0.118.0");
    expect(html).toContain("重新检测");
    expect(html).toContain(">配置<");
    expect(html).toContain(">安装<");
    expect(html).toContain(">更新<");
    expect(html).toContain(">登录<");
    expect(html).toContain("CLI 路径");
    expect(html).toContain(
      "实际路径：C:\\Users\\demo\\AppData\\Local\\Programs\\OpenAI\\Codex\\bin\\codex.exe",
    );
    expect(html).toContain("权限策略");
    expect(html).toContain("HTTPS_PROXY");
    expect(html).toContain("http://127.0.0.1:7897");
    expect(html).toContain("可用模型");
    expect(html).not.toContain("路径与代理");
    expect(html).not.toContain('role="dialog"');
  });

  it("defaults invalid_path agent to in-page Config tab with default-path recovery and skips model loading", async () => {
    const html = await renderCard(
      "codex",
      makeItem("codex", {
        status: "invalid_path",
        configuredPath: "C:\\broken\\codex.exe",
        detectedDefaultPath: "C:\\Users\\demo\\.codex\\bin\\codex.exe",
      }),
    );

    expect(html).toContain("路径无效");
    expect(html).toContain("改用检测到的默认路径");
    expect(html).toContain("C:\\Users\\demo\\.codex\\bin\\codex.exe");
    expect(html).toContain('class="agent-detected-recovery-actions"');
    expect(html).toContain("CLI 路径");
    expect(html).not.toContain("权限策略");
    expect(html).not.toContain("可用模型");
    expect(fetchSessionModels).not.toHaveBeenCalled();
  });

  it("renders manual install directly in-page on remote hosts with prerequisites and without one-click install", async () => {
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
    expect(html).toContain("安装命令");
    expect(html).toContain("官方文档");
    expect(html).toContain("其他安装方式");
    expect(html).not.toContain("官方一键安装");
    expect(html).not.toContain("允许并安装");
    expect(html).not.toContain("codex login");
  });

  it("renders live running logs directly in-page on the active install tab", async () => {
    const html = await renderCard(
      "codex",
      makeItem("codex", {
        status: "missing",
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
    expect(html).toMatch(
      /agent-lifecycle-status-header[\s\S]*agent-lifecycle-status-actions[\s\S]*取消安装/,
    );
    expect(html).not.toContain('role="dialog"');
  });

  it("shows compact running bar when user switches to Config tab while installation is running", async () => {
    const html = await renderCard(
      "codex",
      makeItem("codex", {
        status: "missing",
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
          logCursor: 1,
          logs: ["Downloading installer..."],
          logsTruncated: false,
          pluginSyncTriggered: false,
        },
      }),
      { initialTab: "config" },
    );

    expect(html).toContain("正在安装 Codex…");
    expect(html).toContain("已通过代理");
    expect(html).toContain("查看进度");
    expect(html).toContain("取消");
  });

  it("renders in-page Update tab with current version, update command, and update action without duplicate proxy input", async () => {
    const html = await renderCard(
      "claude",
      makeItem("claude", {
        status: "installed",
        version: "2.1.10",
      }),
      { initialTab: "update", savedProxy: "http://127.0.0.1:7897" },
    );

    expect(html).toContain("当前版本 v2.1.10");
    expect(html).toContain("更新命令");
    expect(html).toContain("允许并更新");
    expect(html).toMatch(
      /agent-lifecycle-cmd-row[\s\S]*remote-text-link agent-lifecycle-cmd-action[\s\S]*允许并更新/,
    );
    expect(html).not.toContain('class="agent-lifecycle-actions"');
    expect(html).not.toContain("primary-button");
    expect(html).not.toContain("HTTPS_PROXY");
    expect(html).not.toContain("Windows · powershell");
    expect(html).not.toContain("codex login");
  });

  it("renders in-page Login tab with login/verify commands and terminal action without redundant refresh models", async () => {
    const html = await renderCard(
      "codex",
      makeItem("codex", {
        status: "installed",
        version: "0.118.0",
      }),
      { initialTab: "login", canOpenLoginTerminal: true },
    );

    expect(html).toContain("登录命令");
    expect(html).toContain("codex login");
    expect(html).toContain("校验命令");
    expect(html).toContain("codex login status");
    expect(html).toContain("打开终端登录");
    expect(html).toMatch(
      /agent-lifecycle-cmd-row[\s\S]*codex login[\s\S]*agent-lifecycle-cmd-actions[\s\S]*打开终端登录[\s\S]*复制[\s\S]*校验命令/,
    );
    expect(html).not.toContain('class="agent-lifecycle-actions"');
    expect(html).not.toContain("primary-button");
    expect(html).not.toContain("刷新模型");
    expect(html).not.toContain("允许并安装");
    expect(html).not.toContain("允许并更新");
  });

  it("inlines install link in login intro when agent is missing", async () => {
    const html = await renderCard("codex", makeItem("codex", { status: "missing" }), {
      initialTab: "login",
      canOpenLoginTerminal: true,
    });

    expect(html).toMatch(/agent-lifecycle-intro[\s\S]*agent-lifecycle-inline-link[\s\S]*前往安装/);
    expect(html).not.toContain("打开终端登录");
    expect(html).not.toContain('class="agent-lifecycle-actions"');
  });

  it("renders in-place succeeded result with collapsed logs and navigation to login/config", async () => {
    const html = await renderLifecyclePanel(
      makeItem("codex", {
        status: "installed",
        version: "0.118.0",
        resolvedPath: "C:\\Users\\demo\\.codex\\bin\\codex.exe",
        installJob: {
          jobId: "job_done",
          runtime: "codex",
          status: "succeeded",
          usingProxy: false,
          startedAt: "2026-12-17T01:00:00Z",
          finishedAt: "2026-12-17T01:00:12Z",
          exitCode: 0,
          errorCode: null,
          errorMessage: null,
          logCursor: 1,
          logs: ["Installed successfully"],
          logsTruncated: false,
          pluginSyncTriggered: true,
        },
      }),
      { mode: "install", activeAction: "install", sessionJobId: "job_done" },
    );

    expect(html).toContain("安装完成");
    expect(html).toContain("v0.118.0");
    expect(html).toContain("后台已触发 Conflua 插件同步");
    expect(html).toMatch(
      /agent-lifecycle-status-header[\s\S]*agent-lifecycle-status-actions[\s\S]*前往登录[\s\S]*前往配置/,
    );
    expect(html).not.toContain('class="agent-lifecycle-actions"');
    expect(html).toContain("展开日志");
    expect(html).not.toContain("Installed successfully");
    expect(html).not.toContain("codex login");
  });

  it("renders in-place failed result with localized error, expanded logs, and retry action", async () => {
    const html = await renderLifecyclePanel(
      makeItem("codex", {
        status: "missing",
        installJob: {
          jobId: "job_fail",
          runtime: "codex",
          status: "failed",
          usingProxy: false,
          startedAt: "2026-12-17T01:00:00Z",
          finishedAt: "2026-12-17T01:00:05Z",
          exitCode: 1,
          errorCode: "install_download_failed",
          errorMessage: "curl failed",
          logCursor: 1,
          logs: ["curl: (7) Failed to connect"],
          logsTruncated: false,
          pluginSyncTriggered: false,
        },
      }),
      { mode: "install", activeAction: "install", sessionJobId: "job_fail" },
    );

    expect(html).toContain("安装失败");
    expect(html).toContain("（退出码 1）");
    expect(html).toContain("curl: (7) Failed to connect");
    expect(html).toContain("收起日志");
    expect(html).toContain("text-link text-link-inline agent-lifecycle-inline-link");
    expect(html).toContain("重试");
    expect(html).not.toContain('class="agent-lifecycle-actions"');
    expect(html).not.toContain("primary-button");
  });

  it("hides default controls when agent has only one model, and shows default immediately on the first enabled model when multiple exist", async () => {
    const singleHtml = await renderCard(
      "codex",
      makeItem("codex", { status: "installed", version: "0.118.0" }),
      {
        models: [
          {
            id: "m1",
            model: "gpt-5.4",
            displayName: "GPT-5.4",
            description: "",
            defaultReasoningEffort: "medium",
            supportedReasoningEfforts: ["low", "medium", "high"],
          },
        ],
        defaultModel: "gpt-5.4",
      },
    );

    expect(singleHtml).toContain("GPT-5.4");
    expect(singleHtml).not.toContain("agent-model-default-badge");
    expect(singleHtml).not.toContain("agent-model-set-default-btn");
    expect(singleHtml).not.toContain("设为默认");
    expect(singleHtml).toContain("推理强度");
    expect(singleHtml).toMatch(
      /class="agent-model-effort-choice"[^>]*aria-pressed="true"[^>]*title="high"[^>]*>high</,
    );

    const firstEnabledOfManyHtml = await renderCard(
      "codex",
      makeItem("codex", { status: "installed", version: "0.118.0" }),
      {
        models: [
          {
            id: "m1",
            model: "gpt-5.4",
            displayName: "GPT-5.4",
            description: "",
            supportedReasoningEfforts: ["low", "high"],
          },
          {
            id: "m2",
            model: "gpt-5.3-codex",
            displayName: "Codex Fast",
            description: "",
            supportedReasoningEfforts: ["low", "high"],
          },
        ],
        selectedModels: ["gpt-5.4", "legacy-removed"],
        defaultModel: "gpt-5.4",
      },
    );

    expect(firstEnabledOfManyHtml).toContain('class="agent-model-default-badge"');
    expect(firstEnabledOfManyHtml).toContain(">默认<");
    expect(firstEnabledOfManyHtml).not.toContain("agent-model-set-default-btn");
    expect(firstEnabledOfManyHtml).not.toContain("设为默认");
  });

  it("renders default and per-model effort controls without nested buttons when multiple models are selectable", async () => {
    const html = await renderCard(
      "codex",
      makeItem("codex", { status: "installed", version: "0.118.0" }),
      {
        models: [
          {
            id: "m1",
            model: "gpt-5.4",
            displayName: "GPT-5.4",
            description: "",
            defaultReasoningEffort: "medium",
            supportedReasoningEfforts: ["low", "medium", "high", "xhigh"],
          },
          {
            id: "m2",
            model: "grok-static",
            displayName: "Grok Static",
            description: "",
            supportedReasoningEfforts: [],
          },
          {
            id: "m3",
            model: "o3-mini",
            displayName: "o3-mini",
            description: "",
            defaultReasoningEffort: "low",
            supportedReasoningEfforts: ["low", "medium"],
          },
        ],
        selectedModels: ["gpt-5.4", "grok-static"],
        defaultModel: "gpt-5.4",
        modelReasoningEfforts: { "gpt-5.4": "xhigh" },
      },
    );

    // No nested <button> tags inside any <button>.
    expect(html).not.toMatch(/<button\b[^>]*>(?:(?!<\/button>)[\s\S])*<button\b/i);
    // Default label renders cleanly without pill background on gpt-5.4,
    // and "设为默认" reuses shared muted remote-text-link on grok-static.
    expect(html).toContain('class="agent-model-default-badge"');
    expect(html).toContain(">默认<");
    expect(html).toContain("remote-text-link remote-text-link-muted agent-model-set-default-btn");
    expect(html).toContain(">设为默认<");
    // Configured xhigh is highlighted for gpt-5.4 and rendered verbatim without translation.
    expect(html).toMatch(
      /class="agent-model-effort-choice"[^>]*aria-pressed="true"[^>]*title="xhigh"[^>]*>xhigh</,
    );
    // Model with no supportedReasoningEfforts renders no effort group.
    expect(html.match(/class="agent-model-effort-group"/g)).toHaveLength(1);

    // When defaultModel is unset, the first enabled model becomes the default automatically.
    const fallbackHtml = await renderCard(
      "codex",
      makeItem("codex", { status: "installed", version: "0.118.0" }),
      {
        models: [
          {
            id: "m1",
            model: "gpt-5.4",
            displayName: "GPT-5.4",
            description: "",
            supportedReasoningEfforts: ["low", "high"],
          },
          {
            id: "m2",
            model: "gpt-5.3-codex",
            displayName: "GPT-5.3 Codex",
            description: "",
            supportedReasoningEfforts: ["low", "high"],
          },
        ],
        selectedModels: ["gpt-5.4", "gpt-5.3-codex"],
        defaultModel: "",
      },
    );
    expect(fallbackHtml).toMatch(
      /GPT-5\.4[\s\S]*agent-model-default-badge[\s\S]*>默认<[\s\S]*GPT-5\.3 Codex[\s\S]*agent-model-set-default-btn/,
    );
  });
});
