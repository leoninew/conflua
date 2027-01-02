import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  createRenderer,
  createSSRApp,
  h,
  nextTick,
  ssrContextKey,
  type Component,
  type SetupContext,
} from "vue";
import { renderToString } from "vue/server-renderer";

import type * as directChatApiModule from "@/services/directChatApi";
import type * as roomApiModule from "@/services/roomApi";

const apiMocks = vi.hoisted(() => ({
  fetchDirectState: vi.fn(),
  sendDirectMessage: vi.fn(),
  updateDirectSelection: vi.fn(),
  interruptDirectTurn: vi.fn(),
  subscribeDirectStream: vi.fn(() => () => {}),
  fetchRoomMessages: vi.fn(),
  fetchRoomSkills: vi.fn(),
}));

vi.mock("reka-ui", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  const passthrough = (_props: Record<string, unknown>, { slots }: SetupContext) =>
    slots.default?.();
  return {
    ...actual,
    PopoverRoot: passthrough,
    PopoverTrigger: passthrough,
    PopoverPortal: passthrough,
    PopoverContent: (_props: Record<string, unknown>, { attrs, slots }: SetupContext) =>
      h("div", { role: "dialog", ...attrs }, slots.default?.()),
    TooltipProvider: passthrough,
    TooltipRoot: passthrough,
    TooltipTrigger: passthrough,
    TooltipPortal: passthrough,
    TooltipContent: () => null,
    TooltipArrow: () => null,
  };
});

vi.mock("@/services/directChatApi", async (importOriginal) => {
  const actual = await importOriginal<typeof directChatApiModule>();
  return {
    ...actual,
    fetchDirectState: apiMocks.fetchDirectState,
    sendDirectMessage: apiMocks.sendDirectMessage,
    updateDirectSelection: apiMocks.updateDirectSelection,
    interruptDirectTurn: apiMocks.interruptDirectTurn,
    subscribeDirectStream: apiMocks.subscribeDirectStream,
  };
});

vi.mock("@/services/roomApi", async (importOriginal) => {
  const actual = await importOriginal<typeof roomApiModule>();
  return {
    ...actual,
    fetchRoomMessages: apiMocks.fetchRoomMessages,
    fetchRoomSkills: apiMocks.fetchRoomSkills,
  };
});

vi.mock("@/domains/room/SkillMessageEditor.vue", () => ({
  default: {
    name: "SkillMessageEditor",
    props: ["id", "modelValue", "skills", "placeholder", "disabled"],
    setup(props: Record<string, unknown>, { expose }: SetupContext) {
      expose({
        focus: vi.fn(),
        blur: vi.fn(),
        insertText: vi.fn(() => true),
        insertSkill: vi.fn(),
        insertMember: vi.fn(),
        dismissQuery: vi.fn(),
        clear: vi.fn(),
        uploadImages: vi.fn(),
      });
      return () =>
        h("textarea", {
          id: props.id,
          value: props.modelValue,
          "data-skill-count": String(Array.isArray(props.skills) ? props.skills.length : 0),
        });
    },
  },
}));

import DirectChatStage from "@/domains/direct/DirectChatStage.vue";
import { draftScope } from "@/domains/channel/channelRoutes";
import { createAppI18n } from "@/i18n";
import type { RoomMessage } from "@/services/roomApi";
import { useDirectChatStore } from "@/stores/directChat";
import {
  createMessageDraftStorage,
  hasChannelDraft,
  resetDraftPresenceForTest,
} from "@/stores/messageDrafts";
import { useToastsStore } from "@/stores/toasts";

function makeMessage(overrides: Partial<RoomMessage> = {}): RoomMessage {
  return {
    id: "m1",
    publicationId: "p1",
    seq: 1,
    senderId: "human",
    senderName: "用户",
    content: "Hello direct chat",
    mentionedMemberIds: [],
    recipientIds: [],
    replyToMessageId: null,
    createdAt: "2027-01-02T00:00:00.000Z",
    deliveries: [],
    messageKind: "chat",
    ...overrides,
  };
}

