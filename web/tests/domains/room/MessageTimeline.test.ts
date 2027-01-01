import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  createRenderer,
  createSSRApp,
  h,
  nextTick,
  ref,
  ssrContextKey,
  withMemo,
  type Component,
  type SetupContext,
  type VNode,
} from "vue";
import { renderToString } from "vue/server-renderer";

import { createAppI18n } from "@/i18n";
import type { Channel } from "@/services/channelApi";
import { isContextMenuOpen, resetContextMenuForTest, useContextMenu } from "@/services/contextMenu";
import type { Member, RoomMessage } from "@/services/roomApi";
import { resetSpeechPlaybackForTest, useSpeechPlayback } from "@/services/speechPlayback";
import { useToastsStore } from "@/stores/toasts";

const { copyTextMock } = vi.hoisted(() => ({
  copyTextMock: vi.fn<(...args: unknown[]) => Promise<void>>(() => Promise.resolve()),
}));

vi.mock("@/utils/clipboard", () => ({
  copyText: (...args: unknown[]) => copyTextMock(...args),
}));

vi.mock("@/components/AppIcon.vue", () => ({
  default: {
    name: "AppIcon",
    props: { name: { type: String, required: true } },
    render(this: { name: string }) {
      return h("span", { "data-icon": this.name });
    },
  },
}));

vi.mock("@/domains/room/MemberActionMenuButton.vue", () => ({
  default: {
    name: "MemberActionMenuButton",
    props: { member: { type: Object, required: true } },
    render(this: { member: { name: string } }) {
      return h("span", { class: "member-stub" }, this.member.name);
    },
  },
}));

vi.mock("@/components/ImageLightbox.vue", () => ({
  default: {
    name: "ImageLightbox",
    render: () => null,
  },
}));

vi.mock("reka-ui", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  const passthrough = (_props: Record<string, unknown>, { slots }: SetupContext) =>
    slots.default?.();
  return {
    ...actual,
    DropdownMenuContent: passthrough,
    DropdownMenuItem: passthrough,
    DropdownMenuPortal: passthrough,
    DropdownMenuRoot: passthrough,
    DropdownMenuTrigger: passthrough,
  };
});

import MessageTimeline from "@/domains/room/MessageTimeline.vue";
import { clearRenderMessageCache, renderMessage } from "@/domains/room/messageMarkdown";

class FakeUtterance {
  lang = "";
  onend: (() => void) | null = null;
  onerror: (() => void) | null = null;
  constructor(readonly text: string) {}
}

function makeMember(id: string, kind: "human" | "agent", name: string): Member {
  return {
    id,
    kind,
    sessionId: kind === "agent" ? `sess-${id}` : null,
    groupId: null,
    name,
    initials: name.slice(0, 2),
    presence: "available",
    activity: "",
    activitySource: kind === "agent" ? "codex" : "human",
    observedAt: null,
    deletedAt: null,
  };
}

function makeMessage(id: string, seq: number, senderId: string, content: string): RoomMessage {
  return {
    id,
    publicationId: `pub-${id}`,
    seq,
    senderId,
    senderName: senderId,
    content,
    mentionedMemberIds: [],
    recipientIds: [],
    replyToMessageId: null,
    createdAt: "2026-12-16T08:00:00Z",
    deliveries: [],
  };
}

function stubWebSpeech() {
  const spoken: FakeUtterance[] = [];
  const speak = vi.fn((utterance: FakeUtterance) => {
    spoken.push(utterance);
  });
  const cancel = vi.fn();
  vi.stubGlobal("SpeechSynthesisUtterance", FakeUtterance);
  vi.stubGlobal("window", {
    speechSynthesis: { speak, cancel },
  });
  return { spoken, speak, cancel };
}

function extractArticle(html: string, messageId: string): string {
  const pattern = new RegExp(`<article[^>]*data-message-id="${messageId}"[\\s\\S]*?</article>`);
  const match = html.match(pattern);
  if (!match) {
    throw new Error(`Article for ${messageId} not found in rendered HTML`);
  }
  return match[0];
}

