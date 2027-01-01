import type * as Monaco from "monaco-editor";
import { afterEach, describe, expect, it, vi } from "vitest";
import { createRenderer, h, nextTick, ref, ssrContextKey, type Component } from "vue";

import {
  MONACO_ACTION_COPY_PATH_AND_LINE,
  MONACO_ACTION_OPEN_EXTERNAL_IDE,
  MONACO_ACTION_QUOTE_LOCATION,
  MONACO_CONFLUA_CONTEXT_GROUP,
  formatMonacoLocationReference,
  registerMonacoContextActions,
  resolveMonacoCursorTarget,
} from "@/domains/workspace/monacoContextActions";
import { setMonacoLoaderForTest, type MonacoModule } from "@/domains/workspace/monacoLoader";
import WorkspaceDiffView from "@/domains/workspace/WorkspaceDiffView.vue";
import WorkspaceMonacoEditor from "@/domains/workspace/WorkspaceMonacoEditor.vue";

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

function createMockActionEditor(options?: {
  selection?: {
    startLineNumber: number;
    startColumn: number;
    endLineNumber: number;
    endColumn: number;
  } | null;
  position?: { lineNumber: number; column: number } | null;
}) {
  const registered = new Map<
    string,
    { descriptor: Monaco.editor.IActionDescriptor; disposed: boolean }
  >();
  const disposeSpies: Array<ReturnType<typeof vi.fn>> = [];

  const editor = {
    addAction: vi.fn((descriptor: Monaco.editor.IActionDescriptor) => {
      const entry = { descriptor, disposed: false };
      registered.set(descriptor.id, entry);
      const dispose = vi.fn(() => {
        entry.disposed = true;
        if (registered.get(descriptor.id) === entry) {
          registered.delete(descriptor.id);
        }
      });
      disposeSpies.push(dispose);
      return { dispose };
    }),
    getSelection: vi.fn(() => options?.selection ?? null),
    getPosition: vi.fn(() => options?.position ?? null),
    setModel: vi.fn(),
    setPosition: vi.fn(),
    revealLineInCenter: vi.fn(),
    setScrollTop: vi.fn(),
    setScrollLeft: vi.fn(),
    saveViewState: vi.fn(() => null),
    restoreViewState: vi.fn(),
    updateOptions: vi.fn(),
    createDecorationsCollection: vi.fn(() => ({ set: vi.fn(), clear: vi.fn() })),
    focus: vi.fn(),
    dispose: vi.fn(),
  };

  return { editor, registered, disposeSpies };
}

function createFakeMonacoModule(
  codeEditor: ReturnType<typeof createMockActionEditor>["editor"],
  originalEditor: ReturnType<typeof createMockActionEditor>["editor"],
  modifiedEditor: ReturnType<typeof createMockActionEditor>["editor"],
): MonacoModule {
  const createModel = (value: string) => {
    let text = value;
    return {
      getValue: () => text,
      setValue: (next: string) => {
        text = next;
      },
      getLineCount: () => text.split("\n").length,
      dispose: vi.fn(),
    };
  };
  return {
    Range: class {
      constructor(
        public startLineNumber: number,
        public startColumn: number,
        public endLineNumber: number,
        public endColumn: number,
      ) {}
    },
    editor: {
      defineTheme: vi.fn(),
      setTheme: vi.fn(),
      setModelLanguage: vi.fn(),
      createModel: vi.fn((content: string) => createModel(content)),
      create: vi.fn(() => codeEditor),
      createDiffEditor: vi.fn(() => ({
        setModel: vi.fn(),
        updateOptions: vi.fn(),
        onDidUpdateDiff: vi.fn(() => ({ dispose: vi.fn() })),
        getLineChanges: vi.fn(() => []),
        getOriginalEditor: () => originalEditor,
        getModifiedEditor: () => modifiedEditor,
        dispose: vi.fn(),
      })),
    },
  } as unknown as MonacoModule;
}

