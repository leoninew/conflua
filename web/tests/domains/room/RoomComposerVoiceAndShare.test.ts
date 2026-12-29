import { Schema } from "@tiptap/pm/model";
import { EditorState, TextSelection } from "@tiptap/pm/state";
import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  createRenderer,
  createSSRApp,
  h,
  nextTick,
  ref,
  shallowRef,
  ssrContextKey,
  type SetupContext,
} from "vue";
import { createMemoryHistory, createRouter } from "vue-router";
import { renderToString } from "vue/server-renderer";

import { nodeSource } from "@/domains/room/messageEditorCodec";
import { messageMaxLength } from "@/domains/room/skillEditorModel";
import { createAppI18n } from "@/i18n";
import { roomCacheKey } from "@/services/cacheKeys";
import type { AndroidSharedPayload, AndroidVoiceInputResult } from "@/services/capacitorShell";
import { useChannelsStore } from "@/stores/channels";
import { useRoomsStore } from "@/stores/rooms";
import { useToastsStore } from "@/stores/toasts";
import { roomFixture } from "../../fixtures/room";

const editorSpies = vi.hoisted(() => ({
  insertText: vi.fn((text: string) => Boolean(text)),
  uploadImages: vi.fn(),
  focus: vi.fn(),
  blur: vi.fn(),
  dismissQuery: vi.fn(),
}));

const androidMocks = vi.hoisted(() => ({
  androidShell: false,
  voiceSupported: false,
  startVoiceInput: vi.fn<(lang?: string) => Promise<AndroidVoiceInputResult>>(),
  pendingShare: null as AndroidSharedPayload | null,
  shareListeners: new Set<() => void>(),
}));

const mockRoomApi = vi.hoisted(() => ({
  room: {
    id: "conflua",
    name: "Conflua",
    description: "",
    workspacePath: "D:/SourceCodes/mywork/conflua",
    rawWorkspacePath: "D:\\SourceCodes\\mywork\\conflua",
    repositoryKey: null,
    createdAt: "2026-12-17T00:00:00Z",
    updatedAt: "2026-12-17T00:00:00Z",
  },
  fetchRoom: vi.fn(),
  publishMessage: vi.fn(),
}));

const tiptapEditorRef = shallowRef<unknown>(undefined);

vi.mock("@tiptap/vue-3", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  return {
    ...actual,
    EditorContent: () => h("div", { class: "mock-tiptap-content" }),
    useEditor: () => tiptapEditorRef,
  };
});

vi.mock("@/services/capacitorShell", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  return {
    ...actual,
    isAndroidShell: () => androidMocks.androidShell,
    canUseAndroidVoiceInput: () => androidMocks.voiceSupported,
    startAndroidVoiceInput: (lang?: string) => androidMocks.startVoiceInput(lang),
    consumeAndroidPendingShare: () => {
      const next = androidMocks.pendingShare;
      androidMocks.pendingShare = null;
      return next;
    },
    subscribeAndroidShareReceived: (listener: () => void) => {
      androidMocks.shareListeners.add(listener);
      return () => {
        androidMocks.shareListeners.delete(listener);
      };
    },
  };
});

