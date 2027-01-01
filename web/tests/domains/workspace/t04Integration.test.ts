import { createPinia, setActivePinia } from "pinia";
import { afterEach, describe, expect, it, vi } from "vitest";
import { createSSRApp, effectScope, h } from "vue";
import { renderToString } from "vue/server-renderer";

import ExternalEditorSettingsCard from "@/domains/settings/ExternalEditorSettingsCard.vue";
import WorkspaceEditorStage from "@/domains/workspace/WorkspaceEditorStage.vue";
import { useWorkspaceMultiRoot } from "@/domains/workspace/useWorkspaceMultiRoot";
import { WORKSPACE_I18N_KEYS } from "@/domains/workspace/workspaceI18n";
import { createAppI18n } from "@/i18n";
import en from "@/i18n/en";
import zhCN from "@/i18n/zh-CN";
import {
  formatExternalEditorLabel,
  openWorkspaceInEditor,
  resetDesktopShellUxForTest,
} from "@/services/desktopShellUx";
import {
  isEventInMonacoEditor,
  registerKeyboardShortcut,
  resetKeyboardShortcutsForTest,
} from "@/services/keyboardShortcuts";
import { usePreferencesStore } from "@/stores/preferences";

function getNestedValue(obj: Record<string, unknown>, path: string): unknown {
  return path.split(".").reduce<unknown>((current, key) => {
    if (current && typeof current === "object" && key in (current as Record<string, unknown>)) {
      return (current as Record<string, unknown>)[key];
    }
    return undefined;
  }, obj);
}