describe("DirectChatStage", () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    vi.clearAllMocks();
    apiMocks.fetchDirectState.mockResolvedValue({
      roomId: "direct-room",
      channelId: "ch-direct",
      runtime: "claude",
      model: "claude-sonnet-4-6",
      reasoningEffort: "high",
      memberId: "m-claude",
      sessionId: "s-1",
      presence: "available",
      activeTurn: null,
    });
    apiMocks.fetchRoomMessages.mockResolvedValue({
      messages: [],
      hasMore: false,
      nextBeforeSeq: null,
      hasNewer: false,
      nextAfterSeq: null,
    });
    apiMocks.fetchRoomSkills.mockResolvedValue({
      skills: [],
      errors: [],
    });
  });

  afterEach(() => {
    resetDraftPresenceForTest();
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });

  it("renders before-composer slot, hides @member routing, omits routing arrows, and renders system_notice strictly from directMeta", async () => {
    const messages: RoomMessage[] = [
      makeMessage({ id: "u1", senderName: "Alice", content: "Ping" }),
      makeMessage({
        id: "n1",
        senderId: "stale-old-member",
        // Intentionally wrong senderName to prove renderer relies on directMeta, NOT senderName.
        senderName: "Old Codex Member",
        messageKind: "system_notice",
        content: "raw fallback",
        directMeta: {
          noticeKind: "agent_switched",
          runtime: "claude",
          model: "claude-sonnet-4-6",
          previousRuntime: "codex",
          previousModel: "gpt-5.4",
        },
      }),
      makeMessage({
        id: "a1",
        senderId: "m-claude",
        senderName: "Claude",
        content: "Pong from **Claude**",
        directMeta: { runtime: "claude", model: "claude-sonnet-4-6", turnId: "t1" },
      }),
    ];

    const pinia = createPinia();
    setActivePinia(pinia);
    const app = createSSRApp({
      render: () =>
        h(
          DirectChatStage,
          {
            roomId: "direct-room",
            channelId: "ch-direct",
            messages,
            compact: true,
          },
          {
            "before-composer": () => h("div", { class: "context-capsule" }, "Project: Conflua"),
          },
        ),
    });
    app.use(pinia);
    app.use(createAppI18n("zh-CN"));
    const html = await renderToString(app);

    expect(html).toContain('data-testid="direct-chat-stage"');
    expect(html).toContain("is-compact");
    expect(html).toContain("Project: Conflua");
    expect(html).not.toContain("composer-routing");
    expect(html).not.toContain("message-route-arrow");
    expect(html).toContain('data-testid="direct-system-notice"');
    expect(html).toContain("已切换至 Claude Code（claude-sonnet-4-6）· 将以新上下文继续对话");
    expect(html).not.toContain("Old Codex Member");
    expect(html).toContain("<strong>Claude</strong>");
  });

  it("forwards contextRef to sendMessage without images field and invokes interrupt while streaming", async () => {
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

    const contextRef = {
      roomId: "r-code",
      roomName: "Conflua",
      channelId: "ch-main",
      channelName: "Main",
    };

    const pinia = createPinia();
    setActivePinia(pinia);
    const directStore = useDirectChatStore(pinia);
    const sendSpy = vi.spyOn(directStore, "sendMessage").mockResolvedValueOnce({
      message: makeMessage({ id: "u2", content: "Inspect tasks" }),
      noticeMessage: null,
      state: {
        roomId: "direct-room",
        channelId: "ch-direct",
        runtime: "claude",
        model: "claude-sonnet-4-6",
        reasoningEffort: "high",
        memberId: "m-claude",
        sessionId: "s-1",
        presence: "available",
        activeTurn: null,
      },
      activeTurn: null,
    });
    const interruptSpy = vi.spyOn(directStore, "interrupt").mockResolvedValueOnce({
      status: "interrupted",
      sessionId: "s-1",
      turnId: "t-1",
    });

    let exposed: InstanceType<typeof DirectChatStage> | null = null;
    const StageMount = {
      ...DirectChatStage,
      ssrRender: undefined,
      render: () => null,
    } as unknown as Component;

    const app = renderer.createApp({
      render: () =>
        h(StageMount, {
          roomId: "direct-room",
          channelId: "ch-direct",
          contextRef,
          ref: (instance: unknown) => {
            exposed = instance as InstanceType<typeof DirectChatStage> | null;
          },
        }),
    });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(pinia);
    app.use(createAppI18n("zh-CN"));
    app.mount({ tag: "root", parent: null, children: [] });

    await nextTick();
    exposed!.selection = {
      runtime: "claude",
      model: "claude-sonnet-4-6",
      reasoningEffort: "high",
    };
    exposed!.content = "Inspect tasks";
    await nextTick();
    await exposed!.submit();

    expect(sendSpy).toHaveBeenCalledOnce();
    const [chId, payload] = sendSpy.mock.calls[0]!;
    expect(chId).toBe("ch-direct");
    expect(payload).toMatchObject({
      content: "Inspect tasks",
      runtime: "claude",
      model: "claude-sonnet-4-6",
      reasoningEffort: "high",
      contextRef,
    });
    expect("images" in (payload as Record<string, unknown>)).toBe(false);

    await exposed!.handleInterrupt();
    expect(interruptSpy).toHaveBeenCalledWith("ch-direct");
    app.unmount();
  });

  it("skips internal loadState/subscribe when externalStream is true and clears model on cross-runtime state sync", async () => {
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

    const pinia = createPinia();
    setActivePinia(pinia);
    const directStore = useDirectChatStore(pinia);
    const loadSpy = vi.spyOn(directStore, "loadState");
    const subSpy = vi.spyOn(directStore, "subscribe");

    let exposed: InstanceType<typeof DirectChatStage> | null = null;
    const StageMount = {
      ...DirectChatStage,
      ssrRender: undefined,
      render: () => null,
    } as unknown as Component;

    const app = renderer.createApp({
      render: () =>
        h(StageMount, {
          roomId: "direct-room",
          channelId: "ch-direct",
          externalStream: true,
          messages: [],
          ref: (instance: unknown) => {
            exposed = instance as InstanceType<typeof DirectChatStage> | null;
          },
        }),
    });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(pinia);
    app.use(createAppI18n("zh-CN"));
    app.mount({ tag: "root", parent: null, children: [] });

    await nextTick();
    expect(loadSpy).not.toHaveBeenCalled();
    expect(subSpy).not.toHaveBeenCalled();

    // Start with codex model selected, then state changes to claude with model: null
    exposed!.selection = {
      runtime: "codex",
      model: "gpt-5.4",
      reasoningEffort: "high",
    };
    await nextTick();
    directStore.entries["ch-direct"] = {
      state: {
        roomId: "direct-room",
        channelId: "ch-direct",
        runtime: "claude",
        model: null,
        reasoningEffort: null,
        memberId: "m-claude",
        sessionId: "s-2",
        presence: "available",
        activeTurn: null,
      },
      activeTurn: null,
      lastOutcome: null,
      loading: false,
      sending: false,
      interrupting: false,
      error: null,
      settledTurnIds: [],
      settledMessageIds: [],
    };
    await nextTick();
    expect(exposed!.selection).toEqual({
      runtime: "claude",
      model: "",
      reasoningEffort: "",
    });
    expect(typeof exposed!.scrollToEnd).toBe("function");
    expect(typeof exposed!.scrollToBottom).toBe("function");
    expect(typeof exposed!.scrollToMessage).toBe("function");
    expect(typeof exposed!.isAtEnd).toBe("function");
    expect(typeof exposed!.focus).toBe("function");
    expect(typeof exposed!.insertText).toBe("function");
    app.unmount();
  });

  it("toasts errors, rolls back failed selection switches, and reuses publicationId on failed-send retry", async () => {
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

    const pinia = createPinia();
    setActivePinia(pinia);
    const directStore = useDirectChatStore(pinia);
    const toasts = useToastsStore(pinia);
    const errorToastSpy = vi.spyOn(toasts, "error");

    let exposed: InstanceType<typeof DirectChatStage> | null = null;
    const StageMount = {
      ...DirectChatStage,
      ssrRender: undefined,
      render: () => null,
    } as unknown as Component;

    const app = renderer.createApp({
      render: () =>
        h(StageMount, {
          roomId: "direct-room",
          channelId: "ch-direct",
          externalStream: true,
          messages: [],
          ref: (instance: unknown) => {
            exposed = instance as InstanceType<typeof DirectChatStage> | null;
          },
        }),
    });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(pinia);
    app.use(createAppI18n("zh-CN"));
    app.mount({ tag: "root", parent: null, children: [] });

    await nextTick();
    directStore.entries["ch-direct"] = {
      state: {
        roomId: "direct-room",
        channelId: "ch-direct",
        runtime: "codex",
        model: "gpt-5.4",
        reasoningEffort: "medium",
        memberId: "m-codex",
        sessionId: "s-1",
        presence: "available",
        activeTurn: null,
      },
      activeTurn: null,
      lastOutcome: null,
      loading: false,
      sending: false,
      interrupting: false,
      error: null,
      settledTurnIds: [],
      settledMessageIds: [],
    };
    await nextTick();

    // Failed PATCH /direct/selection must roll back and toast error
    vi.spyOn(directStore, "updateSelection").mockRejectedValueOnce(new Error("conflict"));
    await exposed!.handleSelectionChange({
      runtime: "claude",
      model: "claude-sonnet-4-6",
      reasoningEffort: "high",
    });
    expect(exposed!.selection).toEqual({
      runtime: "codex",
      model: "gpt-5.4",
      reasoningEffort: "medium",
    });
    expect(errorToastSpy).toHaveBeenCalledTimes(1);

    // Failed send followed by retry must reuse same publicationId, then rotate after success
    const sendSpy = vi
      .spyOn(directStore, "sendMessage")
      .mockRejectedValueOnce(new Error("network down"))
      .mockResolvedValueOnce({
        message: makeMessage({ id: "u-retry", content: "Retry me" }),
        noticeMessage: null,
        state: directStore.entries["ch-direct"]!.state!,
        activeTurn: null,
      });

    exposed!.content = "Retry me";
    const initialPubId = exposed!.draftPublicationId;
    await exposed!.submit();
    expect(errorToastSpy).toHaveBeenCalledTimes(2);
    expect(sendSpy.mock.calls[0]?.[1].publicationId).toBe(initialPubId);

    // Retry same draft reuses publicationId
    await exposed!.submit();
    expect(sendSpy.mock.calls[1]?.[1].publicationId).toBe(initialPubId);
    expect(exposed!.draftPublicationId).not.toBe(initialPubId);

    // Failed interrupt must toast error instead of swallowing
    vi.spyOn(directStore, "interrupt").mockRejectedValueOnce(new Error("stop failed"));
    await exposed!.handleInterrupt();
    expect(errorToastSpy).toHaveBeenCalledTimes(3);
    app.unmount();
  });

  it("wires /skill autocomplete lazy loading in standalone mode", async () => {
    apiMocks.fetchRoomSkills.mockResolvedValueOnce({
      skills: [{ id: "check", name: "check", description: "Run checks" }],
      errors: [],
    });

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

    const pinia = createPinia();
    setActivePinia(pinia);
    let exposed: InstanceType<typeof DirectChatStage> | null = null;
    const StageMount = {
      ...DirectChatStage,
      ssrRender: undefined,
      render: () => null,
    } as unknown as Component;
    const app = renderer.createApp({
      render: () =>
        h(StageMount, {
          roomId: "direct-room",
          channelId: "ch-direct",
          externalStream: true,
          messages: [],
          ref: (instance: unknown) => {
            exposed = instance as InstanceType<typeof DirectChatStage> | null;
          },
        }),
    });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(pinia);
    app.use(createAppI18n("zh-CN"));
    app.mount({ tag: "root", parent: null, children: [] });

    await nextTick();
    // Simulate typing /skill via setup handler on standalone stage (no catalog/availableSkills prop)
    const instance = exposed as unknown as {
      $: {
        setupState: {
          skillQuery: { kind: "skill"; text: string; start: number; end: number };
          handleEnsureCapabilities: () => void;
          handleRefreshCapabilities: () => void;
        };
      };
    };
    instance.$.setupState.handleEnsureCapabilities();
    await nextTick();
    expect(apiMocks.fetchRoomSkills).toHaveBeenCalledWith(
      "direct-room",
      false,
      expect.any(AbortSignal),
      "ch-direct",
      ["codex"],
    );

    instance.$.setupState.handleRefreshCapabilities();
    await nextTick();
    expect(apiMocks.fetchRoomSkills).toHaveBeenCalledWith(
      "direct-room",
      true,
      expect.any(AbortSignal),
      "ch-direct",
      ["codex"],
    );
    app.unmount();

    // Hosted mode (catalog prop provided) must emit to host instead of calling fetchRoomSkills
    apiMocks.fetchRoomSkills.mockClear();
    const onEnsure = vi.fn();
    const onRefresh = vi.fn();
    let hostedExposed: InstanceType<typeof DirectChatStage> | null = null;
    const hostedApp = renderer.createApp({
      render: () =>
        h(StageMount, {
          roomId: "direct-room",
          channelId: "ch-direct",
          externalStream: true,
          messages: [],
          catalog: { skills: [], skillsLoading: false, issues: [] },
          onEnsureCapabilities: onEnsure,
          onRefreshCapabilities: onRefresh,
          ref: (instance: unknown) => {
            hostedExposed = instance as InstanceType<typeof DirectChatStage> | null;
          },
        }),
    });
    hostedApp.provide(ssrContextKey, { modules: new Set() });
    hostedApp.use(pinia);
    hostedApp.use(createAppI18n("zh-CN"));
    hostedApp.mount({ tag: "root", parent: null, children: [] });

    await nextTick();
    const hostedInstance = hostedExposed as unknown as {
      $: {
        setupState: {
          handleEnsureCapabilities: () => void;
          handleRefreshCapabilities: () => void;
        };
      };
    };
    hostedInstance.$.setupState.handleEnsureCapabilities();
    hostedInstance.$.setupState.handleRefreshCapabilities();
    expect(onEnsure).toHaveBeenCalledOnce();
    expect(onRefresh).toHaveBeenCalledOnce();
    expect(apiMocks.fetchRoomSkills).not.toHaveBeenCalled();
    hostedApp.unmount();
  });

  it("isolates and persists drafts per channel, flushes on switch, clears on send, and drives hasChannelDraft", async () => {
    const saved = new Map<string, string>();
    const sessionStorage = {
      get length() {
        return saved.size;
      },
      key: (index: number) => [...saved.keys()][index] ?? null,
      getItem: (key: string) => saved.get(key) ?? null,
      setItem: (key: string, value: string) => void saved.set(key, value),
      removeItem: (key: string) => void saved.delete(key),
    };
    vi.stubGlobal("window", { sessionStorage });
    resetDraftPresenceForTest();
    const draftStorage = createMessageDraftStorage(sessionStorage);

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

    const pinia = createPinia();
    setActivePinia(pinia);
    const directStore = useDirectChatStore(pinia);
    vi.spyOn(directStore, "sendMessage").mockResolvedValue({
      message: makeMessage({ id: "u-sent", content: "Draft A" }),
      noticeMessage: null,
      state: {
        roomId: "direct-room",
        channelId: "ch-a",
        runtime: "codex",
        model: "gpt-5.4",
        reasoningEffort: "medium",
        memberId: "m-codex",
        sessionId: "s-1",
        presence: "available",
        activeTurn: null,
      },
      activeTurn: null,
    });

    const { ref: vueRef } = await import("vue");
    const channelId = vueRef("ch-a");
    let exposed: InstanceType<typeof DirectChatStage> | null = null;
    const StageMount = {
      ...DirectChatStage,
      ssrRender: undefined,
      render: () => null,
    } as unknown as Component;

    const app = renderer.createApp({
      render: () =>
        h(StageMount, {
          roomId: "direct-room",
          channelId: channelId.value,
          externalStream: true,
          messages: [],
          ref: (instance: unknown) => {
            exposed = instance as InstanceType<typeof DirectChatStage> | null;
          },
        }),
    });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(pinia);
    app.use(createAppI18n("zh-CN"));
    app.mount({ tag: "root", parent: null, children: [] });

    await nextTick();
    // Edit channel A: content + skill + reply target
    const skillA = { type: "skill" as const, id: "skill-a", name: "check" };
    exposed!.handleEditorChange("Draft A", [skillA]);
    exposed!.handleReplyMessage(makeMessage({ id: "reply-a", seq: 3 }));
    expect(exposed!.content).toBe("Draft A");
    expect(exposed!.draftSkills).toEqual([skillA]);

    // Switch to channel B (no draft): A must flush immediately and B must be completely empty
    channelId.value = "ch-b";
    await nextTick();
    expect(draftStorage.load(draftScope("direct-room", "ch-a"))).toEqual({
      content: "Draft A",
      mentionedMemberIds: [],
      capabilities: [skillA],
      replyToMessageId: "reply-a",
    });
    expect(hasChannelDraft("direct-room", "ch-a")).toBe(true);
    expect(hasChannelDraft("direct-room", "ch-b")).toBe(false);
    expect(exposed!.content).toBe("");
    expect(exposed!.draftSkills).toEqual([]);

    // Edit channel B, then switch back to A: both stay strictly isolated
    exposed!.handleEditorChange("Draft B", []);
    channelId.value = "ch-a";
    await nextTick();
    expect(hasChannelDraft("direct-room", "ch-b")).toBe(true);
    expect(draftStorage.load(draftScope("direct-room", "ch-b"))?.content).toBe("Draft B");
    expect(exposed!.content).toBe("Draft A");
    expect(exposed!.draftSkills).toEqual([skillA]);

    // Sending channel A clears A's draft & presence badge while leaving B untouched
    await exposed!.submit();
    expect(exposed!.content).toBe("");
    expect(exposed!.draftSkills).toEqual([]);
    expect(draftStorage.load(draftScope("direct-room", "ch-a"))).toBeUndefined();
    expect(hasChannelDraft("direct-room", "ch-a")).toBe(false);
    expect(draftStorage.load(draftScope("direct-room", "ch-b"))?.content).toBe("Draft B");
    expect(hasChannelDraft("direct-room", "ch-b")).toBe(true);

    app.unmount();
  });

  it("loads older messages in standalone mode, deduplicates, sorts by seq, and restores scroll position", async () => {
    const initialMessages = [
      makeMessage({ id: "m-2", seq: 2, content: "Second" }),
      makeMessage({ id: "m-3", seq: 3, content: "Third" }),
    ];
    const olderMessages = [
      makeMessage({ id: "m-1", seq: 1, content: "First" }),
      makeMessage({ id: "m-2", seq: 2, content: "Stale duplicate" }),
    ];
    apiMocks.fetchRoomMessages
      .mockResolvedValueOnce({
        messages: initialMessages,
        hasMore: true,
        nextBeforeSeq: 1,
        hasNewer: false,
        nextAfterSeq: null,
      })
      .mockResolvedValueOnce({
        messages: olderMessages,
        hasMore: false,
        nextBeforeSeq: null,
        hasNewer: false,
        nextAfterSeq: null,
      });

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

    const pinia = createPinia();
    setActivePinia(pinia);
    let exposed: InstanceType<typeof DirectChatStage> | null = null;
    const StageMount = {
      ...DirectChatStage,
      ssrRender: undefined,
      render: () => null,
    } as unknown as Component;

    const app = renderer.createApp({
      render: () =>
        h(StageMount, {
          roomId: "direct-room",
          channelId: "ch-direct",
          externalStream: true,
          ref: (instance: unknown) => {
            exposed = instance as InstanceType<typeof DirectChatStage> | null;
          },
        }),
    });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(pinia);
    app.use(createAppI18n("zh-CN"));
    app.mount({ tag: "root", parent: null, children: [] });

    await nextTick();
    await Promise.resolve();
    await nextTick();
    expect(exposed!.localHasMore).toBe(true);
    expect(exposed!.localMessages.map((msg) => msg.id)).toEqual(["m-2", "m-3"]);

    const savedPos = { messageId: "m-2", offset: 12, scrollTop: 120, atEnd: false };
    const capturePosition = vi.fn(() => savedPos);
    const restorePosition = vi.fn();
    (
      exposed as unknown as { $: { setupState: { timelineRef: unknown } } }
    ).$.setupState.timelineRef = {
      capturePosition,
      restorePosition,
      isAtEnd: () => false,
      scrollToEnd: vi.fn(),
    };

    await exposed!.handleLoadOlder();
    expect(apiMocks.fetchRoomMessages).toHaveBeenLastCalledWith(
      "direct-room",
      { limit: 100, beforeSeq: 2 },
      expect.any(AbortSignal),
      "ch-direct",
    );
    expect(capturePosition).toHaveBeenCalledOnce();
    expect(restorePosition).toHaveBeenCalledWith(savedPos);
    expect(exposed!.localHasMore).toBe(false);
    expect(exposed!.localLoadingOlder).toBe(false);
    expect(exposed!.localMessages.map((msg) => `${msg.id}:${msg.content}`)).toEqual([
      "m-1:First",
      "m-2:Second",
      "m-3:Third",
    ]);

    app.unmount();
  });

  it("defaults showDetailsAction and showDeleteAction to false in compact mode and true in fullscreen mode", async () => {
    const pinia = createPinia();
    setActivePinia(pinia);
    const i18n = createAppI18n("zh-CN");

    const compactApp = createSSRApp({
      render: () =>
        h(DirectChatStage, {
          roomId: "direct-room",
          channelId: "ch-direct",
          messages: [makeMessage({ id: "m-1", seq: 1 })],
          compact: true,
        }),
    });
    compactApp.use(pinia);
    compactApp.use(i18n);
    const compactHtml = await renderToString(compactApp);
    expect(compactHtml).toContain("is-compact");

    // Verify DirectChatStage passes showDetailsAction/showDeleteAction based on compact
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
    const StageMount = {
      ...DirectChatStage,
      ssrRender: undefined,
      render: () => null,
    } as unknown as Component;

    let compactExposed: unknown = null;
    const appCompact = renderer.createApp({
      render: () =>
        h(StageMount, {
          roomId: "direct-room",
          channelId: "ch-direct",
          externalStream: true,
          messages: [],
          compact: true,
          ref: (instance: unknown) => {
            compactExposed = instance;
          },
        }),
    });
    appCompact.provide(ssrContextKey, { modules: new Set() });
    appCompact.use(pinia);
    appCompact.use(i18n);
    appCompact.mount({ tag: "root", parent: null, children: [] });
    await nextTick();
    const compactState = (compactExposed as { $: { setupState: Record<string, unknown> } }).$
      .setupState;
    expect(compactState.effectiveShowDetailsAction).toBe(false);
    expect(compactState.effectiveShowDeleteAction).toBe(false);
    appCompact.unmount();

    let fullExposed: unknown = null;
    const appFull = renderer.createApp({
      render: () =>
        h(StageMount, {
          roomId: "direct-room",
          channelId: "ch-direct",
          externalStream: true,
          messages: [],
          compact: false,
          ref: (instance: unknown) => {
            fullExposed = instance;
          },
        }),
    });
    appFull.provide(ssrContextKey, { modules: new Set() });
    appFull.use(pinia);
    appFull.use(i18n);
    appFull.mount({ tag: "root", parent: null, children: [] });
    await nextTick();
    const fullState = (fullExposed as { $: { setupState: Record<string, unknown> } }).$.setupState;
    expect(fullState.effectiveShowDetailsAction).toBe(true);
    expect(fullState.effectiveShowDeleteAction).toBe(true);
    appFull.unmount();
  });
});