describe("MessageTimeline speech action", () => {
  const members: Member[] = [
    makeMember("m-user", "human", "用户"),
    makeMember("m-agent", "agent", "助手"),
  ];
  const messages: RoomMessage[] = [
    makeMessage("msg-1", 1, "m-user", "第一条消息内容"),
    makeMessage("msg-2", 2, "m-agent", "Second message content"),
  ];

  async function renderTimeline(readonly = false): Promise<string> {
    const app = createSSRApp({
      render: () =>
        h(MessageTimeline, {
          readonly,
          messages,
          members,
          sessions: [],
          loading: false,
          unavailable: false,
          hasMore: false,
          hasNewer: false,
          loadingOlder: false,
        }),
    });
    app.use(createPinia());
    app.use(createAppI18n("zh-CN"));
    return renderToString(app);
  }

  beforeEach(() => {
    setActivePinia(createPinia());
    resetSpeechPlaybackForTest();
  });

  afterEach(() => {
    resetSpeechPlaybackForTest();
    vi.unstubAllGlobals();
    vi.clearAllMocks();
  });

  it("hides the speech button when the runtime environment does not support speech playback", async () => {
    const html = await renderTimeline();
    expect(html).not.toContain("message-speak");
  });

  it("shows the speech button when speechSynthesis is available even with autoRead disabled and in readonly archived channels", async () => {
    stubWebSpeech();
    resetSpeechPlaybackForTest();
    expect(useSpeechPlayback().autoReadEnabled.value).toBe(false);

    const html = await renderTimeline(true);
    expect(html).toContain("message-speak");
    expect(html).toContain('data-icon="volume"');
    expect(html).not.toContain("message-reply");
  });

  it("shows the speech button when Android native TTS bridge is available", async () => {
    vi.stubGlobal("window", {
      __confluaAndroidShell: {
        getShellInfo: () => JSON.stringify({ platform: "android" }),
        speakText: vi.fn(() => true),
        stopSpeaking: vi.fn(),
      },
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    });
    resetSpeechPlaybackForTest();

    const html = await renderTimeline();
    expect(html).toContain("message-speak");
    expect(html).toContain('data-icon="volume"');
  });

  it("highlights the active bubble and switches icon to stop while speaking, interrupts on repeat toggle, and switches across messages", async () => {
    const { spoken, speak, cancel } = stubWebSpeech();
    resetSpeechPlaybackForTest();
    const speech = useSpeechPlayback();

    // Initial idle state: both messages show volume icon without speaking highlight
    const idleHtml = await renderTimeline();
    const idleFirst = extractArticle(idleHtml, "msg-1");
    const idleSecond = extractArticle(idleHtml, "msg-2");
    expect(idleFirst).not.toContain("is-speaking");
    expect(idleFirst).not.toContain("is-active");
    expect(idleFirst).toContain('aria-pressed="false"');
    expect(idleFirst).toContain('data-icon="volume"');
    expect(idleSecond).toContain('data-icon="volume"');

    // Start speaking msg-1 -> bubble has is-speaking, button has is-active and stop icon
    expect(speech.toggleMessageSpeech(messages[0]!.id, messages[0]!.content, "zh-CN")).toBe(true);
    expect(speak).toHaveBeenCalledTimes(1);
    expect(spoken[0]?.text).toBe("第一条消息内容");

    const speakingFirstHtml = await renderTimeline();
    const activeFirst = extractArticle(speakingFirstHtml, "msg-1");
    const inactiveSecond = extractArticle(speakingFirstHtml, "msg-2");
    expect(activeFirst).toContain("is-speaking");
    expect(activeFirst).toContain("is-active");
    expect(activeFirst).toContain('aria-pressed="true"');
    expect(activeFirst).toContain('title="停止朗读"');
    expect(activeFirst).toContain('data-icon="stop"');
    expect(inactiveSecond).not.toContain("is-speaking");
    expect(inactiveSecond).toContain('aria-pressed="false"');
    expect(inactiveSecond).toContain('data-icon="volume"');

    // Toggle msg-1 again -> interrupts and stops speaking
    expect(speech.toggleMessageSpeech(messages[0]!.id, messages[0]!.content, "zh-CN")).toBe(false);
    expect(cancel).toHaveBeenCalled();
    expect(speech.speakingMessageId.value).toBeNull();

    const stoppedHtml = await renderTimeline();
    const stoppedFirst = extractArticle(stoppedHtml, "msg-1");
    expect(stoppedFirst).not.toContain("is-speaking");
    expect(stoppedFirst).not.toContain("is-active");
    expect(stoppedFirst).toContain('aria-pressed="false"');
    expect(stoppedFirst).toContain('data-icon="volume"');

    // Start msg-1, then toggle msg-2 -> interrupts msg-1 and switches highlight/icon to msg-2
    expect(speech.toggleMessageSpeech(messages[0]!.id, messages[0]!.content, "zh-CN")).toBe(true);
    cancel.mockClear();
    expect(speech.toggleMessageSpeech(messages[1]!.id, messages[1]!.content, "zh-CN")).toBe(true);
    expect(cancel).toHaveBeenCalled();
    expect(speech.speakingMessageId.value).toBe("msg-2");
    expect(spoken.at(-1)?.text).toBe("Second message content");

    const switchedHtml = await renderTimeline();
    const prevFirst = extractArticle(switchedHtml, "msg-1");
    const activeSecond = extractArticle(switchedHtml, "msg-2");
    expect(prevFirst).not.toContain("is-speaking");
    expect(prevFirst).toContain('data-icon="volume"');
    expect(activeSecond).toContain("is-speaking");
    expect(activeSecond).toContain("is-active");
    expect(activeSecond).toContain('aria-pressed="true"');
    expect(activeSecond).toContain('data-icon="stop"');
  });
});

interface MockNode {
  tag: string;
  parent: MockNode | null;
  children: MockNode[];
  scrollTop: number;
  scrollHeight: number;
  clientHeight: number;
}

function createInteractiveRenderer() {
  return createRenderer<MockNode, MockNode>({
    patchProp: () => undefined,
    insert(child, parent, anchor) {
      child.parent = parent;
      if (anchor) {
        const index = parent.children.indexOf(anchor);
        if (index !== -1) {
          parent.children.splice(index, 0, child);
          return;
        }
      }
      parent.children.push(child);
    },
    remove(child) {
      const parent = child.parent;
      if (parent) {
        const index = parent.children.indexOf(child);
        if (index !== -1) {
          parent.children.splice(index, 1);
        }
        child.parent = null;
      }
    },
    createElement: (tag): MockNode => ({
      tag,
      parent: null,
      children: [],
      scrollTop: 0,
      scrollHeight: 1000,
      clientHeight: 400,
    }),
    createText: (): MockNode => ({
      tag: "#text",
      parent: null,
      children: [],
      scrollTop: 0,
      scrollHeight: 0,
      clientHeight: 0,
    }),
    createComment: (): MockNode => ({
      tag: "#comment",
      parent: null,
      children: [],
      scrollTop: 0,
      scrollHeight: 0,
      clientHeight: 0,
    }),
    setText: () => undefined,
    setElementText: () => undefined,
    parentNode: (node) => node.parent,
    nextSibling: (node) => {
      const parent = node.parent;
      if (!parent) {
        return null;
      }
      const index = parent.children.indexOf(node);
      return index >= 0 && index + 1 < parent.children.length ? parent.children[index + 1] : null;
    },
  });
}

function mountMessageTimeline(
  renderer: ReturnType<typeof createInteractiveRenderer>,
  container: MockNode,
  renderProps: () => Record<string, unknown>,
) {
  let setupState: Record<string, unknown> | undefined;
  const TimelineForMount = {
    ...MessageTimeline,
    ssrRender: undefined,
    render() {
      return h("div", { ref: "timeline" });
    },
  } as unknown as Component;

  const app = renderer.createApp({
    render: () =>
      h(TimelineForMount, {
        ...renderProps(),
        onVnodeMounted: (vnode: VNode) => {
          setupState = (vnode.component as unknown as { setupState?: Record<string, unknown> })
            ?.setupState;
        },
      }),
  });
  app.provide(ssrContextKey, { modules: new Set() });
  const pinia = createPinia();
  setActivePinia(pinia);
  app.use(pinia);
  app.use(createAppI18n("zh-CN"));
  app.mount(container);

  return {
    app,
    setupState: setupState!,
    timelineNode: setupState!.timeline as MockNode,
  };
}

