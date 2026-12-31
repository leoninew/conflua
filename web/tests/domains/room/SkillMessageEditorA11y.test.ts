import { readFileSync } from "node:fs";
import { resolve } from "node:path";

import { TabsRoot } from "reka-ui";
import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  createRenderer,
  createSSRApp,
  h,
  ref,
  shallowRef,
  ssrContextKey,
  type Component,
} from "vue";
import { renderToString } from "vue/server-renderer";

import { createAppI18n } from "@/i18n";

const capturedEditorOptions = vi.hoisted(() => ({
  latest: undefined as
    | {
        editorProps?: {
          attributes?: (state: {
            doc: { firstChild?: { content: { size: number } } };
          }) => Record<string, string>;
          handleDOMEvents?: {
            dragover?: (view: { composing: boolean }, event: DragEvent) => boolean;
            drop?: (
              view: {
                composing: boolean;
                posAtCoords: (coords: { left: number; top: number }) => { pos: number } | null;
              },
              event: DragEvent,
            ) => boolean;
          };
        };
      }
    | undefined,
}));

const tiptapEditorRef = shallowRef<unknown>(undefined);
const uploadAddMock = vi.hoisted(() => vi.fn());

vi.mock("@/domains/room/messageImageUploads", () => ({
  createImageUploads: () => ({
    plugin: {},
    add: uploadAddMock,
    flush: vi.fn(),
    cancelAll: vi.fn(),
    destroy: vi.fn(),
  }),
}));

vi.mock("@tiptap/vue-3", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  return {
    ...actual,
    EditorContent: () => h("div", { class: "mock-tiptap-content" }),
    useEditor: (options: typeof capturedEditorOptions.latest) => {
      capturedEditorOptions.latest = options;
      return tiptapEditorRef;
    },
  };
});

import RoomConversationHeader from "@/domains/room/RoomConversationHeader.vue";
import SkillMessageEditor from "@/domains/room/SkillMessageEditor.vue";

interface MockNode {
  tag: string;
  children: MockNode[];
  parent: MockNode | null;
}

function createMockRenderer() {
  return createRenderer<MockNode, MockNode>({
    createElement: (tag) => ({ tag, children: [], parent: null }),
    createText: () => ({ tag: "#text", children: [], parent: null }),
    createComment: () => ({ tag: "#comment", children: [], parent: null }),
    setText: () => {},
    setElementText: () => {},
    patchProp: () => {},
    insert: (child, parent) => {
      child.parent = parent;
      parent.children.push(child);
    },
    remove: (child) => {
      if (!child.parent) {
        return;
      }
      const idx = child.parent.children.indexOf(child);
      if (idx >= 0) {
        child.parent.children.splice(idx, 1);
      }
      child.parent = null;
    },
    parentNode: (node) => node.parent,
    nextSibling: () => null,
  });
}

