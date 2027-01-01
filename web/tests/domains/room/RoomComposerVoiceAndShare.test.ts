import { Schema } from "@tiptap/pm/model";
import { EditorState, TextSelection } from "@tiptap/pm/state";
import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  createRenderer,
  createSSRApp,
  effectScope,
  h,
  nextTick,
  ref,
  shallowRef,
  ssrContextKey,
  type SetupContext,
} from "vue";
import { renderToString } from "vue/server-renderer";

import { nodeSource } from "@/domains/room/messageEditorCodec";
import { messageMaxLength } from "@/domains/room/skillEditorModel";
import { useRoomAndroidShare } from "@/domains/room/useRoomAndroidShare";
import type { RoomMainTab } from "@/domains/room/useRoomPanel";
import { pullRefreshListeners, useRoomPullRefresh } from "@/domains/room/useRoomPullRefresh";
import { createAppI18n } from "@/i18n";
import type { AndroidSharedPayload, AndroidVoiceInputResult } from "@/services/capacitorShell";
import { useToastsStore } from "@/stores/toasts";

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
  };
});

import RoomComposer from "@/domains/room/RoomComposer.vue";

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

async function flushTicks(count = 4): Promise<void> {
  for (let i = 0; i < count; i += 1) {
    await Promise.resolve();
    await nextTick();
  }
}

