import type * as Monaco from "monaco-editor";

import { readDocumentResolvedTheme } from "@/services/terminal/terminalTheme";
import type { ResolvedTheme } from "@/theme";

export type MonacoModule = typeof Monaco;
export type MonacoThemeName = "conflua-light" | "conflua-dark";

export type MonacoReadOnlyViewOptions = {
  mobile?: boolean;
  wordWrap?: "on" | "off";
};

type MonacoLoaderFn = () => Promise<MonacoModule>;

let cachedModule: MonacoModule | null = null;
let loadingPromise: Promise<MonacoModule> | null = null;
let themesRegistered = false;
let customLoader: MonacoLoaderFn | null = null;

export const MONACO_THEME_LIGHT = "conflua-light" as const;
export const MONACO_THEME_DARK = "conflua-dark" as const;

export function resolveMonacoThemeName(
  theme: ResolvedTheme = readDocumentResolvedTheme(),
): MonacoThemeName {
  return theme === "dark" ? MONACO_THEME_DARK : MONACO_THEME_LIGHT;
}

export function buildMonacoThemeDefinitions(): Record<
  MonacoThemeName,
  Monaco.editor.IStandaloneThemeData
> {
  return {
    [MONACO_THEME_LIGHT]: {
      base: "vs",
      inherit: true,
      rules: [
        { token: "comment", foreground: "6a737d", fontStyle: "italic" },
        { token: "string", foreground: "0a6e31" },
        { token: "number", foreground: "0550ae" },
        { token: "keyword", foreground: "2563eb" },
        { token: "type", foreground: "7c3aed" },
        { token: "identifier", foreground: "0f172a" },
        { token: "delimiter", foreground: "475569" },
      ],
      colors: {
        "editor.background": "#ffffff",
        "editor.foreground": "#0f172a",
        "editor.lineHighlightBackground": "#f1f5f9",
        "editor.selectionBackground": "#dbeafe",
        "editor.inactiveSelectionBackground": "#e2e8f0",
        "editorLineNumber.foreground": "#94a3b8",
        "editorLineNumber.activeForeground": "#334155",
        "editorGutter.background": "#f8fafc",
        "editorIndentGuide.background": "#e2e8f0",
        "editorIndentGuide.activeBackground": "#cbd5e1",
        "editorWidget.background": "#ffffff",
        "editorWidget.border": "#e2e8f0",
        "diffEditor.insertedTextBackground": "#dcfce788",
        "diffEditor.insertedLineBackground": "#dcfce766",
        "diffEditor.removedTextBackground": "#fee2e299",
        "diffEditor.removedLineBackground": "#fee2e266",
        "scrollbarSlider.background": "#cbd5e180",
        "scrollbarSlider.hoverBackground": "#94a3b8aa",
      },
    },
    [MONACO_THEME_DARK]: {
      base: "vs-dark",
      inherit: true,
      rules: [
        { token: "comment", foreground: "8b949e", fontStyle: "italic" },
        { token: "string", foreground: "7ee787" },
        { token: "number", foreground: "79c0ff" },
        { token: "keyword", foreground: "60a5fa" },
        { token: "type", foreground: "d2a8ff" },
        { token: "identifier", foreground: "e6edf3" },
        { token: "delimiter", foreground: "94a3b8" },
      ],
      colors: {
        "editor.background": "#12161c",
        "editor.foreground": "#e6edf3",
        "editor.lineHighlightBackground": "#1c212b",
        "editor.selectionBackground": "#1e3a5f",
        "editor.inactiveSelectionBackground": "#1e293b",
        "editorLineNumber.foreground": "#64748b",
        "editorLineNumber.activeForeground": "#cbd5e1",
        "editorGutter.background": "#0f1115",
        "editorIndentGuide.background": "#1e293b",
        "editorIndentGuide.activeBackground": "#334155",
        "editorWidget.background": "#171b21",
        "editorWidget.border": "#2d3340",
        "diffEditor.insertedTextBackground": "#16653466",
        "diffEditor.insertedLineBackground": "#14532d4d",
        "diffEditor.removedTextBackground": "#991b1b66",
        "diffEditor.removedLineBackground": "#7f1d1d4d",
        "scrollbarSlider.background": "#33415580",
        "scrollbarSlider.hoverBackground": "#475569aa",
      },
    },
  };
}

export function registerConfluaMonacoThemes(monaco: MonacoModule): void {
  if (themesRegistered) {
    return;
  }
  const defs = buildMonacoThemeDefinitions();
  monaco.editor.defineTheme(MONACO_THEME_LIGHT, defs[MONACO_THEME_LIGHT]);
  monaco.editor.defineTheme(MONACO_THEME_DARK, defs[MONACO_THEME_DARK]);
  themesRegistered = true;
}

export async function loadMonaco(): Promise<MonacoModule> {
  if (cachedModule) {
    return cachedModule;
  }
  if (loadingPromise) {
    return loadingPromise;
  }
  loadingPromise = (async () => {
    try {
      if (customLoader) {
        const mod = await customLoader();
        registerConfluaMonacoThemes(mod);
        cachedModule = mod;
        return mod;
      }
      const runtime = await import("./monacoRuntime");
      runtime.configureMonacoWorkers();
      registerConfluaMonacoThemes(runtime.monaco);
      runtime.monaco.editor.setTheme(resolveMonacoThemeName());
      cachedModule = runtime.monaco;
      return runtime.monaco;
    } catch (error) {
      loadingPromise = null;
      throw error;
    }
  })();
  return loadingPromise;
}