async function flushMicrotasks(): Promise<void> {
  await Promise.resolve();
  await Promise.resolve();
  await nextTick();
  await Promise.resolve();
  await nextTick();
}

describe("monacoContextActions", () => {
  afterEach(() => {
    setMonacoLoaderForTest(null);
  });

  it("formats single-line, multi-line, trailing-column-1, reversed, and fallback locations", () => {
    expect(
      formatMonacoLocationReference(
        "./src\\main.rs",
        { startLineNumber: 10, startColumn: 1, endLineNumber: 20, endColumn: 5 },
        null,
      ),
    ).toBe("src/main.rs#L10-L20");
    // Selection ending at column 1 trims the untouched trailing line.
    expect(
      formatMonacoLocationReference(
        "src/main.rs",
        { startLineNumber: 10, startColumn: 1, endLineNumber: 15, endColumn: 1 },
        null,
      ),
    ).toBe("src/main.rs#L10-L14");
    expect(
      formatMonacoLocationReference(
        "src/main.rs",
        { startLineNumber: 10, startColumn: 1, endLineNumber: 11, endColumn: 1 },
        null,
      ),
    ).toBe("src/main.rs:10");
    expect(
      formatMonacoLocationReference(
        "src/main.rs",
        { startLineNumber: 20, startColumn: 4, endLineNumber: 12, endColumn: 2 },
        null,
      ),
    ).toBe("src/main.rs#L12-L20");
    expect(
      formatMonacoLocationReference(
        "src/main.rs",
        { startLineNumber: 42, startColumn: 3, endLineNumber: 42, endColumn: 9 },
        { lineNumber: 42, column: 9 },
      ),
    ).toBe("src/main.rs:42");
    expect(formatMonacoLocationReference("src/main.rs", null, { lineNumber: 7, column: 3 })).toBe(
      "src/main.rs:7",
    );
    expect(formatMonacoLocationReference("src/main.rs", null, null)).toBe("src/main.rs");
    expect(formatMonacoLocationReference("   ", null, { lineNumber: 1, column: 1 })).toBe("");
  });

  it("resolves cursor targets safely with fallback to line 1 column 1", () => {
    expect(
      resolveMonacoCursorTarget({
        getPosition: () => ({ lineNumber: 18, column: 6 }),
      }),
    ).toEqual({ line: 18, column: 6 });
    expect(
      resolveMonacoCursorTarget({
        getPosition: () => null,
        getSelection: () => ({
          startLineNumber: 5,
          startColumn: 2,
          endLineNumber: 9,
          endColumn: 1,
        }),
      }),
    ).toEqual({ line: 5, column: 2 });
    expect(resolveMonacoCursorTarget({})).toEqual({ line: 1, column: 1 });
  });

  it("registers read-only Conflua actions in 9_conflua group, invokes callbacks, and honors gating", async () => {
    const mock = createMockActionEditor({
      selection: { startLineNumber: 12, startColumn: 1, endLineNumber: 16, endColumn: 1 },
      position: { lineNumber: 16, column: 4 },
    });
    const onCopyLocation = vi.fn();
    const onQuoteLocation = vi.fn();
    const onOpenExternalIde = vi.fn();

    const disposables = registerMonacoContextActions(mock.editor, {
      path: "src/app.ts",
      canQuoteToChat: true,
      canOpenExternalIde: true,
      externalIdeLabel: "Open in VS Code",
      translate: (key) => (key === "workspace.monaco.copyPathAndLine" ? "复制路径与行号" : key),
      onCopyLocation,
      onQuoteLocation,
      onOpenExternalIde,
    });

    expect(disposables).toHaveLength(3);
    expect(Array.from(mock.registered.keys())).toEqual([
      MONACO_ACTION_COPY_PATH_AND_LINE,
      MONACO_ACTION_QUOTE_LOCATION,
      MONACO_ACTION_OPEN_EXTERNAL_IDE,
    ]);

    for (const { descriptor } of mock.registered.values()) {
      expect(descriptor.contextMenuGroupId).toBe(MONACO_CONFLUA_CONTEXT_GROUP);
    }
    expect(mock.registered.get(MONACO_ACTION_COPY_PATH_AND_LINE)?.descriptor.label).toBe(
      "复制路径与行号",
    );
    expect(mock.registered.get(MONACO_ACTION_QUOTE_LOCATION)?.descriptor.label).toBe(
      "Quote location in chat",
    );
    expect(mock.registered.get(MONACO_ACTION_OPEN_EXTERNAL_IDE)?.descriptor.label).toBe(
      "Open in VS Code",
    );

    await mock.registered
      .get(MONACO_ACTION_COPY_PATH_AND_LINE)
      ?.descriptor.run(mock.editor as unknown as Monaco.editor.ICodeEditor);
    expect(onCopyLocation).toHaveBeenCalledWith("src/app.ts#L12-L15");

    await mock.registered
      .get(MONACO_ACTION_QUOTE_LOCATION)
      ?.descriptor.run(mock.editor as unknown as Monaco.editor.ICodeEditor);
    // Unquoted location prevents double backtick wrapping in RoomPage.handleQuoteWorkspacePath.
    expect(onQuoteLocation).toHaveBeenCalledWith("src/app.ts#L12-L15");

    await mock.registered
      .get(MONACO_ACTION_OPEN_EXTERNAL_IDE)
      ?.descriptor.run(mock.editor as unknown as Monaco.editor.ICodeEditor);
    expect(onOpenExternalIde).toHaveBeenCalledWith({ line: 16, column: 4 });

    for (const disposable of disposables) {
      disposable.dispose();
    }
    expect(mock.registered.size).toBe(0);

    // Remote / archived gating omits quote and external IDE actions.
    const restricted = createMockActionEditor();
    const restrictedDisposables = registerMonacoContextActions(restricted.editor, {
      path: "src/app.ts",
      canQuoteToChat: false,
      canOpenExternalIde: false,
    });
    expect(restrictedDisposables).toHaveLength(1);
    expect(Array.from(restricted.registered.keys())).toEqual([MONACO_ACTION_COPY_PATH_AND_LINE]);
  });

  it("disposes previous WorkspaceMonacoEditor actions on prop updates and unmount, and skips mobile", async () => {
    const codeMock = createMockActionEditor({ position: { lineNumber: 9, column: 2 } });
    const origMock = createMockActionEditor();
    const modMock = createMockActionEditor();
    setMonacoLoaderForTest(async () =>
      createFakeMonacoModule(codeMock.editor, origMock.editor, modMock.editor),
    );

    const pathRef = ref("src/a.ts");
    const mobileRef = ref(false);
    const canExternalRef = ref(true);
    const quoteSpy = vi.fn();
    const externalSpy = vi.fn();

    const renderer = createMockRenderer();
    const container: MockNode = { tag: "root", props: {}, parent: null, children: [] };
    const MonacoMount = {
      ...WorkspaceMonacoEditor,
      ssrRender: undefined,
      render() {
        return h("div", { ref: "containerRef" });
      },
    };
    const app = renderer.createApp({
      setup: () => () =>
        h(MonacoMount as Component, {
          content: "hello\nworld",
          path: pathRef.value,
          mobile: mobileRef.value,
          canQuoteToChat: true,
          canOpenExternalIde: canExternalRef.value,
          onQuoteLocation: quoteSpy,
          onOpenExternalAtLine: externalSpy,
        }),
    });
    app.provide(ssrContextKey, { modules: new Set() });
    app.mount(container);
    await flushMicrotasks();

    expect(codeMock.editor.addAction).toHaveBeenCalledTimes(3);
    expect(codeMock.registered.size).toBe(3);
    const initialDisposes = [...codeMock.disposeSpies];

    await codeMock.registered
      .get(MONACO_ACTION_QUOTE_LOCATION)
      ?.descriptor.run(codeMock.editor as unknown as Monaco.editor.ICodeEditor);
    expect(quoteSpy).toHaveBeenCalledWith("src/a.ts:9");

    await codeMock.registered
      .get(MONACO_ACTION_OPEN_EXTERNAL_IDE)
      ?.descriptor.run(codeMock.editor as unknown as Monaco.editor.ICodeEditor);
    expect(externalSpy).toHaveBeenCalledWith({ line: 9, column: 2 });

    // Switching path and disabling external IDE must dispose prior handles before re-registering.
    pathRef.value = "src/b.ts";
    canExternalRef.value = false;
    await nextTick();

    for (const spy of initialDisposes) {
      expect(spy).toHaveBeenCalledTimes(1);
    }
    expect(codeMock.registered.size).toBe(2);
    expect(codeMock.registered.has(MONACO_ACTION_OPEN_EXTERNAL_IDE)).toBe(false);

    // Switching to mobile clears all Conflua actions.
    mobileRef.value = true;
    await nextTick();
    expect(codeMock.registered.size).toBe(0);

    // Switching back to desktop re-registers and unmount disposes 100%.
    mobileRef.value = false;
    await nextTick();
    expect(codeMock.registered.size).toBe(2);

    app.unmount();
    expect(codeMock.registered.size).toBe(0);
  });

  it("registers DiffView actions on both panes and hides external IDE when modifiedExists is false", async () => {
    const codeMock = createMockActionEditor();
    const origMock = createMockActionEditor({ position: { lineNumber: 3, column: 1 } });
    const modMock = createMockActionEditor({ position: { lineNumber: 8, column: 5 } });
    setMonacoLoaderForTest(async () =>
      createFakeMonacoModule(codeMock.editor, origMock.editor, modMock.editor),
    );

    const modifiedExistsRef = ref(true);
    const quoteSpy = vi.fn();
    const externalSpy = vi.fn();

    const renderer = createMockRenderer();
    const container: MockNode = { tag: "root", props: {}, parent: null, children: [] };
    const DiffMount = {
      ...WorkspaceDiffView,
      ssrRender: undefined,
      render() {
        return h("div", { ref: "containerRef" });
      },
    };
    const app = renderer.createApp({
      setup: () => () =>
        h(DiffMount as Component, {
          originalContent: "a\nb",
          modifiedContent: "a\nc",
          path: "src/diff.ts",
          modifiedExists: modifiedExistsRef.value,
          canQuoteToChat: true,
          canOpenExternalIde: true,
          onQuoteLocation: quoteSpy,
          onOpenExternalAtLine: externalSpy,
        }),
    });
    app.provide(ssrContextKey, { modules: new Set() });
    app.mount(container);
    await flushMicrotasks();

    expect(modMock.registered.size).toBe(3);
    expect(origMock.registered.size).toBe(2);
    expect(origMock.registered.has(MONACO_ACTION_OPEN_EXTERNAL_IDE)).toBe(false);

    await modMock.registered
      .get(MONACO_ACTION_OPEN_EXTERNAL_IDE)
      ?.descriptor.run(modMock.editor as unknown as Monaco.editor.ICodeEditor);
    expect(externalSpy).toHaveBeenCalledWith({ line: 8, column: 5 });

    modifiedExistsRef.value = false;
    await nextTick();
    expect(modMock.registered.size).toBe(2);
    expect(modMock.registered.has(MONACO_ACTION_OPEN_EXTERNAL_IDE)).toBe(false);
    expect(origMock.registered.size).toBe(2);

    app.unmount();
    expect(modMock.registered.size).toBe(0);
    expect(origMock.registered.size).toBe(0);
  });
});
