import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  createRenderer,
  createSSRApp,
  h,
  nextTick,
  ref,
  ssrContextKey,
  type SetupContext,
} from "vue";
import { createMemoryHistory, createRouter } from "vue-router";
import { renderToString } from "vue/server-renderer";

import { createAppI18n } from "@/i18n";
import {
  createImageUploads,
  MAX_CONCURRENT_IMAGE_UPLOADS,
} from "@/domains/room/messageImageUploads";
import type { FailedSendState } from "@/domains/room/messageSendState";
import { channelCacheKey } from "@/services/cacheKeys";
import * as roomApi from "@/services/roomApi";
import type { Member, Room, RoomMessage, Session, UploadedImage } from "@/services/roomApi";
import { createMessageDraftStorage, resetDraftPresenceForTest } from "@/stores/messageDrafts";
import { useRoomsStore } from "@/stores/rooms";

let mockPickerHandled = false;

vi.mock("@/domains/room/SkillMessageEditor.vue", () => ({
  default: {
    name: "SkillMessageEditor",
    setup(_props: Record<string, unknown>, { expose }: SetupContext) {
      expose({ focus: vi.fn(), blur: vi.fn(), dismissQuery: vi.fn() });
      return () => h("div", { class: "mock-skill-editor" });
    },
  },
}));

vi.mock("@/domains/room/ComposerAutocompletePopup.vue", () => ({
  default: {
    name: "ComposerAutocompletePopup",
    setup(_props: Record<string, unknown>, { expose }: SetupContext) {
      expose({
        pickerOpen: false,
        activeDescendant: undefined,
        handleKeydown: () => mockPickerHandled,
      });
      return () => null;
    },
  },
}));

vi.mock("@/domains/room/RoomModelPicker.vue", () => ({
  default: {
    name: "RoomModelPicker",
    setup: () => () => null,
  },
}));

vi.mock("@/domains/room/useRoomCrud", () => ({
  useRoomCrud: () => ({
    rooms: ref<Room[]>([
      {
        id: "room-1",
        name: "Active Project",
        workspacePath: "D:/work/active",
        rawWorkspacePath: "D:/work/active",
        description: "",
      },
      {
        id: "room-2",
        name: "Draft Project",
        workspacePath: "D:/work/draft",
        rawWorkspacePath: "D:/work/draft",
        description: "",
      },
      {
        id: "room-3",
        name: "Clean Project",
        workspacePath: "D:/work/clean",
        rawWorkspacePath: "D:/work/clean",
        description: "",
      },
    ]),
    moveRoom: vi.fn(),
    loading: ref(false),
    saving: ref(false),
    loadFailed: ref(false),
    editingRoom: ref(undefined),
    roomDialogMode: ref("create"),
    roomDialogError: ref(null),
    roomToDelete: ref(undefined),
    deleting: ref(false),
    deleteError: ref(null),
    roomDeletionPartial: ref(null),
    closeDeleteDialog: vi.fn(),
    deleteRoom: vi.fn(),
    load: vi.fn(),
    selectRoom: vi.fn(),
    startCreate: vi.fn(),
    saveRoom: vi.fn(),
    startEdit: vi.fn(),
    renameRoom: vi.fn(),
    closeRoomDialog: vi.fn(),
    startDelete: vi.fn(),
  }),
}));

vi.mock("reka-ui", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  const passthrough = (_props: Record<string, unknown>, { slots }: SetupContext) =>
    slots.default?.();

  return {
    ...actual,
    DropdownMenuRoot: passthrough,
    DropdownMenuTrigger: passthrough,
    DropdownMenuPortal: passthrough,
    DropdownMenuContent: passthrough,
    DropdownMenuItem: passthrough,
    TooltipProvider: passthrough,
    TooltipRoot: passthrough,
    TooltipTrigger: passthrough,
    TooltipPortal: passthrough,
    TooltipContent: passthrough,
    TooltipArrow: () => null,
  };
});

