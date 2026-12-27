<template>
  <div class="ws-diff-host">
    <div v-if="effectiveRenderSideBySide" class="ws-diff-panes-header">
      <div class="ws-diff-pane-label">
        <span>{{ originalHeading }}</span>
        <span v-if="displayFileLabel" class="ws-diff-pane-file">{{ displayFileLabel }}</span>
      </div>
      <div class="ws-diff-pane-label">
        <span>{{ t("workspace.stage.diffModifiedLabel") }}</span>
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

  import { createReadOnlyDiffOptions, loadMonaco, observeMonacoTheme } from "./monacoLoader";
  import type { MonacoModule } from "./monacoLoader";
  import { useWorkspaceText } from "./workspaceI18n";
  import { fileBaseName } from "./workspacePaths";

  const props = withDefaults(
    defineProps<{
      originalContent: string;
      modifiedContent: string;
      language?: string;
      path?: string;
      headSha?: string | null;
      rootLabel?: string;
      renderSideBySide?: boolean;
      mobile?: boolean;
      wordWrap?: boolean;
    }>(),
    {
      language: "plaintext",
      path: "",
      headSha: null,
      rootLabel: "",
      renderSideBySide: true,
      mobile: false,
      wordWrap: false,
    },
  );

  const effectiveRenderSideBySide = computed(() => (props.mobile ? false : props.renderSideBySide));

  const emit = defineEmits<{
    (e: "hunk-change", payload: { current: number; total: number }): void;
  }>();

  const t = useWorkspaceText();
  const containerRef = ref<HTMLElement | null>(null);
  const loading = ref(true);
  const loadError = ref<unknown>(null);

  let monaco: MonacoModule | null = null;
  let diffEditor: Monaco.editor.IStandaloneDiffEditor | null = null;
  let originalModel: Monaco.editor.ITextModel | null = null;
  let modifiedModel: Monaco.editor.ITextModel | null = null;
  let updateListener: Monaco.IDisposable | null = null;
  let stopThemeObserver: (() => void) | null = null;
  let unmounted = false;
  let changeLines: number[] = [];
  let currentChangeIndex = 0;

  const originalHeading = computed(() => {
    const base = t("workspace.stage.diffOriginalLabel");
    return props.headSha ? `${base} (${props.headSha.slice(0, 8)})` : base;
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
    const lang = props.language || "plaintext";
    const nextOriginal = monaco.editor.createModel(props.originalContent, lang);
    const nextModified = monaco.editor.createModel(props.modifiedContent, lang);
    const prevOriginal = originalModel;
    const prevModified = modifiedModel;
    originalModel = nextOriginal;
    modifiedModel = nextModified;
    diffEditor.setModel({ original: nextOriginal, modified: nextModified });
    prevOriginal?.dispose();
    prevModified?.dispose();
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
      const lang = props.language || "plaintext";
      originalModel = mod.editor.createModel(props.originalContent, lang);
      modifiedModel = mod.editor.createModel(props.modifiedContent, lang);
      diffEditor = mod.editor.createDiffEditor(containerRef.value, buildDiffViewOptions());
      diffEditor.setModel({ original: originalModel, modified: modifiedModel });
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
    () => [props.originalContent, props.modifiedContent, props.language, props.path] as const,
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

  onMounted(() => {
    void initDiffEditor();
  });

  onBeforeUnmount(() => {
    unmounted = true;
    stopThemeObserver?.();
    stopThemeObserver = null;
    updateListener?.dispose();
    updateListener = null;
    diffEditor?.dispose();
    diffEditor = null;
    originalModel?.dispose();
    originalModel = null;
    modifiedModel?.dispose();
    modifiedModel = null;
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