describe("SkillMessageEditor ARIA attributes", () => {
  beforeEach(() => {
    capturedEditorOptions.latest = undefined;
    tiptapEditorRef.value = undefined;
    uploadAddMock.mockReset();
    setActivePinia(createPinia());
  });

  afterEach(() => {
    vi.clearAllMocks();
  });

  it("omits aria-expanded on role=textbox when picker is closed and restores combobox attributes when open", () => {
    const pickerOpen = ref(false);
    const activeDescendant = ref<string | undefined>(undefined);
    const renderer = createMockRenderer();
    const container: MockNode = { tag: "root", children: [], parent: null };
    const EditorForMount = {
      ...SkillMessageEditor,
      ssrRender: undefined,
      render: () => h("div"),
    } as unknown as Component;

    const app = renderer.createApp({
      render: () =>
        h(EditorForMount, {
          roomId: "room-1",
          channelId: "ch-1",
          modelValue: "",
          availableMembers: [],
          skills: [],
          availableSkills: [],
          id: "message-content",
          label: "消息内容",
          placeholder: "输入消息",
          clearLabel: "清空",
          removeLabel: "移除",
          pickerOpen: pickerOpen.value,
          activeDescendant: activeDescendant.value,
        }),
    });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(createPinia());
    app.use(createAppI18n("zh-CN"));
    app.mount(container);

    const getAttributes = capturedEditorOptions.latest?.editorProps?.attributes;
    expect(getAttributes).toBeTypeOf("function");

    const emptyState = { doc: { firstChild: { content: { size: 0 } } } };

    // Closed picker -> role="textbox", no aria-expanded / aria-controls / aria-activedescendant
    const closedAttrs = getAttributes!(emptyState);
    expect(closedAttrs.role).toBe("textbox");
    expect(closedAttrs["aria-multiline"]).toBe("true");
    expect(closedAttrs["aria-placeholder"]).toBe("输入消息");
    expect(closedAttrs).not.toHaveProperty("aria-expanded");
    expect(closedAttrs).not.toHaveProperty("aria-controls");
    expect(closedAttrs).not.toHaveProperty("aria-activedescendant");

    // Open picker -> role="combobox", valid aria-expanded="true" & aria-controls & aria-activedescendant
    pickerOpen.value = true;
    activeDescendant.value = "capability-0";
    app.unmount();

    const appOpen = renderer.createApp({
      render: () =>
        h(EditorForMount, {
          roomId: "room-1",
          channelId: "ch-1",
          modelValue: "/",
          availableMembers: [],
          skills: [],
          availableSkills: [],
          id: "message-content",
          label: "消息内容",
          placeholder: "输入消息",
          clearLabel: "清空",
          removeLabel: "移除",
          pickerOpen: true,
          activeDescendant: "capability-0",
        }),
    });
    appOpen.provide(ssrContextKey, { modules: new Set() });
    appOpen.use(createPinia());
    appOpen.use(createAppI18n("zh-CN"));
    appOpen.mount(container);

    const openAttrs = capturedEditorOptions.latest!.editorProps!.attributes!(emptyState);
    expect(openAttrs.role).toBe("combobox");
    expect(openAttrs["aria-expanded"]).toBe("true");
    expect(openAttrs["aria-controls"]).toBe("capability-options");
    expect(openAttrs["aria-activedescendant"]).toBe("capability-0");
    expect(openAttrs).not.toHaveProperty("aria-multiline");
    expect(openAttrs).not.toHaveProperty("aria-placeholder");

    appOpen.unmount();
  });

  it("guards file dragover and drop consistently with disabled and composing states", () => {
    const renderer = createMockRenderer();
    const container: MockNode = { tag: "root", children: [], parent: null };
    const EditorForMount = {
      ...SkillMessageEditor,
      ssrRender: undefined,
      render: () => h("div"),
    } as unknown as Component;

    const mountEditor = (disabled: boolean) =>
      renderer.createApp({
        render: () =>
          h(EditorForMount, {
            roomId: "room-1",
            channelId: "ch-1",
            modelValue: "",
            availableMembers: [],
            skills: [],
            availableSkills: [],
            id: "message-content",
            label: "消息内容",
            placeholder: "输入消息",
            clearLabel: "清空",
            removeLabel: "移除",
            disabled,
          }),
      });

    const imageFile = { name: "pic.png", type: "image/png", size: 128 } as File;
    const makeDragEvent = (types: string[], files: File[] = []) => {
      const dataTransfer = {
        types,
        files,
        dropEffect: "copy",
      };
      return {
        clientX: 10,
        clientY: 20,
        dataTransfer,
        preventDefault: vi.fn(),
      } as unknown as DragEvent & { preventDefault: ReturnType<typeof vi.fn> };
    };

    // Enabled editor: accepts Files dragover and handles image drop
    const enabledApp = mountEditor(false);
    enabledApp.provide(ssrContextKey, { modules: new Set() });
    enabledApp.use(createPinia());
    enabledApp.use(createAppI18n("zh-CN"));
    enabledApp.mount(container);

    const enabledDomEvents = capturedEditorOptions.latest?.editorProps?.handleDOMEvents;
    expect(enabledDomEvents?.dragover).toBeTypeOf("function");
    expect(enabledDomEvents?.drop).toBeTypeOf("function");

    const textDragOver = makeDragEvent(["text/plain"]);
    expect(enabledDomEvents!.dragover!({ composing: false }, textDragOver)).toBe(false);
    expect(textDragOver.preventDefault).not.toHaveBeenCalled();

    const fileDragOver = makeDragEvent(["Files"]);
    expect(enabledDomEvents!.dragover!({ composing: false }, fileDragOver)).toBe(true);
    expect(fileDragOver.preventDefault).toHaveBeenCalledOnce();
    expect(fileDragOver.dataTransfer!.dropEffect).toBe("copy");

    const enabledPosAtCoords = vi.fn(() => ({ pos: 3 }));
    const enabledDrop = makeDragEvent(["Files"], [imageFile]);
    const enabledView = { composing: false, posAtCoords: enabledPosAtCoords };
    expect(enabledDomEvents!.drop!(enabledView, enabledDrop)).toBe(true);
    expect(enabledDrop.preventDefault).toHaveBeenCalledOnce();
    expect(enabledPosAtCoords).toHaveBeenCalledWith({ left: 10, top: 20 });
    expect(uploadAddMock).toHaveBeenCalledWith(enabledView, [imageFile], 3);

    // Composing view: prevents navigation and skips drop upload handling
    uploadAddMock.mockReset();
    const composingDragOver = makeDragEvent(["Files"]);
    expect(enabledDomEvents!.dragover!({ composing: true }, composingDragOver)).toBe(true);
    expect(composingDragOver.preventDefault).toHaveBeenCalledOnce();
    expect(composingDragOver.dataTransfer!.dropEffect).toBe("none");

    const composingPosAtCoords = vi.fn(() => ({ pos: 1 }));
    const composingDrop = makeDragEvent(["Files"], [imageFile]);
    expect(
      enabledDomEvents!.drop!(
        { composing: true, posAtCoords: composingPosAtCoords },
        composingDrop,
      ),
    ).toBe(true);
    expect(composingDrop.preventDefault).toHaveBeenCalledOnce();
    expect(composingPosAtCoords).not.toHaveBeenCalled();
    expect(uploadAddMock).not.toHaveBeenCalled();
    enabledApp.unmount();

    // Disabled editor: prevents navigation, shows dropEffect="none", and ignores image drop
    const disabledApp = mountEditor(true);
    disabledApp.provide(ssrContextKey, { modules: new Set() });
    disabledApp.use(createPinia());
    disabledApp.use(createAppI18n("zh-CN"));
    disabledApp.mount(container);

    const disabledDomEvents = capturedEditorOptions.latest?.editorProps?.handleDOMEvents;
    const disabledDragOver = makeDragEvent(["Files"]);
    expect(disabledDomEvents!.dragover!({ composing: false }, disabledDragOver)).toBe(true);
    expect(disabledDragOver.preventDefault).toHaveBeenCalledOnce();
    expect(disabledDragOver.dataTransfer!.dropEffect).toBe("none");

    const disabledPosAtCoords = vi.fn(() => ({ pos: 1 }));
    const disabledDrop = makeDragEvent(["Files"], [imageFile]);
    expect(
      disabledDomEvents!.drop!(
        { composing: false, posAtCoords: disabledPosAtCoords },
        disabledDrop,
      ),
    ).toBe(true);
    expect(disabledDrop.preventDefault).toHaveBeenCalledOnce();
    expect(disabledPosAtCoords).not.toHaveBeenCalled();
    expect(uploadAddMock).not.toHaveBeenCalled();
    disabledApp.unmount();
  });
});