vi.mock("@/domains/room/SkillMessageEditor.vue", () => ({
  default: {
    name: "SkillMessageEditor",
    props: {
      modelValue: { type: String, default: "" },
      disabled: { type: Boolean, default: false },
    },
    setup(_props: Record<string, unknown>, { expose }: SetupContext) {
      expose({
        focus: editorSpies.focus,
        blur: editorSpies.blur,
        insertText: editorSpies.insertText,
        uploadImages: editorSpies.uploadImages,
        dismissQuery: editorSpies.dismissQuery,
      });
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
        handleKeydown: () => false,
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

vi.mock("@/domains/remote/ProjectDeviceShuttle.vue", () => ({
  default: { name: "ProjectDeviceShuttle", setup: () => () => null },
}));

vi.mock("@/domains/remote/DesktopPeerSwitcher.vue", () => ({
  default: { name: "DesktopPeerSwitcher", setup: () => () => null },
}));

vi.mock("@/domains/remote/desktopPeerSwitcher", () => ({
  useDesktopPeerSwitcher: () => ({ available: ref(false) }),
  useOptionalDesktopPeerSwitcher: () => undefined,
}));

vi.mock("@/domains/remote/RemoteInstanceButton.vue", () => ({
  default: { name: "RemoteInstanceButton", setup: () => () => null },
}));

vi.mock("@/domains/room/useRoomTasks", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  return actual;
});

vi.mock("@/services/roomApi", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  return {
    ...actual,
    fetchRooms: vi.fn().mockResolvedValue([mockRoomApi.room]),
    fetchRoom: (...args: unknown[]) => mockRoomApi.fetchRoom(...args),
    fetchRoomMetadata: vi.fn().mockResolvedValue({
      room: mockRoomApi.room,
      members: [],
      groups: [],
      sessions: [],
      channelId: "chan-1",
      status: "active",
      archivedAt: null,
      workingPath: mockRoomApi.room.workspacePath,
    }),
    fetchRoomMessages: vi.fn().mockResolvedValue({
      messages: [],
      hasMore: false,
      nextBeforeSeq: null,
      hasNewer: false,
    }),
    fetchRoomSessions: vi.fn().mockResolvedValue([]),
    fetchRoomSkills: vi.fn().mockResolvedValue({ skills: [], issues: [] }),
    publishMessage: (...args: unknown[]) => mockRoomApi.publishMessage(...args),
  };
});

vi.mock("@/services/channelApi", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  const channels = [
    {
      id: "chan-1",
      roomId: "conflua",
      name: "Default",
      description: "",
      workingPath: mockRoomApi.room.workspacePath,
      isDefault: true,
      status: "active",
      workspaceKind: "existing",
      createdAt: null,
    },
    {
      id: "chan-arch",
      roomId: "conflua",
      name: "Archived",
      description: "",
      workingPath: mockRoomApi.room.workspacePath,
      isDefault: false,
      status: "archived",
      workspaceKind: "existing",
      createdAt: null,
      archivedAt: "2026-12-17T00:00:00Z",
    },
  ];
  return {
    ...actual,
    fetchChannels: vi.fn().mockResolvedValue(channels),
    fetchChannel: vi
      .fn()
      .mockImplementation(async (channelId: string) => channels.find((c) => c.id === channelId)),
  };
});

vi.mock("@/services/taskApi", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  return {
    ...actual,
    fetchTasks: vi.fn().mockResolvedValue([]),
  };
});

vi.mock("@/services/appInfoApi", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  return {
    ...actual,
    fetchAppInfo: vi.fn().mockResolvedValue({ sessionNameMaxLength: 64 }),
  };
});

vi.mock("reka-ui", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  const passthrough = (_props: Record<string, unknown>, { slots }: SetupContext) =>
    slots.default?.();

  return {
    ...actual,
    TooltipProvider: passthrough,
    TooltipRoot: passthrough,
    TooltipTrigger: passthrough,
    TooltipPortal: passthrough,
    TooltipContent: passthrough,
    TooltipArrow: () => null,
    DropdownMenuRoot: passthrough,
    DropdownMenuTrigger: passthrough,
    DropdownMenuPortal: passthrough,
    DropdownMenuContent: passthrough,
    DropdownMenuItem: passthrough,
    TabsList: (_props: Record<string, unknown>, { attrs, slots }: SetupContext) =>
      h("div", { role: "tablist", class: attrs.class }, slots.default?.()),
    TabsTrigger: (props: { value?: string }, { attrs, slots }: SetupContext) =>
      h(
        "button",
        { type: "button", role: "tab", class: attrs.class, "data-tab": props.value },
        slots.default?.(),
      ),
    SplitterGroup: passthrough,
    SplitterPanel: {
      name: "SplitterPanel",
      props: {
        id: { type: String, default: undefined },
        defaultSize: { type: Number, default: 280 },
      },
      setup(props: { id?: string }, { attrs, slots, expose }: SetupContext) {
        const isCollapsed = ref(false);
        expose({ isCollapsed, collapse: vi.fn(), resize: vi.fn() });
        return () =>
          h("div", { id: props.id, class: attrs.class }, slots.default?.({ isCollapsed: false }));
      },
    },
    SplitterResizeHandle: () => h("div"),
    DialogRoot: () => null,
    DialogPortal: passthrough,
    DialogOverlay: () => null,
    DialogContent: passthrough,
    DialogTitle: passthrough,
  };
});

