import { describe, expect, it, vi } from "vitest";
import { createRenderer, createSSRApp, h, nextTick, ref, ssrContextKey, type Component } from "vue";
import { renderToString } from "vue/server-renderer";

import DirectStreamingRow from "@/domains/direct/DirectStreamingRow.vue";
import { createAppI18n } from "@/i18n";
import type { DirectActiveTurnSnapshot } from "@/services/directChatApi";

const activeTurn: DirectActiveTurnSnapshot = {
  channelId: "ch-direct",
  sessionId: "s-1",
  turnId: "turn-1",
  runtime: "claude",
  model: "claude-sonnet-4-6",
  content: "Working on **task**",
  steps: [
    {
      itemId: "step-1",
      kind: "command",
      title: "cargo test",
      status: "completed",
      durationMs: 420,
      detail: "ok",
    },
    {
      itemId: "step-2",
      kind: "mcp",
      title: "task_list",
      status: "running",
      confluaSummary: {
        tool: "task_list",
        category: "task",
        actionKey: "task_list",
        fields: {},
      },
    },
  ],
  status: "streaming",
  startedAt: "2027-01-02T00:00:00.000Z",
};

const thinkingOnlyTurn: DirectActiveTurnSnapshot = {
  ...activeTurn,
  turnId: "turn-thinking",
  content: "",
  steps: [
    {
      itemId: "reason-1",
      kind: "reasoning",
      title: "思考",
      status: "running",
      detail: "Analyzing **header chip** alignment before drafting reply.",
    },
  ],
};

const awaitingFirstTokenTurn: DirectActiveTurnSnapshot = {
  ...activeTurn,
  turnId: "turn-awaiting",
  content: "",
  steps: [],
};