import RoomComposer from "@/domains/room/RoomComposer.vue";
import RoomOverviewItem from "@/domains/room/RoomOverviewItem.vue";
import RoomSwitcher from "@/domains/room/RoomSwitcher.vue";

const replyMessage: RoomMessage = {
  id: "msg-1",
  publicationId: "pub-1",
  seq: 1,
  senderId: "u-1",
  senderName: "Alice",
  content: "Quoted message",
  mentionedMemberIds: [],
  recipientIds: [],
  replyToMessageId: null,
  createdAt: "2026-12-17T08:00:00Z",
  deliveries: [],
};

const sampleFailure: FailedSendState = {
  scope: "conflua:room:room-1:channel:chan-1",
  draft: { content: "hello", mentionedMemberIds: ["m-1"] },
  snapshot: "snap",
  error: { key: "errors.publish" },
};

interface MockNode {
  tag: string;
  props: Record<string, unknown>;
  parent: MockNode | null;
  children: MockNode[];
}

function createMockRenderer() {
  return createRenderer<MockNode, MockNode>({
    patchProp: (el, key, _prev, next) => {
      el.props[key] = next;
    },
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
    createElement: (tag): MockNode => ({ tag, props: {}, parent: null, children: [] }),
    createText: (): MockNode => ({ tag: "#text", props: {}, parent: null, children: [] }),
    createComment: (): MockNode => ({ tag: "#comment", props: {}, parent: null, children: [] }),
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

describe("RoomComposer polish & room draft badges", () => {
  beforeEach(() => {
    mockPickerHandled = false;
    setActivePinia(createPinia());
    resetDraftPresenceForTest();
  });

  afterEach(() => {
    resetDraftPresenceForTest();
    vi.unstubAllGlobals();
    vi.clearAllMocks();
  });

  it("renders reply cancel hint, inline sendFailure retry banner, and fallback text", async () => {
    const app = createSSRApp({
      render: () =>
        h(RoomComposer, {
          roomId: "room-1",
          channelId: "chan-1",
          members: [],
          sessions: [],
          replyTo: replyMessage,
          sending: false,
          sendFailure: sampleFailure,
        }),
    });
    app.use(createPinia());
    app.use(createAppI18n("zh-CN"));

    const html = await renderToString(app);
    expect(html).toContain('title="取消引用（Esc）"');
    expect(html).toContain('class="composer-send-failure"');
    expect(html).toContain('role="alert"');
    expect(html).toContain("消息发送失败");
    expect(html).toMatch(/composer-send-retry[\s\S]*重试/);
    expect(html).toContain('aria-label="忽略发送失败提示"');

    // Empty error key falls back to composer.sendFailed
    const fallbackApp = createSSRApp({
      render: () =>
        h(RoomComposer, {
          roomId: "room-1",
          channelId: "chan-1",
          members: [],
          sessions: [],
          sending: true,
          sendFailure: { ...sampleFailure, error: { key: "" } },
        }),
    });
    fallbackApp.use(createPinia());
    fallbackApp.use(createAppI18n("zh-CN"));
    const fallbackHtml = await renderToString(fallbackApp);
    expect(fallbackHtml).toContain("消息发送失败，内容已保留");
    expect(fallbackHtml).toContain("disabled");
  });

  it("handles Esc cancelReply after autocomplete check and emits retrySend / dismissSendFailure", async () => {
    const onCancelReply = vi.fn();
    const onRetrySend = vi.fn();
    const onDismissSendFailure = vi.fn();
    const renderer = createMockRenderer();
    const container: MockNode = { tag: "root", props: {}, parent: null, children: [] };

    let setupState: Record<string, unknown> | undefined;
    const MockPopup = {
      setup(_props: Record<string, unknown>, { expose }: SetupContext) {
        expose({
          pickerOpen: false,
          activeDescendant: undefined,
          handleKeydown: () => mockPickerHandled,
        });
        return () => null;
      },
    };
    const ComposerForMount = {
      ...RoomComposer,
      ssrRender: undefined,
      render() {
        return h("div", [h(MockPopup, { ref: "autocompletePopup" })]);
      },
    } as unknown as typeof RoomComposer;

    const app = renderer.createApp({
      render: () =>
        h(ComposerForMount, {
          roomId: "room-1",
          channelId: "chan-1",
          members: [],
          sessions: [],
          replyTo: replyMessage,
          sending: false,
          sendFailure: sampleFailure,
          onCancelReply,
          onRetrySend,
          onDismissSendFailure,
          onVnodeMounted: (vnode) => {
            setupState = (vnode.component as unknown as { setupState?: Record<string, unknown> })
              ?.setupState;
          },
        }),
    });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(createPinia());
    app.use(createAppI18n("zh-CN"));
    app.mount(container);

    expect(setupState).toBeDefined();
    const onKeydown = setupState!.onKeydown as (e: KeyboardEvent) => void;
    const updateContent = setupState!.updateContent as (
      c: string,
      s: unknown[],
      m: unknown[],
      a?: string[],
    ) => void;
    expect(onKeydown).toBeTypeOf("function");
    expect(updateContent).toBeTypeOf("function");

    // 1. When autocomplete handles Esc, cancelReply must NOT fire
    mockPickerHandled = true;
    const pickerEscEvent = {
      key: "Escape",
      shiftKey: false,
      ctrlKey: false,
      metaKey: false,
      altKey: false,
      isComposing: false,
      keyCode: 27,
      preventDefault: vi.fn(),
    } as unknown as KeyboardEvent;
    onKeydown(pickerEscEvent);
    expect(onCancelReply).not.toHaveBeenCalled();

    // 2. When autocomplete is closed, Esc cancels reply
    mockPickerHandled = false;
    const escEvent = {
      key: "Escape",
      shiftKey: false,
      ctrlKey: false,
      metaKey: false,
      altKey: false,
      isComposing: false,
      keyCode: 27,
      preventDefault: vi.fn(),
    } as unknown as KeyboardEvent;
    onKeydown(escEvent);
    expect(escEvent.preventDefault).toHaveBeenCalledOnce();
    expect(onCancelReply).toHaveBeenCalledOnce();

    // 3. Modifier + Esc does not cancel reply
    const ctrlEscEvent = {
      key: "Escape",
      shiftKey: false,
      ctrlKey: true,
      metaKey: false,
      altKey: false,
      isComposing: false,
      keyCode: 27,
      preventDefault: vi.fn(),
    } as unknown as KeyboardEvent;
    onKeydown(ctrlEscEvent);
    expect(onCancelReply).toHaveBeenCalledOnce();

    // 4. Editing content while sendFailure is present emits dismissSendFailure
    updateContent("updated draft", [], []);
    expect(onDismissSendFailure).toHaveBeenCalledOnce();

    // 5. Retry / dismiss emits from RoomComposer
    const emit = setupState!.emit as (event: string) => void;
    emit("retrySend");
    emit("dismissSendFailure");
    expect(onRetrySend).toHaveBeenCalledOnce();
    expect(onDismissSendFailure).toHaveBeenCalledTimes(2);

    app.unmount();
  });

  it("handles composer recipient clicks as single-select by default and multi-select with Ctrl/Meta", async () => {
    const renderer = createMockRenderer();
    const container: MockNode = { tag: "root", props: {}, parent: null, children: [] };
    const draft = ref({ content: "", mentionedMemberIds: ["m-1"] as string[] });
    const members = [
      {
        id: "m-1",
        name: "产品",
        kind: "agent" as const,
        sessionId: "sess-1",
        groupId: null,
        initials: "产",
        presence: "available" as const,
        activity: "",
        activitySource: "codex" as const,
        observedAt: null,
        deletedAt: null,
      },
      {
        id: "m-2",
        name: "前端",
        kind: "agent" as const,
        sessionId: "sess-2",
        groupId: null,
        initials: "前",
        presence: "available" as const,
        activity: "",
        activitySource: "codex" as const,
        observedAt: null,
        deletedAt: null,
      },
    ];

    let setupState: Record<string, unknown> | undefined;
    const ComposerForMount = {
      ...RoomComposer,
      ssrRender: undefined,
      render() {
        return h("div");
      },
    } as unknown as typeof RoomComposer;

    const app = renderer.createApp({
      render: () =>
        h(ComposerForMount, {
          roomId: "room-1",
          channelId: "chan-1",
          members,
          sessions: [],
          sending: false,
          draft: draft.value,
          "onUpdate:draft": (next: { content: string; mentionedMemberIds: string[] }) => {
            draft.value = next;
          },
          onVnodeMounted: (vnode) => {
            setupState = (vnode.component as unknown as { setupState?: Record<string, unknown> })
              ?.setupState;
          },
        }),
    });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(createPinia());
    app.use(createAppI18n("zh-CN"));
    app.mount(container);

    const onRecipientClick = setupState!.onRecipientClick as (id: string, e: MouseEvent) => void;
    expect(onRecipientClick).toBeTypeOf("function");

    // Plain click on another member switches selection exclusively to it
    onRecipientClick("m-2", { ctrlKey: false, metaKey: false } as MouseEvent);
    await nextTick();
    expect(draft.value.mentionedMemberIds).toEqual(["m-2"]);

    // Ctrl+click adds another member without clearing existing selection
    onRecipientClick("m-1", { ctrlKey: true, metaKey: false } as MouseEvent);
    await nextTick();
    expect(draft.value.mentionedMemberIds).toEqual(["m-2", "m-1"]);

    // Ctrl+click on an already selected member deselects only that member
    onRecipientClick("m-2", { ctrlKey: true, metaKey: false } as MouseEvent);
    await nextTick();
    expect(draft.value.mentionedMemberIds).toEqual(["m-1"]);

    // Meta+click (macOS Cmd) also adds to selection
    onRecipientClick("m-2", { ctrlKey: false, metaKey: true } as MouseEvent);
    await nextTick();
    expect(draft.value.mentionedMemberIds).toEqual(["m-1", "m-2"]);

    // Plain click on one of multiple selected members narrows selection to just that member
    onRecipientClick("m-1", { ctrlKey: false, metaKey: false } as MouseEvent);
    await nextTick();
    expect(draft.value.mentionedMemberIds).toEqual(["m-1"]);

    // Plain click on the sole selected member deselects it
    onRecipientClick("m-1", { ctrlKey: false, metaKey: false } as MouseEvent);
    await nextTick();
    expect(draft.value.mentionedMemberIds).toEqual([]);

    app.unmount();

    // SSR verifies checked/unchecked button attributes match selection state
    const ssrApp = createSSRApp({
      render: () =>
        h(RoomComposer, {
          roomId: "room-1",
          channelId: "chan-1",
          members,
          sessions: [],
          sending: false,
          draft: { content: "", mentionedMemberIds: ["m-1"] },
        }),
    });
    ssrApp.use(createPinia());
    ssrApp.use(createAppI18n("zh-CN"));
    const html = await renderToString(ssrApp);
    expect(html).toContain('data-state="checked" aria-pressed="true" aria-label="产品"');
    expect(html).toContain('data-state="unchecked" aria-pressed="false" aria-label="前端"');
  });

  it("shows draft badges in RoomSwitcher and RoomOverviewItem only for inactive rooms with unsent drafts", async () => {
    const saved = new Map<string, string>();
    const storage = {
      getItem: (key: string) => saved.get(key) ?? null,
      setItem: (key: string, value: string) => void saved.set(key, value),
      removeItem: (key: string) => void saved.delete(key),
    };
    const draftStorage = createMessageDraftStorage(storage);
    // Active room has a draft (should stay hidden)
    draftStorage.save(channelCacheKey("room-1", "chan-1"), {
      content: "active draft",
      mentionedMemberIds: [],
    });
    // Inactive room-2 has a draft (should show badge)
    draftStorage.save(channelCacheKey("room-2", "chan-1"), {
      content: "inactive draft",
      mentionedMemberIds: [],
    });
    // Inactive room-3 has only recipients, no text/reply (should stay hidden)
    draftStorage.save(channelCacheKey("room-3", "chan-1"), {
      content: "   ",
      mentionedMemberIds: ["m-1"],
    });

    const router = createRouter({
      history: createMemoryHistory(),
      routes: [
        { path: "/room/:roomId", name: "room-entry", component: { render: () => h("div") } },
      ],
    });
    await router.push("/room/room-1");
    await router.isReady();

    vi.stubGlobal("window", {
      matchMedia: () => ({
        matches: false,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      }),
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
      localStorage: { getItem: () => null, setItem: vi.fn(), removeItem: vi.fn() },
    });

    const pinia = createPinia();
    setActivePinia(pinia);
    useRoomsStore(pinia);

    const switcherApp = createSSRApp({
      render: () => h(RoomSwitcher),
    });
    switcherApp.use(pinia);
    switcherApp.use(router);
    switcherApp.use(createAppI18n("zh-CN"));
    const switcherHtml = await renderToString(switcherApp);

    expect(switcherHtml.match(/class="project-tab-draft-badge"/g) ?? []).toHaveLength(1);
    expect(switcherHtml).toContain('title="有未发送草稿"');

    // RoomOverviewItem renders draft badge only when !active && hasRoomDraft(room.id)
    const inactiveDraftItemApp = createSSRApp({
      render: () =>
        h(RoomOverviewItem, {
          room: {
            id: "room-2",
            name: "Draft Project",
            workspacePath: "D:/work/draft",
            rawWorkspacePath: "D:/work/draft",
            description: "",
          },
          active: false,
          hasActivity: false,
        }),
    });
    inactiveDraftItemApp.use(createAppI18n("zh-CN"));
    const inactiveDraftHtml = await renderToString(inactiveDraftItemApp);
    expect(inactiveDraftHtml).toContain('class="project-overview-draft-badge"');
    expect(inactiveDraftHtml).toContain('title="有未发送草稿"');

    const activeDraftItemApp = createSSRApp({
      render: () =>
        h(RoomOverviewItem, {
          room: {
            id: "room-1",
            name: "Active Project",
            workspacePath: "D:/work/active",
            rawWorkspacePath: "D:/work/active",
            description: "",
          },
          active: true,
          hasActivity: false,
        }),
    });
    activeDraftItemApp.use(createAppI18n("en"));
    const activeDraftHtml = await renderToString(activeDraftItemApp);
    expect(activeDraftHtml).not.toContain("project-overview-draft-badge");

    await nextTick();
  });

  it("caps concurrent multi-image uploads to MAX_CONCURRENT_IMAGE_UPLOADS and drains queued files", async () => {
    const resolvers: Array<(image: UploadedImage) => void> = [];
    const uploadSpy = vi.spyOn(roomApi, "uploadRoomImage").mockImplementation(
      () =>
        new Promise<UploadedImage>((resolve) => {
          resolvers.push(resolve);
        }),
    );

    const activeChannel = ref("01JABCDEFGHJK");
    const changedSpy = vi.fn();
    const errorSpy = vi.fn();
    const uploads = createImageUploads({
      roomId: () => "room-1",
      channelId: () => activeChannel.value,
      editor: () => undefined,
      disabled: () => false,
      composing: () => false,
      label: (name) => name,
      removeLabel: () => "cancel",
      changed: changedSpy,
      error: errorSpy,
    });

    const fakeView = {
      composing: false,
      state: {
        tr: {
          deleteSelection() {
            return this;
          },
          setMeta() {
            return this;
          },
          selection: { from: 1 },
          doc: { content: { size: 2 } },
        },
      },
      dispatch: vi.fn(),
    } as unknown as Parameters<typeof uploads.add>[0];

    const files = Array.from({ length: 5 }, (_, index) => {
      const file = new File(["img"], `pic-${index}.png`, { type: "image/png" });
      return file;
    });

    uploads.add(fakeView, files);
    expect(MAX_CONCURRENT_IMAGE_UPLOADS).toBe(2);
    expect(uploadSpy).toHaveBeenCalledTimes(MAX_CONCURRENT_IMAGE_UPLOADS);
    expect(uploadSpy).toHaveBeenNthCalledWith(
      1,
      "room-1",
      files[0],
      expect.any(AbortSignal),
      "01JABCDEFGHJK",
    );

    // Completing the first in-flight upload immediately dispatches the 3rd queued file
    resolvers[0]!({
      id: "img-00000000000000000000000000000000",
      url: "/api/channel/01JABCDEFGHJK/image/img-00000000000000000000000000000000",
      markdown:
        "![pic-0.png](/api/channel/01JABCDEFGHJK/image/img-00000000000000000000000000000000)",
      mediaType: "image/png",
      size: 3,
    });
    await vi.waitFor(() => expect(uploadSpy).toHaveBeenCalledTimes(3));

    uploads.destroy();
    expect(errorSpy).not.toHaveBeenCalled();
    uploadSpy.mockRestore();
  });

  it("hides external badge in composer recipient choices while preserving external session tooltip", async () => {
    const externalMember: Member = {
      id: "m-ext",
      kind: "agent",
      sessionId: "sess-ext",
      groupId: null,
      name: "外部主责",
      initials: "外",
      presence: "offline",
      activity: "",
      activitySource: "antigravity",
      observedAt: null,
      deletedAt: null,
      hostingMode: "external",
      lastExternalSeenAt: "2026-12-30T14:15:00Z",
    };
    const externalSession: Session = {
      id: "sess-ext",
      name: "External CLI",
      provider: "antigravity",
      runtime: "antigravity",
      presence: "offline",
      observedAt: null,
      joinedChannels: [],
    };

    const app = createSSRApp({
      render: () =>
        h(RoomComposer, {
          roomId: "room-1",
          channelId: "chan-1",
          members: [externalMember],
          sessions: [externalSession],
          sending: false,
        }),
    });
    app.use(createPinia());
    app.use(createAppI18n("zh-CN"));

    const html = await renderToString(app);
    expect(html).toContain("recipient-choice");
    expect(html).toContain("外部主责");
    expect(html).not.toContain("member-external-badge");
    expect(html).toContain("is-external");
    expect(html).toContain("外部会话 · External CLI");
  });

  it("falls back to replyTo.senderName for cross-channel reply previews in expanded and collapsed composer", async () => {
    const crossChannelReply: RoomMessage = {
      id: "msg-cross-1",
      publicationId: "pub-cross-1",
      seq: 7,
      senderId: "0SQ61QS64047J",
      senderName: "产品",
      senderChannelId: "chan-src",
      senderChannelName: "来源频道",
      content: "请核对接口契约",
      mentionedMemberIds: [],
      mentionedGroupIds: [],
      groupMentions: [],
      recipientIds: [],
      replyToMessageId: null,
      createdAt: "2027-01-01T15:00:00Z",
      deliveries: [],
    };

    const expandedApp = createSSRApp({
      render: () =>
        h(RoomComposer, {
          roomId: "room-1",
          channelId: "chan-dst",
          members: [],
          sessions: [],
          replyTo: crossChannelReply,
          sending: false,
        }),
    });
    expandedApp.use(createPinia());
    expandedApp.use(createAppI18n("zh-CN"));
    const expandedHtml = await renderToString(expandedApp);
    expect(expandedHtml).toMatch(/<strong[^>]*>产品<\/strong>/);
    expect(expandedHtml).not.toContain("0SQ61QS64047J");

    const collapsedApp = createSSRApp({
      render: () =>
        h(RoomComposer, {
          roomId: "room-1",
          channelId: "chan-dst",
          members: [],
          sessions: [],
          replyTo: crossChannelReply,
          collapsible: true,
          sending: false,
        }),
    });
    collapsedApp.use(createPinia());
    collapsedApp.use(createAppI18n("zh-CN"));
    const collapsedHtml = await renderToString(collapsedApp);
    expect(collapsedHtml).toContain("产品");
    expect(collapsedHtml).not.toContain("0SQ61QS64047J");
  });
});