export function createReadOnlyEditorOptions(
  theme: ResolvedTheme = readDocumentResolvedTheme(),
  options?: MonacoReadOnlyViewOptions,
): Monaco.editor.IStandaloneEditorConstructionOptions {
  const mobile = options?.mobile === true;
  const wordWrap = options?.wordWrap ?? "off";
  if (mobile) {
    return {
      readOnly: true,
      domReadOnly: true,
      theme: resolveMonacoThemeName(theme),
      automaticLayout: true,
      scrollBeyondLastLine: false,
      minimap: { enabled: false },
      glyphMargin: false,
      folding: false,
      overviewRulerLanes: 0,
      hideCursorInOverviewRuler: true,
      lineNumbers: "on",
      lineNumbersMinChars: 3,
      renderLineHighlight: "line",
      fontSize: 12,
      lineHeight: 20,
      fontFamily: "Cascadia Mono, Cascadia Code, Consolas, Liberation Mono, monospace",
      fontLigatures: false,
      wordWrap,
      contextmenu: false,
      find: {
        addExtraSpaceOnTop: false,
        seedSearchStringFromSelection: "selection",
      },
      padding: { top: 8, bottom: 16 },
      scrollbar: {
        verticalScrollbarSize: 6,
        horizontalScrollbarSize: 6,
      },
    };
  }
  return {
    readOnly: true,
    domReadOnly: false,
    theme: resolveMonacoThemeName(theme),
    automaticLayout: true,
    scrollBeyondLastLine: false,
    minimap: { enabled: false },
    folding: true,
    lineNumbers: "on",
    renderLineHighlight: "line",
    fontSize: 13,
    lineHeight: 21,
    fontFamily: "Cascadia Mono, Cascadia Code, Consolas, Liberation Mono, monospace",
    fontLigatures: false,
    wordWrap,
    contextmenu: true,
    find: {
      addExtraSpaceOnTop: false,
      seedSearchStringFromSelection: "selection",
    },
    padding: { top: 10, bottom: 16 },
    scrollbar: {
      verticalScrollbarSize: 10,
      horizontalScrollbarSize: 10,
    },
  };
}

export function createReadOnlyDiffOptions(
  theme: ResolvedTheme = readDocumentResolvedTheme(),
  renderSideBySide = true,
  options?: MonacoReadOnlyViewOptions,
): Monaco.editor.IStandaloneDiffEditorConstructionOptions {
  const mobile = options?.mobile === true;
  const wordWrap = options?.wordWrap ?? "off";
  if (mobile) {
    return {
      readOnly: true,
      originalEditable: false,
      domReadOnly: true,
      theme: resolveMonacoThemeName(theme),
      renderSideBySide: false,
      enableSplitViewResizing: false,
      hideUnchangedRegions: { enabled: true },
      automaticLayout: true,
      scrollBeyondLastLine: false,
      minimap: { enabled: false },
      glyphMargin: false,
      folding: false,
      overviewRulerLanes: 0,
      hideCursorInOverviewRuler: true,
      renderOverviewRuler: false,
      lineNumbers: "on",
      lineNumbersMinChars: 3,
      fontSize: 12,
      lineHeight: 20,
      fontFamily: "Cascadia Mono, Cascadia Code, Consolas, Liberation Mono, monospace",
      fontLigatures: false,
      wordWrap,
      contextmenu: false,
      renderIndicators: true,
      diffCodeLens: false,
      ignoreTrimWhitespace: false,
      padding: { top: 8, bottom: 16 },
      scrollbar: {
        verticalScrollbarSize: 6,
        horizontalScrollbarSize: 6,
      },
    };
  }
  return {
    readOnly: true,
    originalEditable: false,
    domReadOnly: false,
    theme: resolveMonacoThemeName(theme),
    renderSideBySide,
    enableSplitViewResizing: true,
    automaticLayout: true,
    scrollBeyondLastLine: false,
    minimap: { enabled: false },
    folding: true,
    renderOverviewRuler: true,
    lineNumbers: "on",
    fontSize: 13,
    lineHeight: 21,
    fontFamily: "Cascadia Mono, Cascadia Code, Consolas, Liberation Mono, monospace",
    fontLigatures: false,
    wordWrap,
    renderIndicators: true,
    diffCodeLens: false,
    ignoreTrimWhitespace: false,
    padding: { top: 10, bottom: 16 },
    scrollbar: {
      verticalScrollbarSize: 10,
      horizontalScrollbarSize: 10,
    },
  };
}

export function observeMonacoTheme(
  monaco: MonacoModule,
  onChange?: (themeName: MonacoThemeName, resolved: ResolvedTheme) => void,
): () => void {
  if (typeof document === "undefined" || typeof MutationObserver === "undefined") {
    return () => {};
  }
  const root = document.documentElement;
  let lastTheme = readDocumentResolvedTheme(root);

  const apply = () => {
    const next = readDocumentResolvedTheme(root);
    if (next === lastTheme) {
      return;
    }
    lastTheme = next;
    const themeName = resolveMonacoThemeName(next);
    monaco.editor.setTheme(themeName);
    onChange?.(themeName, next);
  };

  const observer = new MutationObserver(apply);
  observer.observe(root, {
    attributes: true,
    attributeFilter: ["data-theme", "class"],
  });

  return () => {
    observer.disconnect();
  };
}

export function setMonacoLoaderForTest(loader: MonacoLoaderFn | null): void {
  customLoader = loader;
  cachedModule = null;
  loadingPromise = null;
  themesRegistered = false;
}