describe("RoomComposer voice input, shared draft (D01), SkillMessageEditor insertText, and mobile pull-to-refresh", () => {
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

  it("insertText expands collapsed composer, inserts text and focuses without emitting send", async () => {
    const onSend = vi.fn();
    const onDismissSendFailure = vi.fn();
    const renderer = createMockRenderer();
    const container: MockNode = { tag: "root", props: {}, parent: null, children: [] };

    let setupState:
      | {
          editor: { value?: Record<string, unknown> };
          isCollapsed: { value: boolean };
          insertText: (text: string) => boolean;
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
    expect(setupState!.insertText("")).toBe(false);
    expect(setupState!.isCollapsed.value).toBe(true);

    editorSpies.insertText.mockReturnValueOnce(false);
    expect(setupState!.insertText("`too-long.ts`")).toBe(false);
    expect(onDismissSendFailure).not.toHaveBeenCalled();

    editorSpies.focus.mockClear();
    editorSpies.insertText.mockReturnValueOnce(true);
    expect(setupState!.insertText("`src/main.rs`")).toBe(true);
    expect(setupState!.isCollapsed.value).toBe(false);
    expect(editorSpies.insertText).toHaveBeenLastCalledWith("`src/main.rs`");
    expect(onDismissSendFailure).toHaveBeenCalledOnce();
    await nextTick();
    expect(editorSpies.focus).toHaveBeenCalled();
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
        return (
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

    expect(exposed!.insertText!("x".repeat(messageMaxLength))).toBe(false);
    expect(onTooLong).toHaveBeenCalledOnce();
    expect(nodeSource(pmState.doc)).toBe("hello, brave world");

    disabledRef.value = true;
    await nextTick();
    expect(exposed!.insertText!("ignored")).toBe(false);

    app.unmount();
  });

  it("queues Android share on archived channel and applies to draft on active channel switch or warm share (D01)", async () => {
    const pinia = createPinia();
    setActivePinia(pinia);
    const toasts = useToastsStore(pinia);

    const active = ref(true);
    const mobile = ref(true);
    const activeMainTab = ref<RoomMainTab>("files");
    const currentChannelId = ref("chan-arch");
    const isArchivedChannel = ref(true);
    const closeMobileViewer = vi.fn();
    const applySharedDraft = vi.fn((payload: { text?: string; files?: File[] }) =>
      Boolean(payload.text || payload.files?.length),
    );

    androidMocks.pendingShare = {
      id: "share-arch-1",
      text: "分享给新任务",
      images: [],
    };

    const scope = effectScope();
    const share = scope.run(() =>
      useRoomAndroidShare({
        active: () => active.value,
        mobile: () => mobile.value,
        activeMainTab,
        currentRoomId: () => "conflua",
        currentChannelId: () => currentChannelId.value,
        hasSnapshot: () => true,
        isArchivedChannel: () => isArchivedChannel.value,
        closeMobileViewer,
        getComposer: () => ({ applySharedDraft }),
        toasts,
      }),
    )!;

    try {
      share.start();
      await flushTicks();

      // Archived channel does not auto-apply share and notifies user once
      expect(applySharedDraft).not.toHaveBeenCalled();
      expect(toasts.items.some((item) => item.message.key === "share.archivedChannelNotice")).toBe(
        true,
      );

      // Switching to active channel closes mobile viewer, switches to chat tab, and injects draft
      currentChannelId.value = "chan-1";
      isArchivedChannel.value = false;
      await flushTicks();
      expect(closeMobileViewer).toHaveBeenCalledOnce();
      expect(activeMainTab.value).toBe("chat");
      expect(applySharedDraft).toHaveBeenCalledWith({ text: "分享给新任务" });
      expect(toasts.items.some((item) => item.message.key === "share.appliedToDraft")).toBe(true);

      // Warm incoming share event on active channel injects directly into draft
      androidMocks.pendingShare = {
        id: "share-warm-2",
        text: "热启动分享",
        images: [],
      };
      for (const listener of androidMocks.shareListeners) {
        listener();
      }
      await flushTicks();
      expect(applySharedDraft).toHaveBeenCalledWith({ text: "热启动分享" });

      // Empty share payload notifies user and clears pending payload
      androidMocks.pendingShare = {
        id: "share-empty-3",
        text: "   ",
        images: [],
      };
      for (const listener of androidMocks.shareListeners) {
        listener();
      }
      await flushTicks();
      expect(toasts.items.some((item) => item.message.key === "share.emptyNotice")).toBe(true);
      expect(share.pendingSharedPayload.value).toBeNull();
    } finally {
      scope.stop();
    }
    expect(androidMocks.shareListeners.size).toBe(0);
  });

  it("controls mobile pull-to-refresh guards for composer, DAG view, task list, and desktop viewport", async () => {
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

    const mobile = ref(true);
    const activeMainTab = ref<RoomMainTab>("chat");
    const refreshRoom = vi.fn().mockResolvedValue(undefined);
    const refreshTasks = vi.fn().mockResolvedValue(undefined);

    const pull = useRoomPullRefresh({
      mobile: () => mobile.value,
      activeMainTab: () => activeMainTab.value,
      roomLoading: () => false,
      taskLoading: () => false,
      searchResultsOpen: () => false,
      refreshRoom,
      refreshTasks,
    });

    // Mobile chat pull triggers refreshRoom
    pull.chatPull.onTouchStart({
      touches: [{ clientX: 100, clientY: 10 }],
    } as unknown as TouchEvent);
    pull.chatPull.onTouchMove({
      touches: [{ clientX: 100, clientY: 200 }],
      cancelable: true,
      preventDefault: vi.fn(),
    } as unknown as TouchEvent);
    expect(pull.chatPull.phase.value).toBe("ready");
    pull.chatPull.onTouchEnd();
    await flushTicks();
    expect(refreshRoom).toHaveBeenCalledTimes(1);

    // Touch inside .room-composer is ignored by pullRefreshListeners
    const chatListeners = pullRefreshListeners(pull.chatPull, ".room-composer");
    chatListeners.touchstart({
      target: new FakeElement(".room-composer"),
      touches: [{ clientX: 100, clientY: 10 }],
    } as unknown as TouchEvent);
    chatListeners.touchmove({
      touches: [{ clientX: 100, clientY: 200 }],
      cancelable: true,
      preventDefault: vi.fn(),
    } as unknown as TouchEvent);
    expect(pull.chatPull.phase.value).toBe("idle");

    // Tasks DAG view disables pull-to-refresh while list view at top enables it
    activeMainTab.value = "tasks";
    pull.tasksPullRef.value = {
      $el: new FakeElement(null, 0, { ".task-dag-container": new FakeElement() }),
    };
    const tasksListeners = pullRefreshListeners(pull.tasksPull, ".task-dag-container");
    tasksListeners.touchstart({
      target: new FakeElement(".task-dag-container"),
      touches: [{ clientX: 100, clientY: 10 }],
    } as unknown as TouchEvent);
    tasksListeners.touchmove({
      touches: [{ clientX: 100, clientY: 200 }],
      cancelable: true,
      preventDefault: vi.fn(),
    } as unknown as TouchEvent);
    expect(pull.tasksPull.pullDistance.value).toBe(0);
    expect(pull.tasksPull.phase.value).toBe("idle");

    tasksListeners.touchstart({
      target: new FakeElement(null),
      touches: [{ clientX: 100, clientY: 10 }],
    } as unknown as TouchEvent);
    tasksListeners.touchmove({
      touches: [{ clientX: 100, clientY: 200 }],
      cancelable: true,
      preventDefault: vi.fn(),
    } as unknown as TouchEvent);
    expect(pull.tasksPull.pullDistance.value).toBe(0);
    expect(pull.tasksPull.phase.value).toBe("idle");

    pull.tasksPullRef.value = {
      $el: new FakeElement(null, 0, { ".task-list": new FakeElement(null, 0) }),
    };
    tasksListeners.touchstart({
      target: new FakeElement(null),
      touches: [{ clientX: 100, clientY: 10 }],
    } as unknown as TouchEvent);
    tasksListeners.touchmove({
      touches: [{ clientX: 100, clientY: 200 }],
      cancelable: true,
      preventDefault: vi.fn(),
    } as unknown as TouchEvent);
    expect(pull.tasksPull.phase.value).toBe("ready");
    tasksListeners.touchend();
    await flushTicks();
    expect(refreshTasks).toHaveBeenCalledTimes(1);

    // Desktop disables pull-to-refresh completely
    activeMainTab.value = "chat";
    mobile.value = false;
    refreshRoom.mockClear();
    pull.chatPull.onTouchStart({
      touches: [{ clientX: 100, clientY: 10 }],
    } as unknown as TouchEvent);
    pull.chatPull.onTouchMove({
      touches: [{ clientX: 100, clientY: 200 }],
      cancelable: true,
      preventDefault: vi.fn(),
    } as unknown as TouchEvent);
    expect(pull.chatPull.phase.value).toBe("idle");
    pull.chatPull.onTouchEnd();
    await flushTicks();
    expect(refreshRoom).not.toHaveBeenCalled();
  });
});