describe("T04 workspace integration", () => {
  afterEach(() => {
    resetKeyboardShortcutsForTest();
    resetDesktopShellUxForTest();
    vi.unstubAllGlobals();
  });

  it("includes every workspace.* i18n key in both zh-CN and en dictionaries", () => {
    for (const key of WORKSPACE_I18N_KEYS) {
      expect(getNestedValue(en as Record<string, unknown>, key), `en missing ${key}`).toBeTypeOf(
        "string",
      );
      expect(
        getNestedValue(zhCN as Record<string, unknown>, key),
        `zh-CN missing ${key}`,
      ).toBeTypeOf("string");
    }
  });

  it("exempts mod shortcuts when focus is inside .monaco-editor", () => {
    const monacoElement = {
      closest: (selector: string) => (selector === ".monaco-editor" ? {} : null),
    } as unknown as Element;
    const plainElement = {
      closest: () => null,
    } as unknown as Element;

    vi.stubGlobal("Element", class MockElement {});
    Object.setPrototypeOf(monacoElement, Element.prototype);
    Object.setPrototypeOf(plainElement, Element.prototype);

    expect(isEventInMonacoEditor({ target: monacoElement })).toBe(true);
    expect(isEventInMonacoEditor({ target: plainElement })).toBe(false);

    const listeners: Array<(event: KeyboardEvent) => void> = [];
    vi.stubGlobal("window", {
      matchMedia: () => ({ matches: false }),
      addEventListener: (_type: string, handler: (event: KeyboardEvent) => void) => {
        listeners.push(handler);
      },
      removeEventListener: vi.fn(),
    });
    vi.stubGlobal("document", {
      activeElement: monacoElement,
      querySelector: () => null,
    });
    vi.stubGlobal("navigator", { platform: "Win32", userAgent: "Windows" });

    const searchHandler = vi.fn();
    const tabHandler = vi.fn();
    const offSearch = registerKeyboardShortcut("search-messages", searchHandler);
    const offTab = registerKeyboardShortcut("switch-tab-chat", tabHandler);

    listeners[0]?.({
      code: "KeyF",
      key: "f",
      ctrlKey: true,
      metaKey: false,
      shiftKey: false,
      altKey: false,
      repeat: false,
      isComposing: false,
      keyCode: 0,
      target: monacoElement,
      preventDefault: vi.fn(),
      stopPropagation: vi.fn(),
    } as unknown as KeyboardEvent);
    expect(searchHandler).not.toHaveBeenCalled();

    listeners[0]?.({
      code: "Digit1",
      key: "1",
      ctrlKey: false,
      metaKey: false,
      shiftKey: false,
      altKey: true,
      repeat: false,
      isComposing: false,
      keyCode: 0,
      target: monacoElement,
      preventDefault: vi.fn(),
      stopPropagation: vi.fn(),
    } as unknown as KeyboardEvent);
    expect(tabHandler).toHaveBeenCalledOnce();

    offSearch();
    offTab();
  });

  it("formats external editor labels and blocks openWorkspaceInEditor outside local desktop shell", async () => {
    expect(formatExternalEditorLabel("vscode")).toBe("VS Code");
    expect(formatExternalEditorLabel("cursor")).toBe("Cursor");
    expect(formatExternalEditorLabel("windsurf")).toBe("Windsurf");
    expect(formatExternalEditorLabel("auto")).toBe("IDE");

    const result = await openWorkspaceInEditor({
      roomId: "room-1",
      rootId: "main",
      relativePath: "README.md",
      line: 10,
    });
    expect(result.status).toBe("unsupported");
  });

  it("renders guard card for empty truncated diff and banner for partial truncated diff", async () => {
    const scope = effectScope();
    const store = scope.run(() => useWorkspaceMultiRoot({ roomId: "room-1", autoLoad: false }))!;
    try {
      store.tabs.value = [
        {
          key: "main\0big.sql\0diff",
          rootId: "main",
          path: "big.sql",
          viewKind: "diff",
          name: "big.sql",
          loading: false,
          error: null,
          fileData: null,
          diffData: {
            rootId: "main",
            path: "big.sql",
            oldPath: null,
            status: "M",
            languageHint: "sql",
            originalExists: true,
            modifiedExists: true,
            originalContent: "",
            modifiedContent: "",
            isBinary: false,
            truncated: true,
            unifiedDiff: "",
          },
          requestSeq: 1,
        },
      ];
      store.activeTabKey.value = "main\0big.sql\0diff";

      const guardHtml = await renderToString(
        createSSRApp({
          render: () =>
            h(WorkspaceEditorStage, {
              workspace: store,
              showExternalIdeButton: true,
              externalIdeLabel: "VS Code",
            }),
        }),
      );
      expect(guardHtml).toContain("ws-guard-card");
      expect(guardHtml).toContain("VS Code");
      expect(guardHtml).not.toContain("ws-diff-host");

      store.tabs.value[0].diffData!.originalContent = "select 1;";
      store.tabs.value[0].diffData!.modifiedContent = "select 2;";
      const bannerHtml = await renderToString(
        createSSRApp({
          render: () => h(WorkspaceEditorStage, { workspace: store }),
        }),
      );
      expect(bannerHtml).toContain("ws-truncated-banner");
      expect(bannerHtml).toContain("ws-diff-host");
    } finally {
      scope.stop();
    }
  });

  it("renders ExternalEditorSettingsCard options and custom command input", async () => {
    const pinia = createPinia();
    setActivePinia(pinia);
    const prefs = usePreferencesStore(pinia);
    prefs.externalEditor = "custom";
    prefs.externalEditorCommand = "C:\\Tools\\Code.exe";

    const app = createSSRApp({
      render: () => h(ExternalEditorSettingsCard, { sectionId: "settings-external-editor" }),
    });
    app.use(pinia);
    app.use(createAppI18n("zh-CN"));
    const html = await renderToString(app);

    expect(html).toContain("外部编辑器");
    expect(html).toContain("自动探测");
    expect(html).toContain("VS Code");
    expect(html).toContain("Cursor");
    expect(html).toContain("Windsurf");
    expect(html).toContain("自定义");
    expect(html).toContain('data-field="externalEditorCommand"');
  });
});