import RoomComposer from "@/domains/room/RoomComposer.vue";
import RoomPage from "@/domains/room/RoomPage.vue";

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
        if (index >= 0) {
          parent.children.splice(index, 0, child);
          return;
        }
      }
      parent.children.push(child);
    },
    remove(child) {
      if (!child.parent) {
        return;
      }
      const index = child.parent.children.indexOf(child);
      if (index >= 0) {
        child.parent.children.splice(index, 1);
      }
    },
    createElement: (tag) => ({ tag, props: {}, parent: null, children: [] }),
    createText: (text) => ({ tag: "#text", props: { text }, parent: null, children: [] }),
    createComment: (text) => ({ tag: "#comment", props: { text }, parent: null, children: [] }),
    setText: () => {},
    setElementText: () => {},
    parentNode: (node) => node.parent,
    nextSibling: (node) => {
      if (!node.parent) {
        return null;
      }
      const index = node.parent.children.indexOf(node);
      return index >= 0 ? (node.parent.children[index + 1] ?? null) : null;
    },
  });
}

function stubMatchMedia(isMobile: boolean) {
  const storage = {
    getItem: () => null,
    setItem: vi.fn(),
    removeItem: vi.fn(),
    clear: vi.fn(),
    key: () => null,
    length: 0,
  };
  vi.stubGlobal("window", {
    localStorage: storage,
    sessionStorage: storage,
    matchMedia: vi.fn(() => ({
      matches: isMobile,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    })),
    addEventListener: vi.fn(),
    removeEventListener: vi.fn(),
    location: { origin: "http://localhost", href: "http://localhost/" },
  });
  vi.stubGlobal("sessionStorage", storage);
  vi.stubGlobal("document", {
    querySelector: () => null,
  });
}

async function flushTicks(count = 4): Promise<void> {
  for (let i = 0; i < count; i += 1) {
    await Promise.resolve();
    await nextTick();
  }
}