describe("Mobile header, composer send, task create, and popup layout contracts", () => {
  async function renderHeader(options: {
    mobile: boolean;
    activeMainTab: "chat" | "tasks";
    searchExpanded: boolean;
  }): Promise<string> {
    const app = createSSRApp({
      render: () =>
        h(
          TabsRoot,
          { modelValue: options.activeMainTab },
          {
            default: () =>
              h(RoomConversationHeader, {
                mobile: options.mobile,
                activeMainTab: options.activeMainTab,
                searchExpanded: options.searchExpanded,
                searchActive: false,
                searchResultsOpen: false,
                searchLoading: false,
                searchResultCount: 0,
                searchHasMore: false,
                searchActiveIndex: -1,
                searchText: "",
                searchDisabled: false,
                drawerOpen: false,
                isArchivedChannel: false,
                taskCreateDisabled: false,
              }),
          },
        ),
    });
    app.use(createAppI18n("zh-CN"));
    return renderToString(app);
  }

  it("toggles is-search-expanded on RoomConversationHeader only when chat search is expanded and keeps mobile task-create button", async () => {
    const collapsedChatHtml = await renderHeader({
      mobile: true,
      activeMainTab: "chat",
      searchExpanded: false,
    });
    expect(collapsedChatHtml).not.toContain("is-search-expanded");
    expect(collapsedChatHtml).toContain("search-toggle");
    expect(collapsedChatHtml).toContain("details-toggle");
    expect(collapsedChatHtml).not.toContain("conversation-search-actions");

    const expandedChatHtml = await renderHeader({
      mobile: true,
      activeMainTab: "chat",
      searchExpanded: true,
    });
    expect(expandedChatHtml).toContain("is-search-expanded");
    expect(expandedChatHtml).toContain("conversation-search-actions");

    const mobileTasksHtml = await renderHeader({
      mobile: true,
      activeMainTab: "tasks",
      searchExpanded: false,
    });
    expect(mobileTasksHtml).not.toContain("is-search-expanded");
    expect(mobileTasksHtml).toContain("task-create-toggle");
    expect(mobileTasksHtml).toContain("details-toggle");
  });

  it("keeps mobile send trigger and task create toggle visible and enforces mobile header/touch target CSS rules", () => {
    const css = readFileSync(
      resolve(process.cwd(), "src/domains/room/room-responsive.css"),
      "utf-8",
    );
    expect(css).not.toMatch(/\.composer-send-trigger\s*\{[^}]*display:\s*none/);
    expect(css).not.toMatch(/\.task-create-toggle\s*\{[^}]*display:\s*none/);
    expect(css).toContain(".conversation-heading.is-search-expanded");
    expect(css).toMatch(/\.conversation-tab\s*\{[^}]*min-height:\s*36px/);
    expect(css).toMatch(
      /\.room-workbench\s+\.message-actions\s+\.icon-button\s*\{[^}]*min-width:\s*32px/,
    );
    expect(css).toMatch(/\.message-actions\s*\{[^}]*gap:\s*4px/);
  });

  it("anchors ComposerAutocompletePopup above composer-body so it clears member routing chips", () => {
    const composerSrc = readFileSync(
      resolve(process.cwd(), "src/domains/room/RoomComposer.vue"),
      "utf-8",
    );
    const popupSrc = readFileSync(
      resolve(process.cwd(), "src/domains/room/ComposerAutocompletePopup.vue"),
      "utf-8",
    );
    // Popup lives outside .capability-input so absolute positioning anchors to .composer-body
    expect(composerSrc).toMatch(/\.composer-body\s*\{[^}]*position:\s*relative/);
    expect(composerSrc).not.toMatch(/\.capability-input\s*\{[^}]*position:\s*relative/);
    expect(composerSrc).toMatch(/<\/div>\s*<ComposerAutocompletePopup[\s\S]*?<\/div>\s*<\/form>/);
    expect(popupSrc).toContain("bottom: calc(100% + 10px);");
  });

  it("removes deep watchers from SkillMessageEditor and removes panel remount keys from RoomPage/RoomComposer", () => {
    const editorSrc = readFileSync(
      resolve(process.cwd(), "src/domains/room/SkillMessageEditor.vue"),
      "utf-8",
    );
    const composerSrc = readFileSync(
      resolve(process.cwd(), "src/domains/room/RoomComposer.vue"),
      "utf-8",
    );
    const roomPageSrc = readFileSync(
      resolve(process.cwd(), "src/domains/room/RoomPage.vue"),
      "utf-8",
    );

    expect(editorSrc).not.toContain("deep: true");
    expect(editorSrc).toContain('!nodeSource(tr.doc).includes("[")');
    expect(composerSrc).not.toMatch(/<SkillMessageEditor[^>]*:key=/);
    expect(composerSrc).toContain("sessionsById");
    expect(roomPageSrc).not.toMatch(/<RoomComposer[\s\S]{0,120}:key=/);
    expect(roomPageSrc).not.toMatch(/<MemberPanel[\s\S]{0,120}:key=/);
    expect(roomPageSrc).not.toMatch(/<TaskPanel[\s\S]{0,120}:key=/);
  });
});
