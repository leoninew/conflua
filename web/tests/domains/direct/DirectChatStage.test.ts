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
    props: ["id", "modelValue", "placeholder", "disabled"],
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
      return () => h("textarea", { id: props.id, value: props.modelValue });
    },
  },
}));

import DirectChatStage from "@/domains/direct/DirectChatStage.vue";
import { createAppI18n } from "@/i18n";
import type { RoomMessage } from "@/services/roomApi";
import { useDirectChatStore } from "@/stores/directChat";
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
    vi.restoreAllMocks();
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
});