describe("RoomComposer voice input, shared draft (D01), and SkillMessageEditor insertText", () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    androidMocks.androidShell = false;
    androidMocks.voiceSupported = false;
    androidMocks.startVoiceInput.mockReset();
    androidMocks.pendingShare = null;
    androidMocks.shareListeners.clear();
    editorSpies.insertText.mockClear();
    editorSpies.insertText.mockImplementation((text: string) => Boolean(text));
    editorSpies.uploadImages.mockClear();
    editorSpies.focus.mockClear();
    editorSpies.blur.mockClear();
    mockRoomApi.fetchRoom.mockReset();
    mockRoomApi.publishMessage.mockReset();
    tiptapEditorRef.value = undefined;
  });

  afterEach(() => {
    vi.unstubAllGlobals();
    vi.clearAllMocks();
  });

  it("renders voice input button only in Android shell when supported", async () => {
    const baseProps = {
      roomId: "conflua",
      channelId: "chan-1",
      members: [],
      sessions: [],
      sending: false,
    };

    const webApp = createSSRApp({ render: () => h(RoomComposer, baseProps) });
    webApp.use(createPinia());
    webApp.use(createAppI18n("zh-CN"));
    expect(await renderToString(webApp)).not.toContain('data-testid="composer-voice-button"');

    androidMocks.androidShell = true;
    androidMocks.voiceSupported = false;
    const noVoiceApp = createSSRApp({ render: () => h(RoomComposer, baseProps) });
    noVoiceApp.use(createPinia());
    noVoiceApp.use(createAppI18n("zh-CN"));
    expect(await renderToString(noVoiceApp)).not.toContain('data-testid="composer-voice-button"');

    androidMocks.voiceSupported = true;
    const androidApp = createSSRApp({ render: () => h(RoomComposer, baseProps) });
    androidApp.use(createPinia());
    androidApp.use(createAppI18n("zh-CN"));
    const androidHtml = await renderToString(androidApp);
    expect(androidHtml).toContain('data-testid="composer-voice-button"');
    expect(androidHtml).toContain('aria-label="语音输入"');
  });

  it("inserts voice transcript, handles cancelled/error states, and blocks re-entry while listening", async () => {
    androidMocks.androidShell = true;
    androidMocks.voiceSupported = true;

    const pinia = createPinia();
    setActivePinia(pinia);
    const toasts = useToastsStore(pinia);
    const renderer = createMockRenderer();
    const container: MockNode = { tag: "root", props: {}, parent: null, children: [] };

    let setupState:
      | {
          editor: { value?: Record<string, unknown> };
          voiceListening: { value: boolean };
          startVoiceInput: () => Promise<void>;
        }
      | undefined;

    const ComposerMount = {
      ...RoomComposer,
      ssrRender: undefined,
      setup(props: Record<string, unknown>, ctx: SetupContext) {
        const result = (
          RoomComposer as unknown as {
            setup: (p: Record<string, unknown>, c: SetupContext) => typeof setupState;
          }
        ).setup(props, ctx);
        if (result) {
          result.editor.value = {
            insertText: editorSpies.insertText,
            uploadImages: editorSpies.uploadImages,
            focus: editorSpies.focus,
            blur: editorSpies.blur,
            dismissQuery: editorSpies.dismissQuery,
          };
        }
        setupState = result;
        return result;
      },
      render() {
        return h("div");
      },
    };

    const app = renderer.createApp(ComposerMount, {
      roomId: "conflua",
      channelId: "chan-1",
      members: [],
      sessions: [],
      sending: false,
    });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(pinia);
    app.use(createAppI18n("zh-CN"));
    app.mount(container);
    await nextTick();

    let resolveVoice!: (result: AndroidVoiceInputResult) => void;
    androidMocks.startVoiceInput.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          resolveVoice = resolve;
        }),
    );

    const first = setupState!.startVoiceInput();
    expect(setupState!.voiceListening.value).toBe(true);
    await setupState!.startVoiceInput();
    expect(androidMocks.startVoiceInput).toHaveBeenCalledTimes(1);
    expect(androidMocks.startVoiceInput).toHaveBeenCalledWith("zh-CN");

    resolveVoice({ status: "result", text: "你好 Conflua" });
    await first;
    expect(setupState!.voiceListening.value).toBe(false);
    expect(editorSpies.insertText).toHaveBeenCalledWith("你好 Conflua");

    androidMocks.startVoiceInput.mockResolvedValueOnce({ status: "cancelled" });
    await setupState!.startVoiceInput();
    expect(toasts.items).toHaveLength(0);

    androidMocks.startVoiceInput.mockResolvedValueOnce({ status: "error", error: "unsupported" });
    await setupState!.startVoiceInput();
    expect(toasts.items.some((item) => item.message.key === "composer.voiceInputUnsupported")).toBe(
      true,
    );

    androidMocks.startVoiceInput.mockResolvedValueOnce({ status: "error", error: "network" });
    await setupState!.startVoiceInput();
    expect(toasts.items.some((item) => item.message.key === "composer.voiceInputFailed")).toBe(
      true,
    );

    app.unmount();
  });

  it("applySharedDraft expands collapsed composer, populates draft without emitting send (D01)", async () => {
    const onSend = vi.fn();
    const onDismissSendFailure = vi.fn();
    const renderer = createMockRenderer();
    const container: MockNode = { tag: "root", props: {}, parent: null, children: [] };

    let setupState:
      | {
          editor: { value?: Record<string, unknown> };
          isCollapsed: { value: boolean };
          applySharedDraft: (payload: { text?: string; files?: File[] }) => boolean;
        }
      | undefined;

    const ComposerMount = {
      ...RoomComposer,
      ssrRender: undefined,
      setup(props: Record<string, unknown>, ctx: SetupContext) {
        const result = (
          RoomComposer as unknown as {
            setup: (p: Record<string, unknown>, c: SetupContext) => typeof setupState;
          }
        ).setup(props, ctx);
        if (result) {
          result.editor.value = {
            insertText: editorSpies.insertText,
            uploadImages: editorSpies.uploadImages,
            focus: editorSpies.focus,
            blur: editorSpies.blur,
            dismissQuery: editorSpies.dismissQuery,
          };
        }
        setupState = result;
        return result;
      },
      render() {
        return h("div");
      },
    };

    const app = renderer.createApp(ComposerMount, {
      roomId: "conflua",
      channelId: "chan-1",
      members: [],
      sessions: [],
      sending: false,
      collapsible: true,
      sendFailure: {
        scope: "conflua:room:conflua:channel:chan-1",
        draft: { content: "old", mentionedMemberIds: [] },
        snapshot: "old",
        error: { key: "errors.publish" },
      },
      onSend,
      onDismissSendFailure,
    });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(createPinia());
    app.use(createAppI18n("zh-CN"));
    app.mount(container);
    await nextTick();

    expect(setupState!.isCollapsed.value).toBe(true);
    expect(setupState!.applySharedDraft({ text: "   ", files: [] })).toBe(false);
    expect(setupState!.isCollapsed.value).toBe(true);

    const file = new File([new Uint8Array([1, 2, 3])], "shared.png", { type: "image/png" });
    const applied = setupState!.applySharedDraft({ text: "来自系统的分享", files: [file] });

    expect(applied).toBe(true);
    expect(setupState!.isCollapsed.value).toBe(false);
    expect(editorSpies.insertText).toHaveBeenCalledWith("来自系统的分享");
    expect(editorSpies.uploadImages).toHaveBeenCalledWith([file]);
    expect(onDismissSendFailure).toHaveBeenCalledOnce();
    expect(onSend).not.toHaveBeenCalled();

    app.unmount();
  });

  it("SkillMessageEditor.insertText inserts text at selection and enforces disabled/maxLength guards", async () => {
    const schema = new Schema({
      nodes: {
        doc: { content: "messageBody" },
        messageBody: { content: "inline*", whitespace: "pre" },
        text: { group: "inline" },
        hardBreak: { inline: true, group: "inline", attrs: { raw: { default: "\n" } } },
      },
    });
    let pmState = EditorState.create({
      schema,
      doc: schema.node("doc", undefined, [
        schema.node("messageBody", undefined, [schema.text("hello world")]),
      ]),
    });
    // Place cursor right after "hello"
    pmState = pmState.apply(pmState.tr.setSelection(TextSelection.create(pmState.doc, 6)));

    const focusSpy = vi.fn();
    tiptapEditorRef.value = {
      get state() {
        return pmState;
      },
      view: {
        get state() {
          return pmState;
        },
        dispatch(tr: ReturnType<EditorState["tr"]["insertText"]>) {
          pmState = pmState.apply(tr);
        },
        composing: false,
        root: { activeElement: null },
        dom: null,
      },
      commands: { focus: focusSpy, blur: vi.fn() },
      setOptions: vi.fn(),
      setEditable: vi.fn(),
      isDestroyed: false,
    };

    const actualEditorMod = await vi.importActual<{
      default: Record<string, unknown>;
    }>("@/domains/room/SkillMessageEditor.vue");
    const RealEditor = actualEditorMod.default;
    const onTooLong = vi.fn();
    const renderer = createMockRenderer();
    const container: MockNode = { tag: "root", props: {}, parent: null, children: [] };

    let exposed: { insertText?: (text: string) => boolean } | undefined;
    const EditorMount = {
      ...RealEditor,
      ssrRender: undefined,
      setup(props: Record<string, unknown>, ctx: SetupContext) {
        const result = (
          RealEditor as unknown as {
            setup: (p: Record<string, unknown>, c: SetupContext) => typeof exposed;
          }
        ).setup(props, {
          ...ctx,
          expose: (obj: typeof exposed) => {
            exposed = obj;
            ctx.expose(obj);
          },
        });
        return result;
      },
      render: () => h("div"),
    };

    const disabledRef = ref(false);
    const app = renderer.createApp({
      setup: () => () =>
        h(EditorMount, {
          roomId: "conflua",
          channelId: "chan-1",
          modelValue: "hello world",
          availableMembers: [],
          skills: [],
          availableSkills: [],
          id: "ed-1",
          label: "label",
          placeholder: "placeholder",
          clearLabel: "clear",
          removeLabel: "remove",
          disabled: disabledRef.value,
          onTooLong,
        }),
    });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(createAppI18n("zh-CN"));
    app.mount(container);
    await nextTick();

    expect(typeof exposed?.insertText).toBe("function");
    expect(exposed!.insertText!("")).toBe(false);
    expect(exposed!.insertText!(", brave")).toBe(true);
    expect(nodeSource(pmState.doc)).toBe("hello, brave world");
    expect(focusSpy).toHaveBeenCalled();

    // Exceeding messageMaxLength rejects insertion cleanly and emits tooLong
    expect(exposed!.insertText!("x".repeat(messageMaxLength))).toBe(false);
    expect(onTooLong).toHaveBeenCalledOnce();
    expect(nodeSource(pmState.doc)).toBe("hello, brave world");

    // Disabled blocks insertion
    disabledRef.value = true;
    await nextTick();
    expect(exposed!.insertText!("ignored")).toBe(false);

    app.unmount();
  });

  it("RoomPage disables pull-to-refresh on desktop, refreshes on mobile pull, and queues/applies Android share safely (D01)", async () => {
    androidMocks.androidShell = true;
    androidMocks.voiceSupported = true;

    const pinia = createPinia();
    setActivePinia(pinia);
    const roomsStore = useRoomsStore(pinia);
    const channelsStore = useChannelsStore(pinia);
    const toasts = useToastsStore(pinia);

    mockRoomApi.fetchRoom.mockImplementation(
      async (_roomId: string, _query: unknown, _signal: unknown, channelId = "chan-1") => ({
        eventId: 10,
        room: mockRoomApi.room,
        members: [],
        groups: [],
        sessions: [],
        messages: [],
        hasMore: false,
        hasNewer: false,
        nextBeforeSeq: null,
        nextAfterSeq: null,
        channelId,
        status: channelId === "chan-arch" ? "archived" : "active",
        archivedAt: channelId === "chan-arch" ? "2026-12-17T00:00:00Z" : null,
        workingPath: mockRoomApi.room.workspacePath,
      }),
    );

    const baseSnapshot = roomFixture();
    const activeSnapshot = {
      ...baseSnapshot,
      room: mockRoomApi.room,
      channelId: "chan-1",
      status: "active" as const,
    };
    const archivedSnapshot = {
      ...baseSnapshot,
      room: mockRoomApi.room,
      channelId: "chan-arch",
      status: "archived" as const,
      archivedAt: "2026-12-17T00:00:00Z",
    };
    roomsStore.rooms = [mockRoomApi.room];
    roomsStore.snapshots[roomsStore.snapshotKey("conflua", "chan-1")] = activeSnapshot;
    roomsStore.snapshots[roomsStore.snapshotKey("conflua", "chan-arch")] = archivedSnapshot;
    channelsStore.byRoom[roomCacheKey("conflua", "channels")] = [
      {
        id: "chan-1",
        roomId: "conflua",
        name: "Default",
        description: "",
        workingPath: mockRoomApi.room.workspacePath,
        isDefault: true,
        status: "active",
        workspaceKind: "existing",
        createdAt: null,
      },
    ];
    channelsStore.archivedByRoom[roomCacheKey("conflua", "channels")] = [
      {
        id: "chan-arch",
        roomId: "conflua",
        name: "Archived",
        description: "",
        workingPath: mockRoomApi.room.workspacePath,
        isDefault: false,
        status: "archived",
        workspaceKind: "existing",
        createdAt: null,
        archivedAt: "2026-12-17T00:00:00Z",
      },
    ];
    channelsStore.loadedRooms[roomCacheKey("conflua", "channels")] = true;

    const router = createRouter({
      history: createMemoryHistory(),
      routes: [
        { path: "/", name: "room", component: { render: () => null } },
        { path: "/room/:roomId", name: "room-entry", component: { render: () => null } },
        { path: "/channel/:channelId", name: "channel", component: { render: () => null } },
      ],
    });
    await router.push("/channel/chan-arch");
    await router.isReady();

    stubMatchMedia(true);
    androidMocks.pendingShare = {
      id: "share-arch-1",
      text: "分享给新任务",
      images: [],
    };

    const renderer = createMockRenderer();
    const container: MockNode = { tag: "root", props: {}, parent: null, children: [] };
    let pageSetup:
      | {
          mobile: { value: boolean };
          activeMainTab: { value: string };
          chatPull: {
            pullDistance: { value: number };
            phase: { value: string };
            onTouchStart: (e: TouchEvent) => void;
            onTouchMove: (e: TouchEvent) => void;
            onTouchEnd: () => void;
          };
          tasksPull: {
            pullDistance: { value: number };
            phase: { value: string };
            onTouchStart: (e: TouchEvent) => void;
            onTouchMove: (e: TouchEvent) => void;
            onTouchEnd: () => void;
          };
          tasksPullRef: { value: unknown };
          pullRefreshListeners: (
            ptr: unknown,
            ignoreSelector?: string,
          ) => {
            touchstart: (e: TouchEvent) => void;
            touchmove: (e: TouchEvent) => void;
            touchend: () => void;
            touchcancel: () => void;
          };
          composer: { value?: unknown };
        }
      | undefined;

    const channelIdRef = ref("chan-arch");
    const RoomPageMount = {
      ...RoomPage,
      ssrRender: undefined,
      setup(props: Record<string, unknown>, ctx: SetupContext) {
        const result = (
          RoomPage as unknown as {
            setup: (
              p: { roomId?: string; channelId?: string },
              c: SetupContext,
            ) => typeof pageSetup;
          }
        ).setup(props as { roomId?: string; channelId?: string }, ctx);
        pageSetup = result;
        if (result) {
          // Stub composer ref cleanly on active channel since render() is minimal
          result.composer.value = {
            applySharedDraft: (payload: { text?: string; files?: File[] }) => {
              if (payload.text) {
                editorSpies.insertText(payload.text);
              }
              if (payload.files?.length) {
                editorSpies.uploadImages(payload.files);
              }
              return Boolean(payload.text || payload.files?.length);
            },
            reset: vi.fn(),
            focus: vi.fn(),
          };
        }
        return result;
      },
      render: () => h("div"),
    };

    const app = renderer.createApp({
      setup: () => () =>
        h(RoomPageMount as never, { roomId: "conflua", channelId: channelIdRef.value }),
    });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(pinia);
    app.use(router);
    app.use(createAppI18n("zh-CN"));
    app.mount(container);
    await flushTicks(8);

    // Archived channel does not auto-apply share and notifies user
    expect(editorSpies.insertText).not.toHaveBeenCalled();
    expect(toasts.items.some((item) => item.message.key === "share.archivedChannelNotice")).toBe(
      true,
    );
    expect(mockRoomApi.publishMessage).not.toHaveBeenCalled();

    // Switching to active channel automatically injects queued share into draft without sending
    channelIdRef.value = "chan-1";
    await router.replace("/channel/chan-1");
    await flushTicks(8);
    expect(editorSpies.insertText).toHaveBeenCalledWith("分享给新任务");
    expect(toasts.items.some((item) => item.message.key === "share.appliedToDraft")).toBe(true);
    expect(mockRoomApi.publishMessage).not.toHaveBeenCalled();

    // Warm incoming share event on active channel injects into draft and never calls send
    androidMocks.pendingShare = {
      id: "share-warm-2",
      text: "热启动分享",
      images: [],
    };
    for (const listener of androidMocks.shareListeners) {
      listener();
    }
    await flushTicks();
    expect(editorSpies.insertText).toHaveBeenCalledWith("热启动分享");
    expect(mockRoomApi.publishMessage).not.toHaveBeenCalled();

    // Mobile pull-to-refresh triggers dataSync.loadRoom(), desktop disables it completely
    pageSetup!.activeMainTab.value = "chat";
    mockRoomApi.fetchRoom.mockClear();
    pageSetup!.chatPull.onTouchStart({
      touches: [{ clientX: 100, clientY: 10 }],
    } as unknown as TouchEvent);
    pageSetup!.chatPull.onTouchMove({
      touches: [{ clientX: 100, clientY: 200 }],
      cancelable: true,
      preventDefault: vi.fn(),
    } as unknown as TouchEvent);
    expect(pageSetup!.chatPull.phase.value).toBe("ready");
    pageSetup!.chatPull.onTouchEnd();
    await flushTicks();
    expect(mockRoomApi.fetchRoom).toHaveBeenCalled();

    // Touch inside .room-composer is ignored by pullRefreshListeners so dragging drafts won't refresh
    class FakeElement {
      selectorMatch: string | null;
      scrollTop: number;
      childBySelector: Record<string, FakeElement | null>;
      constructor(
        selectorMatch: string | null = null,
        scrollTop = 0,
        childBySelector: Record<string, FakeElement | null> = {},
      ) {
        this.selectorMatch = selectorMatch;
        this.scrollTop = scrollTop;
        this.childBySelector = childBySelector;
      }
      closest(selector: string) {
        return this.selectorMatch === selector ? this : null;
      }
      querySelector(selector: string) {
        return this.childBySelector[selector] ?? null;
      }
    }
    vi.stubGlobal("Element", FakeElement);
    vi.stubGlobal("HTMLElement", FakeElement);

    const chatListeners = pageSetup!.pullRefreshListeners(pageSetup!.chatPull, ".room-composer");
    chatListeners.touchstart({
      target: new FakeElement(".room-composer"),
      touches: [{ clientX: 100, clientY: 10 }],
    } as unknown as TouchEvent);
    chatListeners.touchmove({
      touches: [{ clientX: 100, clientY: 200 }],
      cancelable: true,
      preventDefault: vi.fn(),
    } as unknown as TouchEvent);
    expect(pageSetup!.chatPull.phase.value).toBe("idle");

    // Tasks DAG view disables pull-to-refresh while list view at top enables it
    pageSetup!.activeMainTab.value = "tasks";
    await flushTicks();
    const dagTabEl = new FakeElement(null, 0, { ".task-dag-container": new FakeElement() });
    pageSetup!.tasksPullRef.value = { $el: dagTabEl };
    const tasksListeners = pageSetup!.pullRefreshListeners(
      pageSetup!.tasksPull,
      ".task-dag-container",
    );
    tasksListeners.touchstart({
      target: new FakeElement(".task-dag-container"),
      touches: [{ clientX: 100, clientY: 10 }],
    } as unknown as TouchEvent);
    tasksListeners.touchmove({
      touches: [{ clientX: 100, clientY: 200 }],
      cancelable: true,
      preventDefault: vi.fn(),
    } as unknown as TouchEvent);
    expect(pageSetup!.tasksPull.pullDistance.value).toBe(0);
    expect(pageSetup!.tasksPull.phase.value).toBe("idle");

    tasksListeners.touchstart({
      target: new FakeElement(null),
      touches: [{ clientX: 100, clientY: 10 }],
    } as unknown as TouchEvent);
    tasksListeners.touchmove({
      touches: [{ clientX: 100, clientY: 200 }],
      cancelable: true,
      preventDefault: vi.fn(),
    } as unknown as TouchEvent);
    expect(pageSetup!.tasksPull.pullDistance.value).toBe(0);
    expect(pageSetup!.tasksPull.phase.value).toBe("idle");

    const listTabEl = new FakeElement(null, 0, { ".task-list": new FakeElement(null, 0) });
    pageSetup!.tasksPullRef.value = { $el: listTabEl };
    tasksListeners.touchstart({
      target: new FakeElement(null),
      touches: [{ clientX: 100, clientY: 10 }],
    } as unknown as TouchEvent);
    tasksListeners.touchmove({
      touches: [{ clientX: 100, clientY: 200 }],
      cancelable: true,
      preventDefault: vi.fn(),
    } as unknown as TouchEvent);
    expect(pageSetup!.tasksPull.phase.value).toBe("ready");
    tasksListeners.touchend();
    await flushTicks();

    // Desktop disables pull-to-refresh completely
    pageSetup!.activeMainTab.value = "chat";
    pageSetup!.mobile.value = false;
    mockRoomApi.fetchRoom.mockClear();
    pageSetup!.chatPull.onTouchStart({
      touches: [{ clientX: 100, clientY: 10 }],
    } as unknown as TouchEvent);
    pageSetup!.chatPull.onTouchMove({
      touches: [{ clientX: 100, clientY: 200 }],
      cancelable: true,
      preventDefault: vi.fn(),
    } as unknown as TouchEvent);
    expect(pageSetup!.chatPull.phase.value).toBe("idle");
    pageSetup!.chatPull.onTouchEnd();
    await flushTicks();
    expect(mockRoomApi.fetchRoom).not.toHaveBeenCalled();

    app.unmount();
  });
});
