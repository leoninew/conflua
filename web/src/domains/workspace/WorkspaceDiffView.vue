<template>
  <div class="ws-diff-host">
    <div v-if="effectiveRenderSideBySide" class="ws-diff-panes-header">
      <div class="ws-diff-pane-label">
        <span>{{ originalHeading }}</span>
        <span v-if="displayFileLabel" class="ws-diff-pane-file">{{ displayFileLabel }}</span>
      </div>
      <div class="ws-diff-pane-label">
        <span>{{ modifiedHeading }}</span>
        <span v-if="displayFileLabel" class="ws-diff-pane-file">{{ displayFileLabel }}</span>
      </div>
    </div>

    <div class="ws-diff-body">
      <div v-if="loading" class="ws-diff-overlay">
        <LoaderCircle class="ws-spin" :size="16" aria-hidden="true" />
        <span>{{ t("workspace.stage.loadingEditor") }}</span>
      </div>
      <div v-else-if="loadError" class="ws-diff-overlay is-error">
        <span>{{ t("workspace.stage.loadEditorError") }}</span>
      </div>
      <div ref="containerRef" class="ws-diff-container" />
    </div>
  </div>
</template>

<script setup lang="ts">
  import { LoaderCircle } from "@lucide/vue";
  import type * as Monaco from "monaco-editor";
  import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";

  import { registerMonacoContextActions, resolveMonacoActionText } from "./monacoContextActions";
  import { createReadOnlyDiffOptions, loadMonaco, observeMonacoTheme } from "./monacoLoader";
  import type { MonacoModule } from "./monacoLoader";
  import { useWorkspaceText } from "./workspaceI18n";
  import { fileBaseName } from "./workspacePaths";

  const props = withDefaults(
    defineProps<{
      cacheKey?: string;
      originalContent: string;
      modifiedContent: string;
      language?: string;
      path?: string;
      headSha?: string | null;
      rootLabel?: string;
      originalLabel?: string;
      modifiedLabel?: string;
      renderSideBySide?: boolean;
      mobile?: boolean;
      wordWrap?: boolean;
      modifiedExists?: boolean;
      canQuoteToChat?: boolean;
      canOpenExternalIde?: boolean;
      externalIdeLabel?: string;
    }>(),
    {
      cacheKey: "",
      language: "plaintext",
      path: "",
      headSha: null,
      rootLabel: "",
      originalLabel: "",
      modifiedLabel: "",
      renderSideBySide: true,
      mobile: false,
      wordWrap: false,
      modifiedExists: true,
      canQuoteToChat: true,
      canOpenExternalIde: false,
      externalIdeLabel: "",
    },
  );

  const effectiveRenderSideBySide = computed(() => (props.mobile ? false : props.renderSideBySide));

  const emit = defineEmits<{
    (e: "hunk-change", payload: { current: number; total: number }): void;
    (e: "quote-location", location: string): void;
    (e: "open-external-at-line", payload: { line: number; column: number }): void;
  }>();

  const t = useWorkspaceText();
  const containerRef = ref<HTMLElement | null>(null);
  const loading = ref(true);
  const loadError = ref<unknown>(null);

  const MAX_DIFF_MODEL_CACHE_SIZE = 10;

  type CachedDiffModels = {
    original: Monaco.editor.ITextModel;
    modified: Monaco.editor.ITextModel;
    language: string;
    originalViewState: Monaco.editor.ICodeEditorViewState | null;
    modifiedViewState: Monaco.editor.ICodeEditorViewState | null;
  };

  let monaco: MonacoModule | null = null;
  let diffEditor: Monaco.editor.IStandaloneDiffEditor | null = null;
  let originalModel: Monaco.editor.ITextModel | null = null;
  let modifiedModel: Monaco.editor.ITextModel | null = null;
  let activeCacheKey: string | null = null;
  const diffModelCache = new Map<string, CachedDiffModels>();
  let updateListener: Monaco.IDisposable | null = null;
  let actionDisposables: Monaco.IDisposable[] = [];
  let stopThemeObserver: (() => void) | null = null;
  let unmounted = false;
  let changeLines: number[] = [];
  let currentChangeIndex = 0;

  function disposeContextActions(): void {
    for (const disposable of actionDisposables) {
      disposable.dispose();
    }
    actionDisposables = [];
  }

  function syncContextActions(): void {
    disposeContextActions();
    if (!diffEditor || props.mobile || !props.path) {
      return;
    }
    const modifiedEditor = diffEditor.getModifiedEditor?.();
    const originalEditor = diffEditor.getOriginalEditor?.();
    if (modifiedEditor && typeof modifiedEditor.addAction === "function") {
      actionDisposables.push(
        ...registerMonacoContextActions(modifiedEditor, {
          path: props.path,
          canQuoteToChat: props.canQuoteToChat,
          canOpenExternalIde: props.canOpenExternalIde && props.modifiedExists !== false,
          externalIdeLabel: props.externalIdeLabel,
          translate: t,
          onQuoteLocation: (location) => emit("quote-location", location),
          onOpenExternalIde: (payload) => emit("open-external-at-line", payload),
        }),
      );
    }
    if (originalEditor && typeof originalEditor.addAction === "function") {
      actionDisposables.push(
        ...registerMonacoContextActions(originalEditor, {
          path: props.path,
          canQuoteToChat: props.canQuoteToChat,
          canOpenExternalIde: false,
          translate: t,
          onQuoteLocation: (location) => emit("quote-location", location),
        }),
      );
    }
  }

  function resolveCacheKey(): string {
    if (props.cacheKey) {
      return props.cacheKey;
    }
    const base = props.path || `__anonymous__:${props.language || "plaintext"}`;
    return `${props.rootLabel || ""}\0${base}`;
  }

  function touchCacheEntry(key: string, entry: CachedDiffModels): void {
    diffModelCache.delete(key);
    diffModelCache.set(key, entry);
  }

  function evictOverflowModels(protectedKey: string): void {
    while (diffModelCache.size > MAX_DIFF_MODEL_CACHE_SIZE) {
      let victimKey: string | null = null;
      for (const candidateKey of diffModelCache.keys()) {
        if (candidateKey !== protectedKey) {
          victimKey = candidateKey;
          break;
        }
      }
      if (victimKey === null) {
        break;
      }
      const victim = diffModelCache.get(victimKey);
      diffModelCache.delete(victimKey);
      victim?.original.dispose();
      victim?.modified.dispose();
    }
  }

  function saveCurrentViewState(): void {
    if (!diffEditor || activeCacheKey === null) {
      return;
    }
    const currentEntry = diffModelCache.get(activeCacheKey);
    if (
      currentEntry &&
      currentEntry.original === originalModel &&
      currentEntry.modified === modifiedModel
    ) {
      currentEntry.originalViewState = diffEditor.getOriginalEditor().saveViewState();
      currentEntry.modifiedViewState = diffEditor.getModifiedEditor().saveViewState();
    }
  }

  const originalHeading = computed(() => {
    if (props.originalLabel) {
      return props.originalLabel;
    }
    const base = t("workspace.stage.diffOriginalLabel");
    return props.headSha ? `${base} (${props.headSha.slice(0, 8)})` : base;
  });

  const modifiedHeading = computed(() => {
    if (props.modifiedLabel) {
      return props.modifiedLabel;
    }
    return t("workspace.stage.diffModifiedLabel");
  });

  const displayFileLabel = computed(() => {
    const name = fileBaseName(props.path);
    if (!props.rootLabel) {
      return name;
    }
    return name ? `${props.rootLabel} / ${name}` : props.rootLabel;
  });

  function emitHunkState(): void {
    const total = changeLines.length;
    const current = total === 0 ? 0 : currentChangeIndex + 1;
    emit("hunk-change", { current, total });
  }

  function refreshLineChanges(): void {
    if (!diffEditor) {
      return;
    }
    const changes = diffEditor.getLineChanges() ?? [];
    changeLines = changes.map((change) =>
      Math.max(1, change.modifiedStartLineNumber || change.originalStartLineNumber || 1),
    );
    if (changeLines.length === 0) {
      currentChangeIndex = 0;
    } else if (currentChangeIndex >= changeLines.length) {
      currentChangeIndex = 0;
    }
    emitHunkState();
  }

  function revealCurrentChange(): void {
    if (!diffEditor || changeLines.length === 0) {
      return;
    }
    const line = changeLines[currentChangeIndex];
    diffEditor.getModifiedEditor().revealLineInCenter(line);
    diffEditor.getModifiedEditor().setPosition({ lineNumber: line, column: 1 });
    emitHunkState();
  }

  function nextChange(): void {
    if (changeLines.length === 0) {
      return;
    }
    currentChangeIndex = (currentChangeIndex + 1) % changeLines.length;
    revealCurrentChange();
  }

  function previousChange(): void {
    if (changeLines.length === 0) {
      return;
    }
    currentChangeIndex = (currentChangeIndex - 1 + changeLines.length) % changeLines.length;
    revealCurrentChange();
  }

  function syncModels(): void {
    if (!monaco || !diffEditor) {
      return;
    }
    const nextKey = resolveCacheKey();
    const lang = props.language || "plaintext";
    const switchingKey = activeCacheKey !== nextKey;
    if (switchingKey) {
      saveCurrentViewState();
    }

    const cached = diffModelCache.get(nextKey);
    if (cached) {
      if (cached.original.getValue() !== props.originalContent) {
        cached.original.setValue(props.originalContent);
      }
      if (cached.modified.getValue() !== props.modifiedContent) {
        cached.modified.setValue(props.modifiedContent);
      }
      if (cached.language !== lang) {
        monaco.editor.setModelLanguage(cached.original, lang);
        monaco.editor.setModelLanguage(cached.modified, lang);
        cached.language = lang;
      }
      touchCacheEntry(nextKey, cached);
      if (originalModel !== cached.original || modifiedModel !== cached.modified) {
        originalModel = cached.original;
        modifiedModel = cached.modified;
        activeCacheKey = nextKey;
        diffEditor.setModel({ original: cached.original, modified: cached.modified });
        if (cached.originalViewState) {
          diffEditor.getOriginalEditor().restoreViewState(cached.originalViewState);
        }
        if (cached.modifiedViewState) {
          diffEditor.getModifiedEditor().restoreViewState(cached.modifiedViewState);
        }
      }
      currentChangeIndex = 0;
      refreshLineChanges();
      return;
    }

    const nextOriginal = monaco.editor.createModel(props.originalContent, lang);
    const nextModified = monaco.editor.createModel(props.modifiedContent, lang);
    touchCacheEntry(nextKey, {
      original: nextOriginal,
      modified: nextModified,
      language: lang,
      originalViewState: null,
      modifiedViewState: null,
    });
    originalModel = nextOriginal;
    modifiedModel = nextModified;
    activeCacheKey = nextKey;
    diffEditor.setModel({ original: nextOriginal, modified: nextModified });
    evictOverflowModels(nextKey);
    currentChangeIndex = 0;
    refreshLineChanges();
  }

  function buildDiffViewOptions() {
    return createReadOnlyDiffOptions(undefined, effectiveRenderSideBySide.value, {
      mobile: props.mobile,
      wordWrap: props.wordWrap ? "on" : "off",
    });
  }

  function applyDiffViewOptions(): void {
    if (!diffEditor) {
      return;
    }
    const next = buildDiffViewOptions();
    diffEditor.updateOptions({
      renderSideBySide: effectiveRenderSideBySide.value,
      domReadOnly: next.domReadOnly,
      enableSplitViewResizing: next.enableSplitViewResizing,
      hideUnchangedRegions: next.hideUnchangedRegions ?? { enabled: false },
      fontSize: next.fontSize,
      lineHeight: next.lineHeight,
      lineNumbersMinChars: next.lineNumbersMinChars,
      glyphMargin: next.glyphMargin,
      folding: next.folding,
      overviewRulerLanes: next.overviewRulerLanes,
      hideCursorInOverviewRuler: next.hideCursorInOverviewRuler,
      renderOverviewRuler: next.renderOverviewRuler ?? true,
      contextmenu: next.contextmenu,
      wordWrap: next.wordWrap,
      padding: next.padding,
      scrollbar: next.scrollbar,
    });
  }

  async function initDiffEditor(): Promise<void> {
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
      const lang = props.language || "plaintext";
      originalModel = mod.editor.createModel(props.originalContent, lang);
      modifiedModel = mod.editor.createModel(props.modifiedContent, lang);
      activeCacheKey = initialKey;
      touchCacheEntry(initialKey, {
        original: originalModel,
        modified: modifiedModel,
        language: lang,
        originalViewState: null,
        modifiedViewState: null,
      });
      diffEditor = mod.editor.createDiffEditor(containerRef.value, buildDiffViewOptions());
      diffEditor.setModel({ original: originalModel, modified: modifiedModel });
      syncContextActions();
      updateListener = diffEditor.onDidUpdateDiff(() => {
        refreshLineChanges();
      });
      stopThemeObserver = observeMonacoTheme(mod);
      refreshLineChanges();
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

  watch(
    () =>
      [
        props.originalContent,
        props.modifiedContent,
        props.language,
        props.path,
        props.rootLabel,
        props.cacheKey,
      ] as const,
    () => {
      syncModels();
    },
  );

  watch(
    () => [props.renderSideBySide, props.mobile, props.wordWrap] as const,
    () => {
      applyDiffViewOptions();
    },
  );

  watch(
    () =>
      [
        props.path,
        props.mobile,
        props.modifiedExists,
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
    void initDiffEditor();
  });

  onBeforeUnmount(() => {
    unmounted = true;
    disposeContextActions();
    stopThemeObserver?.();
    stopThemeObserver = null;
    updateListener?.dispose();
    updateListener = null;
    diffEditor?.setModel(null);
    diffEditor?.dispose();
    diffEditor = null;
    const disposedModels = new Set<Monaco.editor.ITextModel>();
    for (const entry of diffModelCache.values()) {
      entry.original.dispose();
      entry.modified.dispose();
      disposedModels.add(entry.original);
      disposedModels.add(entry.modified);
    }
    diffModelCache.clear();
    if (originalModel && !disposedModels.has(originalModel)) {
      originalModel.dispose();
    }
    if (modifiedModel && !disposedModels.has(modifiedModel)) {
      modifiedModel.dispose();
    }
    originalModel = null;
    modifiedModel = null;
    activeCacheKey = null;
  });

  defineExpose({ nextChange, previousChange });
</script>

<style scoped>
  .ws-diff-host {
    display: flex;
    flex: 1 1 0;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    width: 100%;
    height: 100%;
    background: hsl(var(--card));
  }

  .ws-diff-panes-header {
    display: grid;
    grid-template-columns: 1fr 1fr;
    flex-shrink: 0;
    border-bottom: 1px solid hsl(var(--border));
    background: hsl(var(--muted) / 0.4);
  }

  .ws-diff-pane-label {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    min-width: 0;
    padding: 5px 12px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    line-height: 1.4;
    font-weight: 500;
  }

  .ws-diff-pane-label + .ws-diff-pane-label {
    border-left: 1px solid hsl(var(--border));
  }

  .ws-diff-pane-file {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: 400;
  }

  .ws-diff-body {
    position: relative;
    flex: 1 1 0;
    min-width: 0;
    min-height: 0;
  }

  .ws-diff-container {
    width: 100%;
    height: 100%;
  }

  .ws-diff-overlay {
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

  .ws-diff-overlay.is-error {
    color: hsl(var(--destructive));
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