describe("DirectStreamingRow", () => {
  it("renders left-top header steps chip next to runtime name and collapses inline activity panel once content arrives", async () => {
    const app = createSSRApp({
      render: () =>
        h(DirectStreamingRow, {
          activeTurn,
          interrupting: false,
        }),
    });
    app.use(createAppI18n("zh-CN"));
    const html = await renderToString(app);

    expect(html).toContain('data-testid="direct-streaming-row"');
    expect(html).toContain("Claude Code");
    expect(html).not.toContain("claude-sonnet-4-6");
    expect(html).toContain("<strong>task</strong>");
    expect(html).not.toContain("direct-streaming-status");
    expect(html).not.toContain('data-testid="direct-streaming-thinking"');
    expect(html).toMatch(/<span class="sr-only" role="status"[^>]*>生成中…<\/span>/);
    expect(html).toContain('data-testid="direct-stop-button"');
    expect(html).toContain('aria-label="生成中… · 停止生成"');
    expect(html).toContain('title="生成中… · 停止生成"');

    const runtimeIndex = html.indexOf("direct-streaming-runtime-name");
    const toggleIndex = html.indexOf('data-testid="direct-steps-toggle"');
    const metaIndex = html.indexOf("direct-streaming-meta");
    expect(runtimeIndex).toBeGreaterThan(-1);
    expect(toggleIndex).toBeGreaterThan(runtimeIndex);
    expect(toggleIndex).toBeLessThan(metaIndex);

    const stopButtonMatch = html.match(
      /<button[^>]*data-testid="direct-stop-button"[\s\S]*?<\/button>/,
    );
    expect(stopButtonMatch).not.toBeNull();
    const stopButtonHtml = stopButtonMatch![0];
    expect(stopButtonHtml).not.toContain(" disabled");
    expect(stopButtonHtml).toContain("app-spinner");
    expect(stopButtonHtml).toContain("direct-stop-glyph");
    expect(stopButtonHtml).toContain("停止生成");
    expect(html).toContain('aria-expanded="false"');
    expect(html).toContain("已执行 2 个步骤");
    expect(html).not.toContain('data-testid="direct-open-activity"');
    expect(html).not.toContain('data-testid="message-steps-open-activity"');
    expect(html).not.toContain('data-testid="inline-activity-panel"');
    expect(html).not.toContain('data-testid="direct-steps-list"');

    const stoppingApp = createSSRApp({
      render: () =>
        h(DirectStreamingRow, {
          activeTurn,
          interrupting: true,
        }),
    });
    stoppingApp.use(createAppI18n("zh-CN"));
    const stoppingHtml = await renderToString(stoppingApp);
    expect(stoppingHtml).not.toContain("direct-streaming-status");
    expect(stoppingHtml).toMatch(/<span class="sr-only" role="status"[^>]*>正在停止…<\/span>/);
    const stoppingButtonMatch = stoppingHtml.match(
      /<button[^>]*data-testid="direct-stop-button"[\s\S]*?<\/button>/,
    );
    expect(stoppingButtonMatch).not.toBeNull();
    const stoppingButtonHtml = stoppingButtonMatch![0];
    expect(stoppingButtonHtml).toContain("disabled");
    expect(stoppingButtonHtml).toContain("app-spinner");
    expect(stoppingButtonHtml).not.toContain("direct-stop-glyph");
    expect(stoppingButtonHtml).toContain("正在停止…");
  });

  it("renders thinking chip next to runtime name before first token and auto-expands InlineActivityPanel while thinking", async () => {
    const waitingZhApp = createSSRApp({
      render: () => h(DirectStreamingRow, { activeTurn: awaitingFirstTokenTurn }),
    });
    waitingZhApp.use(createAppI18n("zh-CN"));
    const waitingZhHtml = await renderToString(waitingZhApp);
    const waitingRuntimeIndex = waitingZhHtml.indexOf("direct-streaming-runtime-name");
    const waitingChipIndex = waitingZhHtml.indexOf('data-testid="direct-streaming-thinking"');
    const waitingMetaIndex = waitingZhHtml.indexOf("direct-streaming-meta");
    expect(waitingRuntimeIndex).toBeGreaterThan(-1);
    expect(waitingChipIndex).toBeGreaterThan(waitingRuntimeIndex);
    expect(waitingChipIndex).toBeLessThan(waitingMetaIndex);
    expect(waitingZhHtml).not.toContain("claude-sonnet-4-6");
    expect(waitingZhHtml).toContain("正在思考…");
    expect(waitingZhHtml).not.toContain('data-testid="direct-steps-toggle"');
    expect(waitingZhHtml).not.toContain("direct-streaming-content");

    const waitingEnApp = createSSRApp({
      render: () => h(DirectStreamingRow, { activeTurn: awaitingFirstTokenTurn }),
    });
    waitingEnApp.use(createAppI18n("en"));
    const waitingEnHtml = await renderToString(waitingEnApp);
    expect(waitingEnHtml).toContain('data-testid="direct-streaming-thinking"');
    expect(waitingEnHtml).toContain("Thinking…");

    const thinkingApp = createSSRApp({
      render: () => h(DirectStreamingRow, { activeTurn: thinkingOnlyTurn }),
    });
    thinkingApp.use(createAppI18n("zh-CN"));
    const thinkingHtml = await renderToString(thinkingApp);
    expect(thinkingHtml).not.toContain('data-testid="direct-streaming-thinking"');
    expect(thinkingHtml).toContain('data-testid="direct-steps-toggle"');
    expect(thinkingHtml).toContain('aria-expanded="true"');
    expect(thinkingHtml).toContain('data-testid="inline-activity-panel"');
    expect(thinkingHtml).toContain('data-testid="direct-steps-list"');
    expect(thinkingHtml).toContain("activity-reasoning-row");
    expect(thinkingHtml).toContain("<strong>header chip</strong>");
    expect(thinkingHtml).not.toContain('data-testid="message-steps-open-activity"');
  });

  it("auto-expands on steps, collapses when content streams, respects manual toggle, and renders outcome banner", async () => {
    interface MockNode {
      tag: string;
      parent: MockNode | null;
      children: MockNode[];
    }
    const renderer = createRenderer<MockNode, MockNode>({
      patchProp: () => undefined,
      insert: (child, parent) => {
        child.parent = parent;
        parent.children.push(child);
      },
      remove: () => undefined,
      createElement: (tag): MockNode => ({ tag, parent: null, children: [] }),
      createText: (): MockNode => ({ tag: "#text", parent: null, children: [] }),
      createComment: (): MockNode => ({ tag: "#comment", parent: null, children: [] }),
      setText: () => undefined,
      setElementText: () => undefined,
      parentNode: (node) => node.parent,
      nextSibling: () => null,
    });

    type ExposedRow = InstanceType<typeof DirectStreamingRow> & {
      $: { setupState: { handleStepsExpandedUpdate: (next: boolean) => void } };
    };
    let exposed: ExposedRow | null = null;
    const RowMount = {
      ...DirectStreamingRow,
      ssrRender: undefined,
      render: () => null,
    } as unknown as Component;

    const currentTurn = ref<DirectActiveTurnSnapshot>(awaitingFirstTokenTurn);
    const app = renderer.createApp({
      render: () =>
        h(RowMount, {
          activeTurn: currentTurn.value,
          ref: (instance: unknown) => {
            exposed = instance as ExposedRow | null;
          },
        }),
    });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(createAppI18n("zh-CN"));
    app.mount({ tag: "root", parent: null, children: [] });

    expect(exposed!.stepsExpanded).toBe(false);

    // Steps arrive before prose -> auto-expands
    currentTurn.value = {
      ...awaitingFirstTokenTurn,
      steps: thinkingOnlyTurn.steps,
    };
    await nextTick();
    expect(exposed!.stepsExpanded).toBe(true);

    // Prose starts streaming -> auto-collapses
    currentTurn.value = {
      ...currentTurn.value,
      content: "Here is the final answer.",
    };
    await nextTick();
    expect(exposed!.stepsExpanded).toBe(false);

    // Manual toggle locks user preference across subsequent updates within the same turn
    exposed!.$.setupState.handleStepsExpandedUpdate(true);
    await nextTick();
    expect(exposed!.stepsExpanded).toBe(true);
    currentTurn.value = {
      ...currentTurn.value,
      content: "Here is the final answer with more text.",
    };
    await nextTick();
    expect(exposed!.stepsExpanded).toBe(true);

    // Switching to a new turn resets manual lock and auto-expands when steps exist without content
    currentTurn.value = thinkingOnlyTurn;
    await nextTick();
    expect(exposed!.stepsExpanded).toBe(true);
    app.unmount();

    const failApp = createSSRApp({
      render: () =>
        h(DirectStreamingRow, {
          activeTurn: null,
          canRetry: true,
          lastOutcome: {
            turnId: "t-fail",
            status: "failed",
            runtime: "codex",
            model: "gpt-5.4",
            content: "",
            steps: [],
            startedAt: "2027-01-02T00:00:00.000Z",
            finishedAt: "2027-01-02T00:00:01.000Z",
            durationMs: 1000,
            messageId: null,
            messageSeq: null,
            error: "Process exited with code 1",
          },
          onRetry: vi.fn(),
        }),
    });
    failApp.use(createAppI18n("zh-CN"));
    const failHtml = await renderToString(failApp);
    expect(failHtml).toContain('data-testid="direct-outcome-banner"');
    expect(failHtml).toContain("生成失败");
    expect(failHtml).toContain("Process exited with code 1");
    expect(failHtml).toContain('data-testid="direct-retry-button"');
  });
});
