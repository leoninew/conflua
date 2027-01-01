<template>
  <div class="ws-monaco-host">
    <div v-if="loading" class="ws-monaco-overlay">
      <LoaderCircle class="ws-spin" :size="16" aria-hidden="true" />
      <span>{{ t("workspace.stage.loadingEditor") }}</span>
    </div>
    <div v-else-if="loadError" class="ws-monaco-overlay is-error">
      <span>{{ t("workspace.stage.loadEditorError") }}</span>
    </div>
    <div ref="containerRef" class="ws-monaco-container" />
  </div>
</template>

<script setup lang="ts">
  import { LoaderCircle } from "@lucide/vue";
  import type * as Monaco from "monaco-editor";
  import { onBeforeUnmount, onMounted, ref, watch } from "vue";

  import { registerMonacoContextActions, resolveMonacoActionText } from "./monacoContextActions";
  import { createReadOnlyEditorOptions, loadMonaco, observeMonacoTheme } from "./monacoLoader";
  import type { MonacoModule } from "./monacoLoader";
  import { useWorkspaceText } from "./workspaceI18n";

  const props = withDefaults(
    defineProps<{
      cacheKey?: string;
      content: string;
      language?: string;
      path?: string;
      line?: number;
      column?: number;
      mobile?: boolean;
      wordWrap?: boolean;
      canQuoteToChat?: boolean;
      canOpenExternalIde?: boolean;
      externalIdeLabel?: string;
    }>(),
    {
      cacheKey: "",
      language: "plaintext",
      path: "",
      line: undefined,
      column: undefined,
      mobile: false,
      wordWrap: false,
      canQuoteToChat: true,
      canOpenExternalIde: false,
      externalIdeLabel: "",
    },
  );

  const emit = defineEmits<{
    (e: "quote-location", location: string): void;
    (e: "open-external-at-line", payload: { line: number; column: number }): void;
  }>();

  const t = useWorkspaceText();
  const containerRef = ref<HTMLElement | null>(null);
  const loading = ref(true);
  const loadError = ref<unknown>(null);

  const MAX_MODEL_CACHE_SIZE = 10;

  type CachedEditorModel = {
    model: Monaco.editor.ITextModel;
    language: string;
    viewState: Monaco.editor.ICodeEditorViewState | null;
  };

  let monaco: MonacoModule | null = null;
  let editor: Monaco.editor.IStandaloneCodeEditor | null = null;
  let model: Monaco.editor.ITextModel | null = null;
  let activeCacheKey: string | null = null;
  const modelCache = new Map<string, CachedEditorModel>();
  let decorations: Monaco.editor.IEditorDecorationsCollection | null = null;
  let actionDisposables: Monaco.IDisposable[] = [];
  let stopThemeObserver: (() => void) | null = null;
  let unmounted = false;

  function disposeContextActions(): void {
    for (const disposable of actionDisposables) {
      disposable.dispose();
    }
    actionDisposables = [];
  }

  function syncContextActions(): void {
    disposeContextActions();
    if (!editor || props.mobile || !props.path || typeof editor.addAction !== "function") {
      return;
    }
    actionDisposables = registerMonacoContextActions(editor, {
      path: props.path,
      canQuoteToChat: props.canQuoteToChat,
      canOpenExternalIde: props.canOpenExternalIde,
      externalIdeLabel: props.externalIdeLabel,
      translate: t,
      onQuoteLocation: (location) => emit("quote-location", location),
      onOpenExternalIde: (payload) => emit("open-external-at-line", payload),
    });
  }

  function resolveCacheKey(): string {
    return props.cacheKey || props.path || `__anonymous__:${props.language || "plaintext"}`;
  }

  function touchCacheEntry(key: string, entry: CachedEditorModel): void {
    modelCache.delete(key);
    modelCache.set(key, entry);
  }

  function evictOverflowModels(protectedKey: string): void {
    while (modelCache.size > MAX_MODEL_CACHE_SIZE) {
      let victimKey: string | null = null;
      for (const candidateKey of modelCache.keys()) {
        if (candidateKey !== protectedKey) {
          victimKey = candidateKey;
          break;
        }
      }
      if (victimKey === null) {
        break;
      }
      const victim = modelCache.get(victimKey);
      modelCache.delete(victimKey);
      victim?.model.dispose();
    }
  }

  function saveCurrentViewState(): void {
    if (!editor || activeCacheKey === null) {
      return;
    }
    const currentEntry = modelCache.get(activeCacheKey);
    if (currentEntry && currentEntry.model === model) {
      currentEntry.viewState = editor.saveViewState();
    }
  }

  function applyLineTarget(line?: number, column?: number): void {
    if (!editor || !monaco || !model) {
      return;
    }
    if (!line || line < 1) {
      decorations?.clear();
      return;
    }
    const maxLine = Math.max(1, model.getLineCount());
    const clampedLine = Math.min(Math.max(1, Math.floor(line)), maxLine);
    const clampedColumn = Math.max(1, Math.floor(column ?? 1));
    editor.setPosition({ lineNumber: clampedLine, column: clampedColumn });
    editor.revealLineInCenter(clampedLine);
    const range = new monaco.Range(clampedLine, 1, clampedLine, 1);
    const next = [
      {
        range,
        options: {
          isWholeLine: true,
          className: "ws-monaco-highlight-line",
        },
      },
    ];
    if (decorations) {
      decorations.set(next);
    } else {
      decorations = editor.createDecorationsCollection(next);
    }
  }

  function syncModel(): void {
    if (!monaco || !editor) {
      return;
    }
    const nextKey = resolveCacheKey();
    const nextLang = props.language || "plaintext";
    const switchingKey = activeCacheKey !== nextKey;
    if (switchingKey) {
      saveCurrentViewState();
    }

    const cached = modelCache.get(nextKey);
    if (cached) {
      if (cached.model.getValue() !== props.content) {
        cached.model.setValue(props.content);
      }
      if (cached.language !== nextLang) {
        monaco.editor.setModelLanguage(cached.model, nextLang);
        cached.language = nextLang;
      }
      touchCacheEntry(nextKey, cached);
      if (model !== cached.model) {
        model = cached.model;
        activeCacheKey = nextKey;
        editor.setModel(cached.model);
        if (!props.line || props.line < 1) {
          if (cached.viewState) {
            editor.restoreViewState(cached.viewState);
          } else {
            editor.setScrollTop(0);
            editor.setScrollLeft(0);
          }
        }
      }
      applyLineTarget(props.line, props.column);
      return;
    }

    const nextModel = monaco.editor.createModel(props.content, nextLang);
    const nextEntry: CachedEditorModel = {
      model: nextModel,
      language: nextLang,
      viewState: null,
    };
    touchCacheEntry(nextKey, nextEntry);
    model = nextModel;
    activeCacheKey = nextKey;
    editor.setModel(nextModel);
    evictOverflowModels(nextKey);
    if (!props.line || props.line < 1) {
      editor.setScrollTop(0);
      editor.setScrollLeft(0);
    }
    applyLineTarget(props.line, props.column);
  }

  function buildViewOptions() {
    return createReadOnlyEditorOptions(undefined, {
      mobile: props.mobile,
      wordWrap: props.wordWrap ? "on" : "off",
    });
  }

  function applyViewOptions(): void {
    if (!editor) {
      return;
    }
    const next = buildViewOptions();
    editor.updateOptions({
      domReadOnly: next.domReadOnly,
      fontSize: next.fontSize,
      lineHeight: next.lineHeight,
      lineNumbersMinChars: next.lineNumbersMinChars,
      glyphMargin: next.glyphMargin,
      folding: next.folding,
      overviewRulerLanes: next.overviewRulerLanes,
      hideCursorInOverviewRuler: next.hideCursorInOverviewRuler,
      contextmenu: next.contextmenu,
      wordWrap: next.wordWrap,
      padding: next.padding,
      scrollbar: next.scrollbar,
    });
  }

  async function initEditor(): Promise<void> {
    if (!containerRef.value) {
      return;
    }
    loading.value = true;
    loadError.value = null;
    try {
      const mod = await loadMonaco();
      if (unmounted || !containerRef.value) {
        return;
      }
      monaco = mod;
      const initialKey = resolveCacheKey();
      const initialLang = props.language || "plaintext";
      model = mod.editor.createModel(props.content, initialLang);
      activeCacheKey = initialKey;
      touchCacheEntry(initialKey, {
        model,
        language: initialLang,
        viewState: null,
      });
      editor = mod.editor.create(containerRef.value, {
        ...buildViewOptions(),
        model,
      });
      syncContextActions();
      stopThemeObserver = observeMonacoTheme(mod);
      applyLineTarget(props.line, props.column);
    } catch (error) {
      if (!unmounted) {
        loadError.value = error;
      }
    } finally {
      if (!unmounted) {
        loading.value = false;
      }
    }
  }

  function revealLine(line: number, column = 1): void {
    applyLineTarget(line, column);
    editor?.focus();
  }

  function focus(): void {
    editor?.focus();
  }

  watch(
    () => [props.content, props.language, props.path, props.cacheKey] as const,
    () => {
      syncModel();
    },
  );

  watch(
    () => [props.line, props.column] as const,
    ([line, column]) => {
      applyLineTarget(line, column);
    },
  );

  watch(
    () => [props.mobile, props.wordWrap] as const,
    () => {
      applyViewOptions();
    },
  );

  watch(
    () =>
      [
        props.path,
        props.mobile,
        props.canQuoteToChat,
        props.canOpenExternalIde,
        props.externalIdeLabel,
        resolveMonacoActionText(t, "workspace.monaco.copyPathAndLine"),
        resolveMonacoActionText(t, "workspace.monaco.quoteLocation"),
        resolveMonacoActionText(t, "workspace.monaco.openExternalIdeAtLine"),
      ] as const,
    () => {
      syncContextActions();
    },
  );

  onMounted(() => {
    void initEditor();
  });

  onBeforeUnmount(() => {
    unmounted = true;
    disposeContextActions();
    stopThemeObserver?.();
    stopThemeObserver = null;
    decorations?.clear();
    decorations = null;
    editor?.setModel(null);
    editor?.dispose();
    editor = null;
    const disposedModels = new Set<Monaco.editor.ITextModel>();
    for (const entry of modelCache.values()) {
      entry.model.dispose();
      disposedModels.add(entry.model);
    }
    modelCache.clear();
    if (model && !disposedModels.has(model)) {
      model.dispose();
    }
    model = null;
    activeCacheKey = null;
  });

  defineExpose({ revealLine, focus });
</script>

<style scoped>
  .ws-monaco-host {
    position: relative;
    flex: 1 1 0;
    min-width: 0;
    min-height: 0;
    width: 100%;
    height: 100%;
    overflow: hidden;
    background: hsl(var(--card));
  }

  .ws-monaco-container {
    width: 100%;
    height: 100%;
  }

  .ws-monaco-overlay {
    position: absolute;
    inset: 0;
    z-index: 2;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    background: hsl(var(--card));
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
  }

  .ws-monaco-overlay.is-error {
    color: hsl(var(--destructive));
  }

  .ws-monaco-host :deep(.ws-monaco-highlight-line) {
    background: hsl(var(--primary) / 0.14);
  }

  .ws-spin {
    animation: ws-spin 800ms linear infinite;
  }

  @keyframes ws-spin {
    to {
      transform: rotate(360deg);
    }
  }
</style>