describe("MessageTimeline reading & interactive enhancements", () => {
  const members: Member[] = [
    makeMember("m-user", "human", "用户"),
    makeMember("m-agent", "agent", "助手"),
  ];

  beforeEach(() => {
    setActivePinia(createPinia());
    copyTextMock.mockReset();
    copyTextMock.mockResolvedValue(undefined);
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it("renders code block copy header, jump target highlight, more menu without standalone copy-link, and long-message collapse", async () => {
    const longContent = Array.from({ length: 25 }, (_, i) => `Line ${i + 1}`).join("\n");
    const messages: RoomMessage[] = [
      makeMessage("msg-code", 1, "m-agent", "```ts\nconst x = 1;\n```"),
      makeMessage("msg-long", 2, "m-user", longContent),
      makeMessage("msg-target", 3, "m-agent", longContent),
    ];

    const app = createSSRApp({
      render: () =>
        h(MessageTimeline, {
          channelKey: "room-1:ch-1",
          jumpTargetMessageId: "msg-target",
          messages,
          members,
          sessions: [],
          loading: false,
          unavailable: false,
          hasMore: false,
          hasNewer: true,
          loadingOlder: false,
        }),
    });
    app.use(createPinia());
    app.use(createAppI18n("zh-CN"));
    const html = await renderToString(app);

    expect(html).toContain('class="message-timeline-shell"');
    expect(html).toContain('data-code-copy="true"');
    expect(html).toContain('aria-label="复制代码块"');
    expect(html).toContain("复制</span>");
    expect(html).not.toContain("message-copy-link");
    expect(html).toContain("message-more");

    const codeArticle = extractArticle(html, "msg-code");
    expect(codeArticle).not.toContain("message-collapse-action");
    expect(codeArticle).not.toContain("message-collapse-actions");
    expect(codeArticle).not.toContain("message-collapse-toggle");

    const longArticle = extractArticle(html, "msg-long");
    expect(longArticle).not.toContain("is-collapsed");
    expect(longArticle).toContain("message-content-shell");
    expect(longArticle).not.toContain("message-collapse-action");
    expect(longArticle).not.toContain('data-icon="chevrons-down-up"');
    expect(longArticle).not.toContain("message-collapse-actions");
    expect(longArticle).toContain('class="message-collapse-toggle"');
    expect(longArticle).toContain('aria-expanded="true"');
    expect(longArticle).toContain("收起消息");
    expect(longArticle).not.toContain("25 行");
    expect(longArticle).not.toContain("is-jump-target");

    const targetArticle = extractArticle(html, "msg-target");
    expect(targetArticle).toContain("is-jump-target");
    expect(targetArticle).not.toContain("is-collapsed");
    expect(targetArticle).not.toContain("message-collapse-action");
    expect(targetArticle).toContain('class="message-collapse-toggle"');
    expect(targetArticle).toContain('aria-expanded="true"');
    expect(targetArticle).toContain("收起消息");

    expect(html).toContain("timeline-scroll-bottom-btn");
    expect(html).toContain("has-new");
    expect(html).toContain("回到底部 · 有新消息");
  });

  it("hides received delivery summary in timeline, shows active/error statuses, and keeps copy-link inside the more menu", async () => {
    stubWebSpeech();
    resetSpeechPlaybackForTest();

    function makeDelivery(
      id: string,
      status: RoomMessage["deliveries"][number]["status"],
    ): RoomMessage["deliveries"][number] {
      return {
        id,
        targetMemberId: "m-agent",
        targetSessionId: "sess-m-agent",
        clientMessageId: `cm-${id}`,
        status,
        submissionMethod: status === "queued" ? "queue" : "prompt",
        steeredTurnId: null,
        updatedAt: "2026-12-16T08:00:00Z",
        deletedAt: null,
        queuedAt: null,
        receivedAt: status === "received" ? "2026-12-16T08:00:01Z" : null,
        receivedItemId: status === "received" ? "item-1" : null,
        receivedTurnId: status === "received" ? "turn-1" : null,
        activationAttemptedAt: null,
        note: null,
        queuedSubmissionId: null,
        receipt: null,
        error: status === "rejected" || status === "unknown" ? "err" : null,
      };
    }

    const messages: RoomMessage[] = [
      {
        ...makeMessage("msg-received", 1, "m-user", "Body 1"),
        deliveries: [makeDelivery("d1", "received")],
      },
      {
        ...makeMessage("msg-sending", 2, "m-user", "Body 2"),
        deliveries: [makeDelivery("d2", "pending")],
      },
      {
        ...makeMessage("msg-receiving", 3, "m-user", "Body 3"),
        deliveries: [makeDelivery("d3", "queued")],
      },
      {
        ...makeMessage("msg-failed", 4, "m-user", "Body 4"),
        deliveries: [makeDelivery("d4", "rejected")],
      },
      {
        ...makeMessage("msg-unknown", 5, "m-user", "Body 5"),
        deliveries: [makeDelivery("d5", "unknown")],
      },
    ];

    const app = createSSRApp({
      render: () =>
        h(MessageTimeline, {
          messages,
          members,
          sessions: [],
          loading: false,
          unavailable: false,
          hasMore: false,
          hasNewer: false,
          loadingOlder: false,
        }),
    });
    app.use(createPinia());
    app.use(createAppI18n("zh-CN"));
    const html = await renderToString(app);

    const receivedArticle = extractArticle(html, "msg-received");
    expect(receivedArticle).not.toContain("message-delivery-summary");
    expect(receivedArticle).not.toContain("已接收");

    const sendingArticle = extractArticle(html, "msg-sending");
    expect(sendingArticle).toContain('data-tone="info"');
    expect(sendingArticle).toContain("发送中");

    const receivingArticle = extractArticle(html, "msg-receiving");
    expect(receivingArticle).toContain('data-tone="info"');
    expect(receivingArticle).toContain("接收中");

    const failedArticle = extractArticle(html, "msg-failed");
    expect(failedArticle).toContain('data-tone="error"');
    expect(failedArticle).toContain("发送失败");

    const unknownArticle = extractArticle(html, "msg-unknown");
    expect(unknownArticle).toContain('data-tone="warning"');
    expect(unknownArticle).toContain("发送待确认");

    // Verify action button order: copy -> reply -> speak -> more (copy-link lives inside more)
    const copyIndex = receivedArticle.indexOf("message-copy ");
    const replyIndex = receivedArticle.indexOf("message-reply ");
    const speakIndex = receivedArticle.indexOf("message-speak ");
    const moreIndex = receivedArticle.indexOf("message-more ");
    expect(copyIndex).toBeGreaterThan(-1);
    expect(replyIndex).toBeGreaterThan(copyIndex);
    expect(receivedArticle).not.toContain("message-copy-link");
    expect(speakIndex).toBeGreaterThan(replyIndex);
    expect(moreIndex).toBeGreaterThan(speakIndex);
  });

  it("handles delegated code-block copy click, 1.8s copied state reset, and timer cleanup on unmount", async () => {
    vi.useFakeTimers();

    class FakeElement {}
    vi.stubGlobal("Element", FakeElement);
    vi.stubGlobal("HTMLImageElement", class FakeImage extends FakeElement {});

    const labelEl = { textContent: "复制" };
    const codeEl = { textContent: "const answer = 42;" };
    const codeBlockEl = {
      querySelector: (selector: string) => (selector === "pre code" ? codeEl : null),
    };
    const copyButtonEl = Object.assign(new FakeElement(), {
      dataset: {} as Record<string, string>,
      closest(selector: string) {
        if (selector === "button[data-code-copy]") {
          return this;
        }
        if (selector === ".message-code-block") {
          return codeBlockEl;
        }
        return null;
      },
      querySelector(selector: string) {
        return selector === ".message-code-copy-label" ? labelEl : null;
      },
    });

    const onSelect = vi.fn();
    const renderer = createInteractiveRenderer();
    const container: MockNode = {
      tag: "root",
      parent: null,
      children: [],
      scrollTop: 0,
      scrollHeight: 0,
      clientHeight: 0,
    };
    const { app, setupState } = mountMessageTimeline(renderer, container, () => ({
      messages: [makeMessage("msg-1", 1, "m-agent", "```ts\nconst answer = 42;\n```")],
      members,
      sessions: [],
      loading: false,
      unavailable: false,
      hasMore: false,
      hasNewer: false,
      loadingOlder: false,
      onSelect,
    }));

    const stopPropagation = vi.fn();
    const onMessageContentClick = setupState.onMessageContentClick as (event: unknown) => void;
    onMessageContentClick({
      target: copyButtonEl,
      stopPropagation,
    });
    await Promise.resolve();

    expect(stopPropagation).toHaveBeenCalledTimes(1);
    expect(onSelect).not.toHaveBeenCalled();
    expect(copyTextMock).toHaveBeenCalledWith("const answer = 42;");
    expect(copyButtonEl.dataset.copied).toBe("true");
    expect(labelEl.textContent).toBe("已复制");
    expect(useToastsStore().items.at(-1)?.message).toEqual({ key: "notice.copied" });

    vi.advanceTimersByTime(1800);
    expect(copyButtonEl.dataset.copied).toBeUndefined();
    expect(labelEl.textContent).toBe("复制");

    // Re-trigger then unmount to verify timer cleanup does not mutate after unmount
    onMessageContentClick({
      target: copyButtonEl,
      stopPropagation,
    });
    await Promise.resolve();
    expect(copyButtonEl.dataset.copied).toBe("true");
    app.unmount();
    vi.runAllTimers();
    expect(copyButtonEl.dataset.copied).toBe("true");
  });

  it("keeps long messages expanded by default, supports manual collapse, resets on channelKey change, and tracks scroll-bottom unread count", async () => {
    const longContent = Array.from({ length: 24 }, (_, i) => `Line ${i + 1}`).join("\n");
    const channelKey = ref("room-1:ch-1");
    const jumpTargetMessageId = ref<string | undefined>(undefined);
    const highlightKeyword = ref<string | undefined>(undefined);
    const hasNewer = ref(false);
    const messages = ref<RoomMessage[]>([makeMessage("msg-long", 1, "m-agent", longContent)]);
    const onLatest = vi.fn();

    const renderer = createInteractiveRenderer();
    const container: MockNode = {
      tag: "root",
      parent: null,
      children: [],
      scrollTop: 0,
      scrollHeight: 0,
      clientHeight: 0,
    };
    const { setupState, timelineNode } = mountMessageTimeline(renderer, container, () => ({
      channelKey: channelKey.value,
      jumpTargetMessageId: jumpTargetMessageId.value,
      highlightKeyword: highlightKeyword.value,
      messages: messages.value,
      members,
      sessions: [],
      loading: false,
      unavailable: false,
      hasMore: false,
      hasNewer: hasNewer.value,
      loadingOlder: false,
      onLatest,
    }));

    const getRow = () =>
      (
        setupState.rows as Array<{
          isCollapsed: boolean;
          showCollapseToggle: boolean;
        }>
      )[0]!;
    expect(getRow().isCollapsed).toBe(false);
    expect(getRow().showCollapseToggle).toBe(true);

    // User collapses the long message manually
    (setupState.toggleMessageCollapsed as (id: string) => void)("msg-long");
    await nextTick();
    expect(getRow().isCollapsed).toBe(true);
    expect(getRow().showCollapseToggle).toBe(true);

    // Searching automatically expands and hides collapse toggle; clearing restores manual collapse
    highlightKeyword.value = "Line 2";
    await nextTick();
    expect(getRow().isCollapsed).toBe(false);
    expect(getRow().showCollapseToggle).toBe(false);
    highlightKeyword.value = undefined;
    await nextTick();
    expect(getRow().isCollapsed).toBe(true);
    expect(getRow().showCollapseToggle).toBe(true);

    // Jumping to a manually collapsed long message expands it and keeps it expanded
    jumpTargetMessageId.value = "msg-long";
    await nextTick();
    expect(getRow().isCollapsed).toBe(false);
    jumpTargetMessageId.value = undefined;
    await nextTick();
    expect(getRow().isCollapsed).toBe(false);

    // Collapse again, then verify switching channelKey clears collapsedIds
    (setupState.toggleMessageCollapsed as (id: string) => void)("msg-long");
    await nextTick();
    expect(getRow().isCollapsed).toBe(true);

    // Simulate user scrolling away > 120px from bottom
    timelineNode.scrollHeight = 1000;
    timelineNode.clientHeight = 400;
    timelineNode.scrollTop = 200; // 400px from bottom
    (setupState.sticky as { syncPinned: () => void }).syncPinned();
    await nextTick();

    expect(setupState.showScrollToBottom).toBe(true);
    expect(setupState.scrollToBottomLabel).toBe("回到底部");

    // New message arrives while scrolled away -> shows unread count
    messages.value = [...messages.value, makeMessage("msg-2", 2, "m-user", "New message")];
    await nextTick();
    expect(setupState.unreadCount).toBe(1);
    expect(setupState.scrollToBottomLabel).toBe("1 条新消息");

    // Clicking button when !hasNewer scrolls to bottom and clears unreadCount
    (setupState.handleScrollToBottomClick as () => void)();
    await nextTick();
    expect(timelineNode.scrollTop).toBe(1000);
    expect(setupState.unreadCount).toBe(0);
    expect(setupState.showScrollToBottom).toBe(false);

    // When hasNewer is true, clicking button emits latest
    hasNewer.value = true;
    await nextTick();
    expect(setupState.showScrollToBottom).toBe(true);
    expect(setupState.scrollToBottomLabel).toBe("回到底部 · 有新消息");
    (setupState.handleScrollToBottomClick as () => void)();
    expect(onLatest).toHaveBeenCalledTimes(1);

    // Simulate scrolled away + open lightbox before switching channelKey.
    hasNewer.value = false;
    timelineNode.scrollTop = 200;
    (setupState.sticky as { syncPinned: () => void }).syncPinned();
    setupState.lightboxOpen = true;
    await nextTick();
    expect(setupState.showScrollToBottom).toBe(true);
    expect(setupState.lightboxOpen).toBe(true);

    // Switching channelKey resets collapsedIds, sticky pinned/distance, lightboxOpen, and unreadCount.
    channelKey.value = "room-1:ch-2";
    messages.value = [makeMessage("msg-long", 1, "m-agent", longContent)];
    await nextTick();
    expect(getRow().isCollapsed).toBe(false);
    expect(setupState.unreadCount).toBe(0);
    expect(setupState.showScrollToBottom).toBe(false);
    expect((setupState.sticky as { isPinned: () => boolean }).isPinned()).toBe(true);
    expect(setupState.lightboxOpen).toBe(false);

    // Arriving messages in the newly opened pinned channel must not falsely accumulate unreadCount.
    messages.value = [...messages.value, makeMessage("msg-next", 2, "m-user", "Follow-up")];
    await nextTick();
    expect(setupState.unreadCount).toBe(0);
  });

  it("keeps timeline pinned to bottom when an image load event expands content height", async () => {
    class FakeElement {}
    class FakeImage extends FakeElement {}
    vi.stubGlobal("Element", FakeElement);
    vi.stubGlobal("HTMLImageElement", FakeImage);

    const renderer = createInteractiveRenderer();
    const container: MockNode = {
      tag: "root",
      parent: null,
      children: [],
      scrollTop: 0,
      scrollHeight: 0,
      clientHeight: 0,
    };
    const { app, setupState, timelineNode } = mountMessageTimeline(renderer, container, () => ({
      channelKey: "room-1:ch-img",
      messages: [makeMessage("msg-img", 1, "m-agent", "![chart](https://example.com/a.png)")],
      members,
      sessions: [],
      loading: false,
      unavailable: false,
      hasMore: false,
      hasNewer: false,
      loadingOlder: false,
    }));

    // Start pinned at the bottom before the image decodes
    timelineNode.scrollHeight = 1000;
    timelineNode.clientHeight = 400;
    timelineNode.scrollTop = 600;
    (setupState.sticky as { markPinned: (value: boolean) => void }).markPinned(true);

    // Image finishes loading and grows scrollHeight by 220px
    timelineNode.scrollHeight = 1220;
    (setupState.onImageLoad as (event: unknown) => void)({ target: new FakeImage() });
    await nextTick();

    expect(timelineNode.scrollTop).toBe(1220);
    expect((setupState.sticky as { isPinned: () => boolean }).isPinned()).toBe(true);
    expect(setupState.showScrollToBottom).toBe(false);

    // Non-image load events are ignored
    timelineNode.scrollHeight = 1400;
    (setupState.onImageLoad as (event: unknown) => void)({ target: new FakeElement() });
    expect(timelineNode.scrollTop).toBe(1220);

    // When scrolled up away from bottom, image load does not yank user back to bottom
    timelineNode.scrollTop = 200;
    (setupState.sticky as { syncPinned: () => void }).syncPinned();
    await nextTick();
    expect(setupState.showScrollToBottom).toBe(true);

    timelineNode.scrollHeight = 1600;
    (setupState.onImageLoad as (event: unknown) => void)({ target: new FakeImage() });
    await nextTick();
    expect(timelineNode.scrollTop).toBe(200);
    expect((setupState.sticky as { isPinned: () => boolean }).isPinned()).toBe(false);

    app.unmount();
  });

  it("renders optimistic messages with sending state, hides message actions, and does not count them as unread", async () => {
    const confirmedMsg = makeMessage("msg-1", 1, "m-agent", "Confirmed message");
    const optimisticMsg: RoomMessage = {
      ...makeMessage("optimistic:pub-sending", 2, "m-user", "Sending right now"),
      publicationId: "pub-sending",
    };

    const app = createSSRApp({
      render: () =>
        h(MessageTimeline, {
          messages: [confirmedMsg, optimisticMsg],
          members,
          sessions: [],
          loading: false,
          unavailable: false,
          hasMore: false,
          hasNewer: false,
          loadingOlder: false,
        }),
    });
    app.use(createPinia());
    app.use(createAppI18n("zh-CN"));
    const html = await renderToString(app);

    const confirmedArticle = extractArticle(html, "msg-1");
    expect(confirmedArticle).not.toContain("is-optimistic");
    expect(confirmedArticle).toContain("message-actions");
    expect(confirmedArticle).toContain('tabindex="0"');

    const optimisticArticle = extractArticle(html, "optimistic:pub-sending");
    expect(optimisticArticle).toContain("is-optimistic");
    expect(optimisticArticle).toContain("message-sending-indicator");
    expect(optimisticArticle).toContain('data-icon="loader"');
    expect(optimisticArticle).toContain("发送中");
    expect(optimisticArticle).not.toContain("message-actions");
    expect(optimisticArticle).not.toContain('tabindex="0"');

    // Interactive check: appending an optimistic message while scrolled away must not increment unreadCount
    const messagesRef = ref<RoomMessage[]>([confirmedMsg]);
    const renderer = createInteractiveRenderer();
    const container: MockNode = {
      tag: "root",
      parent: null,
      children: [],
      scrollTop: 0,
      scrollHeight: 0,
      clientHeight: 0,
    };
    const mounted = mountMessageTimeline(renderer, container, () => ({
      channelKey: "room-1:ch-opt",
      messages: messagesRef.value,
      members,
      sessions: [],
      loading: false,
      unavailable: false,
      hasMore: false,
      hasNewer: false,
      loadingOlder: false,
    }));
    mounted.timelineNode.scrollHeight = 1000;
    mounted.timelineNode.clientHeight = 400;
    mounted.timelineNode.scrollTop = 200;
    (mounted.setupState.sticky as { syncPinned: () => void }).syncPinned();
    await nextTick();

    messagesRef.value = [confirmedMsg, optimisticMsg];
    await nextTick();
    expect(mounted.setupState.unreadCount).toBe(0);
    mounted.app.unmount();
  });

  it("reuses LRU-cached renderMessage results when inputs are unchanged and invalidates on option changes", () => {
    clearRenderMessageCache();
    const content = "Hello **world**\n```ts\nconst x = 1;\n```";
    const first = renderMessage(content, [], {
      copyCodeLabel: "复制",
      highlightKeyword: "world",
    });
    const second = renderMessage(content, [], {
      copyCodeLabel: "复制",
      highlightKeyword: "world",
    });
    expect(second).toBe(first);

    const changedHighlight = renderMessage(content, [], {
      copyCodeLabel: "复制",
      highlightKeyword: "Hello",
    });
    expect(changedHighlight).not.toBe(first);
    expect(changedHighlight.html).toContain('<mark class="search-highlight">Hello</mark>');
  });

  it("isolates single-row collapse/selection updates without recomputing baseRows markdown", async () => {
    const longContent = Array.from({ length: 24 }, (_, i) => `Row line ${i + 1}`).join("\n");
    const messagesRef = ref<RoomMessage[]>([
      makeMessage("msg-a", 1, "m-agent", longContent),
      makeMessage("msg-b", 2, "m-user", "Short sibling"),
    ]);
    const selectedId = ref<string | undefined>(undefined);
    const stableSessions: never[] = [];

    const renderer = createInteractiveRenderer();
    const container: MockNode = {
      tag: "root",
      parent: null,
      children: [],
      scrollTop: 0,
      scrollHeight: 0,
      clientHeight: 0,
    };
    const mounted = mountMessageTimeline(renderer, container, () => ({
      channelKey: "room-1:ch-memo",
      messages: messagesRef.value,
      selectedMessageId: selectedId.value,
      members,
      sessions: stableSessions,
      loading: false,
      unavailable: false,
      hasMore: false,
      hasNewer: false,
      loadingOlder: false,
    }));

    const initialBaseRows = mounted.setupState.baseRows;
    // Toggling collapse or selection does not recompute baseRows (markdown/recipients/dates stay cached)
    (mounted.setupState.toggleMessageCollapsed as (id: string) => void)("msg-a");
    selectedId.value = "msg-b";
    await nextTick();

    expect(mounted.setupState.baseRows).toBe(initialBaseRows);
    const updatedRows = mounted.setupState.rows as Array<{
      message: RoomMessage;
      isCollapsed: boolean;
      isSelected: boolean;
    }>;
    expect(updatedRows[0]!.isCollapsed).toBe(true);
    expect(updatedRows[0]!.isSelected).toBe(false);
    expect(updatedRows[1]!.isCollapsed).toBe(false);
    expect(updatedRows[1]!.isSelected).toBe(true);

    mounted.app.unmount();
  });

  it("re-renders memoized plain message rows when locale switches between zh-CN and en", async () => {
    // Verify withMemo invalidation and real MessageTimeline/MessageRow localized rendering on zh-CN <-> en switch.
    const firstMsg = makeMessage("msg-1", 1, "m-user", "First message of day");
    const plainQueuedMsg: RoomMessage = {
      ...makeMessage("msg-2", 2, "m-user", "Plain sibling without date divider or code"),
      deliveries: [
        {
          id: "del-1",
          targetMemberId: "m-agent",
          targetSessionId: "sess-m-agent",
          clientMessageId: "cm-del-1",
          status: "queued",
          submissionMethod: "queue",
          steeredTurnId: null,
          updatedAt: "2026-12-16T08:00:00Z",
          deletedAt: null,
          queuedAt: null,
          receivedAt: null,
          receivedItemId: null,
          receivedTurnId: null,
          activationAttemptedAt: null,
          note: null,
          queuedSubmissionId: null,
          receipt: null,
          error: null,
        },
      ],
    };

    const i18n = createAppI18n("zh-CN");
    const renderer = createInteractiveRenderer();
    const container: MockNode = {
      tag: "root",
      parent: null,
      children: [],
      scrollTop: 0,
      scrollHeight: 0,
      clientHeight: 0,
    };

    let renderCount = 0;
    let lastRenderedLabels = "";
    const memoCache: unknown[] = [];
    const TimelineMemoProbe = {
      ...MessageTimeline,
      ssrRender: undefined,
      render(
        _ctx: unknown,
        _cache: unknown,
        $props: { readonly?: boolean; busy?: boolean },
        $setup: {
          rows: Array<{
            message: RoomMessage;
            isOptimistic: boolean;
            authorName: string;
            status?: { stage: string; tone: string };
            showDateDivider: boolean;
            showMinuteDivider: boolean;
            dateLabel: string;
            minuteLabel: string;
            isSelected: boolean;
            isSpeaking: boolean;
            isMenuOpen: boolean;
            isCollapsed: boolean;
            showCollapseToggle: boolean;
            isJumpTarget: boolean;
            renderedContent: string;
            referenceLabel: string;
          }>;
          locale: string;
          speechSupported: boolean;
          t: (key: string) => string;
        },
      ) {
        const row = $setup.rows[1]!;
        return withMemo(
          [
            row.message,
            row.isOptimistic,
            row.authorName,
            row.status?.stage,
            row.status?.tone,
            row.showDateDivider,
            row.showMinuteDivider,
            row.dateLabel,
            row.minuteLabel,
            row.isSelected,
            row.isSpeaking,
            row.isMenuOpen,
            row.isCollapsed,
            row.showCollapseToggle,
            row.isJumpTarget,
            row.renderedContent,
            row.referenceLabel,
            $setup.locale,
            $setup.speechSupported,
            $props.readonly,
            $props.busy,
          ],
          () => {
            renderCount += 1;
            lastRenderedLabels = `${$setup.t("timeline.copy")}|${$setup.t("delivery.receiving")}`;
            return h("div", lastRenderedLabels);
          },
          memoCache,
          0,
        );
      },
    } as unknown as Component;

    const app = renderer.createApp({
      render: () =>
        h(TimelineMemoProbe, {
          channelKey: "room-1:ch-locale",
          messages: [firstMsg, plainQueuedMsg],
          members,
          sessions: [],
          loading: false,
          unavailable: false,
          hasMore: false,
          hasNewer: false,
          loadingOlder: false,
        }),
    });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(createPinia());
    app.use(i18n);
    app.mount(container);
    await nextTick();

    expect(renderCount).toBe(1);
    expect(lastRenderedLabels).toBe("复制正文|接收中");

    i18n.global.locale.value = "en";
    await nextTick();

    expect(renderCount).toBe(2);
    expect(lastRenderedLabels).toBe("Copy message|Receiving");

    // Also confirm real SSR output of msg-2 reflects English labels cleanly.
    const enHtml = await renderToString(
      (() => {
        const ssrApp = createSSRApp({
          render: () =>
            h(MessageTimeline, {
              channelKey: "room-1:ch-locale",
              messages: [firstMsg, plainQueuedMsg],
              members,
              sessions: [],
              loading: false,
              unavailable: false,
              hasMore: false,
              hasNewer: false,
              loadingOlder: false,
            }),
        });
        ssrApp.use(createPinia());
        ssrApp.use(createAppI18n("en"));
        return ssrApp;
      })(),
    );
    const msg2Article = extractArticle(enHtml, "msg-2");
    expect(msg2Article).toContain("Copy message");
    expect(msg2Article).toContain("Receiving");
    expect(msg2Article).not.toContain("接收中");

    app.unmount();
  });

  it("omits source channel markup for same-channel messages and renders restrained provenance with fallback name for cross-channel messages", async () => {
    const defaultChannel: Channel = {
      id: "ch-main",
      roomId: "room-1",
      name: "general",
      description: "",
      workingPath: "/tmp/ws",
      isDefault: true,
      status: "active",
      workspaceKind: "existing",
      branch: null,
      baseCommit: null,
      createdAt: "2027-01-01T00:00:00Z",
      archivedAt: null,
    };
    const currentChannel: Channel = {
      ...defaultChannel,
      id: "ch-wt",
      name: "wt-feature",
      isDefault: false,
      workspaceKind: "worktree",
      branch: "conflua/wt-feature",
    };

    const sameMsg = makeMessage("msg-same", 1, "m-agent", "Same channel");
    const explicitSameMsg: RoomMessage = {
      ...makeMessage("msg-same-explicit", 2, "m-agent", "Explicit same channel"),
      senderChannelId: "ch-wt",
      senderChannelName: "wt-feature",
    };
    const crossLiveMsg: RoomMessage = {
      ...makeMessage("msg-cross-live", 3, "m-cross-1", "Cross live"),
      senderName: "产品",
      senderChannelId: "ch-main",
      senderChannelName: "general",
    };
    const crossGoneMsg: RoomMessage = {
      ...makeMessage("msg-cross-gone", 4, "m-cross-2", "Cross archived"),
      senderName: "旧主责",
      senderChannelId: "ch-deleted",
      senderChannelName: "old-worktree",
      replyToMessageId: "msg-cross-live",
    };

    const app = createSSRApp({
      render: () =>
        h(MessageTimeline, {
          channelId: "ch-wt",
          channels: [defaultChannel, currentChannel],
          messages: [sameMsg, explicitSameMsg, crossLiveMsg, crossGoneMsg],
          members,
          sessions: [],
          loading: false,
          unavailable: false,
          hasMore: false,
          hasNewer: false,
          loadingOlder: false,
        }),
    });
    app.use(createPinia());
    app.use(createAppI18n("zh-CN"));
    const html = await renderToString(app);

    const sameArticle = extractArticle(html, "msg-same");
    expect(sameArticle).not.toContain("message-source-channel");

    const explicitSameArticle = extractArticle(html, "msg-same-explicit");
    expect(explicitSameArticle).not.toContain("message-source-channel");

    const crossLiveArticle = extractArticle(html, "msg-cross-live");
    expect(crossLiveArticle).toContain("产品");
    expect(crossLiveArticle).not.toContain('aria-label="m-cross-1的消息"');
    expect(crossLiveArticle).toContain("<button");
    expect(crossLiveArticle).toContain("message-source-channel is-link");
    expect(crossLiveArticle).toContain("来自 默认");

    const crossGoneArticle = extractArticle(html, "msg-cross-gone");
    expect(crossGoneArticle).toContain("旧主责");
    expect(crossGoneArticle).toContain(
      '<span class="message-source-channel">来自 old-worktree</span>',
    );
    expect(crossGoneArticle).not.toContain("message-source-channel is-link");
    expect(crossGoneArticle).toContain("#3 · 产品");

    // Verify live source-channel resolution (including rename reactivity and non-navigable fallback)
    // via the repo's SSR-stripped interactive mount helper.
    const channelsRef = ref<Channel[]>([defaultChannel, currentChannel]);
    const renderer = createInteractiveRenderer();
    const container: MockNode = {
      tag: "root",
      parent: null,
      children: [],
      scrollTop: 0,
      scrollHeight: 0,
      clientHeight: 0,
    };
    const { app: interactiveApp, setupState } = mountMessageTimeline(renderer, container, () => ({
      channelId: "ch-wt",
      channels: channelsRef.value,
      messages: [sameMsg, explicitSameMsg, crossLiveMsg, crossGoneMsg],
      members,
      sessions: [],
      loading: false,
      unavailable: false,
      hasMore: false,
      hasNewer: false,
      loadingOlder: false,
    }));
    const resolveSourceChannel = setupState.resolveSourceChannel as (
      message: RoomMessage,
    ) => { id: string; label: string; navigable: boolean } | undefined;
    expect(resolveSourceChannel(sameMsg)).toBeUndefined();
    expect(resolveSourceChannel(explicitSameMsg)).toBeUndefined();
    expect(resolveSourceChannel(crossLiveMsg)).toEqual({
      id: "ch-main",
      label: "默认",
      navigable: true,
    });
    expect(resolveSourceChannel(crossGoneMsg)).toEqual({
      id: "ch-deleted",
      label: "old-worktree",
      navigable: false,
    });

    // Non-default live channel uses latest name from room channels rather than stale snapshot.
    channelsRef.value = [
      { ...defaultChannel, isDefault: false, name: "renamed-main" },
      currentChannel,
    ];
    await nextTick();
    expect(resolveSourceChannel(crossLiveMsg)).toEqual({
      id: "ch-main",
      label: "renamed-main",
      navigable: true,
    });
    interactiveApp.unmount();
  });

  it("handles timeline contextmenu through single container delegation and restricts optimistic messages", async () => {
    vi.stubGlobal("window", {
      matchMedia: () => ({
        matches: false,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      }),
      getSelection: () => null,
    });
    resetContextMenuForTest();
    copyTextMock.mockReset();
    copyTextMock.mockResolvedValue(undefined);

    const ctxMembers = [makeMember("agent-1", "agent", "Agent")];
    const confirmedMsg = makeMessage("msg-confirmed", 1, "agent-1", "Confirmed body");
    const optimisticMsg: RoomMessage = {
      ...makeMessage("opt-1", 0, "agent-1", "Sending draft"),
      id: "optimistic:pub-opt-1",
      publicationId: "pub-opt-1",
    };

    const pinia = createPinia();
    setActivePinia(pinia);
    let setupState: Record<string, unknown> | undefined;
    const TimelineForMount = {
      ...MessageTimeline,
      ssrRender: undefined,
      render: () => h("div"),
    } as unknown as Component;
    type TestNode = { type: string; children: TestNode[]; parent: TestNode | null };
    const root: TestNode = { type: "root", children: [], parent: null };
    const { createApp } = createRenderer<TestNode, TestNode>({
      patchProp: () => undefined,
      insert: (child, parent) => {
        child.parent = parent;
        parent.children.push(child);
      },
      remove: () => undefined,
      createElement: (type) => ({ type, children: [], parent: null }),
      createText: () => ({ type: "#text", children: [], parent: null }),
      createComment: () => ({ type: "#comment", children: [], parent: null }),
      setText: () => undefined,
      setElementText: () => undefined,
      parentNode: (node) => node.parent,
      nextSibling: () => null,
    });

    const app = createApp({
      render: () =>
        h(TimelineForMount, {
          channelKey: "room-1:ch-ctx",
          messages: [confirmedMsg, optimisticMsg],
          members: ctxMembers,
          sessions: [],
          loading: false,
          unavailable: false,
          hasMore: false,
          hasNewer: false,
          loadingOlder: false,
          onVnodeMounted: (vnode: VNode) => {
            setupState = (vnode.component as unknown as { setupState?: Record<string, unknown> })
              ?.setupState;
          },
        }),
    });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(pinia);
    app.use(createAppI18n("zh-CN"));
    app.mount(root);

    const handleTimelineContextMenu = setupState?.handleTimelineContextMenu as (
      event: MouseEvent,
    ) => void;
    expect(handleTimelineContextMenu).toBeTypeOf("function");

    const makeArticleTarget = (messageId: string) => {
      const articleEl = {
        dataset: { messageId },
        getAttribute: (name: string) => (name === "data-message-id" ? messageId : null),
        classList: { add: vi.fn(), remove: vi.fn() },
        contains: () => false,
        closest: (selector: string) => (selector === "[data-message-id]" ? articleEl : null),
        focus: vi.fn(),
        getBoundingClientRect: () => ({
          left: 0,
          top: 0,
          right: 100,
          bottom: 50,
          width: 100,
          height: 50,
        }),
      };
      return articleEl;
    };

    // Confirmed message opens full message menu via delegated container handler
    handleTimelineContextMenu({
      target: makeArticleTarget("msg-confirmed"),
      clientX: 60,
      clientY: 80,
      preventDefault: vi.fn(),
      stopPropagation: vi.fn(),
    } as unknown as MouseEvent);
    expect(isContextMenuOpen()).toBe(true);
    expect(useContextMenu().state.items.map((item) => item.id ?? item.kind)).toContain(
      "delete-message",
    );
    expect(useContextMenu().state.items.map((item) => item.id ?? item.kind)).toContain(
      "export-message",
    );

    // Optimistic message hides reply, details, link, export, and delete
    resetContextMenuForTest();
    handleTimelineContextMenu({
      target: makeArticleTarget("optimistic:pub-opt-1"),
      clientX: 60,
      clientY: 80,
      preventDefault: vi.fn(),
      stopPropagation: vi.fn(),
    } as unknown as MouseEvent);
    expect(isContextMenuOpen()).toBe(true);
    expect(useContextMenu().state.items.map((item) => item.id)).toEqual(["copy"]);

    // Rejecting clipboard copy inside context menu shows error toast safely
    copyTextMock.mockRejectedValueOnce(new Error("clipboard denied"));
    const copyItem = useContextMenu().state.items[0]!;
    if (copyItem.kind !== "separator" && copyItem.kind !== "submenu") {
      await copyItem.onSelect();
    }
    expect(useToastsStore(pinia).items.at(-1)?.message.key).toBe("notice.copyFailed");

    app.unmount();
    resetContextMenuForTest();
  });
});
