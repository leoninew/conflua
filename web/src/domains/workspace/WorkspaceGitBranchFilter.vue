<template>
  <div ref="containerRef" class="ws-gg-bf">
    <button
      ref="triggerRef"
      type="button"
      class="ws-gg-bf-trigger"
      :class="{ 'is-open': open, 'is-filtered': selectedBranches.length > 0 }"
      :disabled="disabled"
      :aria-expanded="open"
      aria-haspopup="listbox"
      :aria-label="t('workspace.gitGraph.branchesLabel')"
      :title="triggerTooltip"
      data-testid="ws-gg-branch-filter"
      @click="toggleOpen"
    >
      <GitBranch :size="12" aria-hidden="true" />
      <span class="ws-gg-bf-label">{{ triggerLabel }}</span>
      <span v-if="selectedBranches.length > 1" class="ws-gg-bf-count">
        {{ selectedBranches.length }}
      </span>
      <ChevronDown
        class="ws-gg-bf-chevron"
        :class="{ 'is-open': open }"
        :size="12"
        aria-hidden="true"
      />
    </button>

    <div
      v-if="open"
      class="ws-gg-bf-popover"
      role="dialog"
      :aria-label="t('workspace.gitGraph.branchesLabel')"
      data-testid="ws-gg-branch-popover"
      @keydown.escape.stop.prevent="closeAndFocusTrigger"
    >
      <div class="ws-gg-bf-search-row">
        <Search class="ws-gg-bf-search-icon" :size="12" aria-hidden="true" />
        <input
          ref="searchInputRef"
          v-model="searchQuery"
          type="text"
          class="ws-gg-bf-search"
          :placeholder="t('workspace.gitGraph.branchFilterSearchPlaceholder')"
          :aria-label="t('workspace.gitGraph.branchFilterSearchPlaceholder')"
          data-testid="ws-gg-branch-search"
        />
        <button
          v-if="searchQuery"
          type="button"
          class="ws-gg-bf-search-clear"
          :aria-label="t('workspace.gitGraph.clearSearch')"
          @click="searchQuery = ''"
        >
          <X :size="11" aria-hidden="true" />
        </button>
      </div>

      <div class="ws-gg-bf-quick-actions">
        <button
          type="button"
          class="ws-gg-bf-quick-btn"
          :class="{ 'is-active': selectedBranches.length === 0 }"
          data-testid="ws-gg-branch-clear"
          @click="onClearSelection"
        >
          {{
            selectedBranches.length > 0
              ? t("workspace.gitGraph.branchFilterClear")
              : t("workspace.gitGraph.allBranches")
          }}
        </button>
        <button
          v-if="localBranches.length > 0"
          type="button"
          class="ws-gg-bf-quick-btn"
          data-testid="ws-gg-branch-select-local"
          @click="onSelectAllLocal"
        >
          {{ t("workspace.gitGraph.branchFilterSelectAllLocal") }}
        </button>
      </div>

      <div class="ws-gg-bf-list" role="listbox" aria-multiselectable="true">
        <template v-if="filteredLocal.length > 0">
          <div class="ws-gg-bf-group-label">{{ t("workspace.gitGraph.localBranches") }}</div>
          <button
            v-for="item in filteredLocal"
            :key="item.fullName"
            type="button"
            class="ws-gg-bf-option"
            :class="{ 'is-selected': isSelected(item) }"
            role="option"
            :aria-selected="isSelected(item)"
            :data-ref-full-name="item.fullName"
            data-testid="ws-gg-branch-option"
            @click="onToggleOption(item.fullName)"
          >
            <span class="ws-gg-bf-check" :class="{ 'is-checked': isSelected(item) }">
              <Check v-if="isSelected(item)" :size="10" aria-hidden="true" />
            </span>
            <GitBranch class="ws-gg-bf-kind-icon is-local" :size="11" aria-hidden="true" />
            <span class="ws-gg-bf-option-name" :title="item.fullName">{{ item.name }}</span>
            <span v-if="item.isHead" class="ws-gg-bf-head-pill">
              {{ t("workspace.gitGraph.headBadge") }}
            </span>
          </button>
        </template>

        <template v-if="filteredRemote.length > 0">
          <div class="ws-gg-bf-group-label">{{ t("workspace.gitGraph.remoteBranches") }}</div>
          <button
            v-for="item in filteredRemote"
            :key="item.fullName"
            type="button"
            class="ws-gg-bf-option"
            :class="{ 'is-selected': isSelected(item) }"
            role="option"
            :aria-selected="isSelected(item)"
            :data-ref-full-name="item.fullName"
            data-testid="ws-gg-branch-option"
            @click="onToggleOption(item.fullName)"
          >
            <span class="ws-gg-bf-check" :class="{ 'is-checked': isSelected(item) }">
              <Check v-if="isSelected(item)" :size="10" aria-hidden="true" />
            </span>
            <Globe class="ws-gg-bf-kind-icon is-remote" :size="11" aria-hidden="true" />
            <span class="ws-gg-bf-option-name" :title="item.fullName">{{ item.name }}</span>
          </button>
        </template>

        <template v-if="filteredTags.length > 0">
          <div class="ws-gg-bf-group-label">{{ t("workspace.gitGraph.tags") }}</div>
          <button
            v-for="item in filteredTags"
            :key="item.fullName"
            type="button"
            class="ws-gg-bf-option"
            :class="{ 'is-selected': isSelected(item) }"
            role="option"
            :aria-selected="isSelected(item)"
            :data-ref-full-name="item.fullName"
            data-testid="ws-gg-branch-option"
            @click="onToggleOption(item.fullName)"
          >
            <span class="ws-gg-bf-check" :class="{ 'is-checked': isSelected(item) }">
              <Check v-if="isSelected(item)" :size="10" aria-hidden="true" />
            </span>
            <Tag class="ws-gg-bf-kind-icon is-tag" :size="11" aria-hidden="true" />
            <span class="ws-gg-bf-option-name" :title="item.fullName">{{ item.name }}</span>
          </button>
        </template>

        <div
          v-if="totalFilteredCount === 0"
          class="ws-gg-bf-empty"
          data-testid="ws-gg-branch-empty"
        >
          {{ t("workspace.gitGraph.branchFilterEmpty") }}
        </div>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
  import { Check, ChevronDown, GitBranch, Globe, Search, Tag, X } from "@lucide/vue";
  import { computed, getCurrentScope, nextTick, onScopeDispose, ref, watch } from "vue";

  import type { WorkspaceGitRef } from "@/services/workspaceFilesApi";
  import { useWorkspaceText } from "./workspaceI18n";

  const props = withDefaults(
    defineProps<{
      localBranches: readonly WorkspaceGitRef[];
      remoteBranches: readonly WorkspaceGitRef[];
      tags: readonly WorkspaceGitRef[];
      selectedBranches: readonly string[];
      disabled?: boolean;
    }>(),
    {
      disabled: false,
    },
  );

  const emit = defineEmits<{
    (e: "toggle-branch", refName: string): void;
    (e: "set-branches", branches: string[]): void;
    (e: "clear"): void;
  }>();

  const t = useWorkspaceText();

  const containerRef = ref<HTMLElement | null>(null);
  const triggerRef = ref<HTMLButtonElement | null>(null);
  const searchInputRef = ref<HTMLInputElement | null>(null);
  const open = ref(false);
  const searchQuery = ref("");

  const allRefsByFullName = computed(() => {
    const map = new Map<string, WorkspaceGitRef>();
    for (const item of [...props.localBranches, ...props.remoteBranches, ...props.tags]) {
      map.set(item.fullName, item);
      map.set(item.name, item);
    }
    return map;
  });

  const selectedSet = computed(() => new Set(props.selectedBranches));

  function formatShortRefName(raw: string): string {
    const matched = allRefsByFullName.value.get(raw);
    if (matched) {
      return matched.name;
    }
    return raw.replace(/^refs\/(?:heads|remotes|tags)\//, "");
  }

  const triggerLabel = computed(() => {
    if (props.selectedBranches.length === 0) {
      return t("workspace.gitGraph.allBranches");
    }
    if (props.selectedBranches.length === 1) {
      return formatShortRefName(props.selectedBranches[0]!);
    }
    return t("workspace.gitGraph.branchFilterSelectedCount", {
      count: props.selectedBranches.length,
    });
  });

  const triggerTooltip = computed(() => {
    if (props.selectedBranches.length === 0) {
      return t("workspace.gitGraph.allBranches");
    }
    return props.selectedBranches.map(formatShortRefName).join(", ");
  });

  function filterList(items: readonly WorkspaceGitRef[]): WorkspaceGitRef[] {
    const q = searchQuery.value.trim().toLowerCase();
    if (!q) {
      return [...items];
    }
    return items.filter(
      (item) => item.name.toLowerCase().includes(q) || item.fullName.toLowerCase().includes(q),
    );
  }

  const filteredLocal = computed(() => filterList(props.localBranches));
  const filteredRemote = computed(() => filterList(props.remoteBranches));
  const filteredTags = computed(() => filterList(props.tags));
  const totalFilteredCount = computed(
    () => filteredLocal.value.length + filteredRemote.value.length + filteredTags.value.length,
  );

  function isSelected(item: WorkspaceGitRef): boolean {
    return selectedSet.value.has(item.fullName) || selectedSet.value.has(item.name);
  }

  function close(): void {
    open.value = false;
    searchQuery.value = "";
  }

  function closeAndFocusTrigger(): void {
    close();
    triggerRef.value?.focus();
  }

  function toggleOpen(): void {
    if (props.disabled) {
      return;
    }
    if (open.value) {
      close();
      return;
    }
    open.value = true;
    void nextTick(() => {
      searchInputRef.value?.focus();
    });
  }

  function onToggleOption(fullName: string): void {
    emit("toggle-branch", fullName);
  }

  function onClearSelection(): void {
    emit("clear");
  }

  function onSelectAllLocal(): void {
    const localNames = props.localBranches.map((item) => item.fullName);
    if (localNames.length === 0) {
      return;
    }
    emit("set-branches", localNames);
  }

  function onDocumentPointerDown(event: Event): void {
    if (!open.value) {
      return;
    }
    const container = containerRef.value;
    const target = event.target;
    if (container && target instanceof Node && container.contains(target)) {
      return;
    }
    close();
  }

  function onDocumentKeydown(event: KeyboardEvent): void {
    if (open.value && event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      closeAndFocusTrigger();
    }
  }

  let listening = false;
  function attachListeners(): void {
    if (listening || typeof document === "undefined") {
      return;
    }
    document.addEventListener("pointerdown", onDocumentPointerDown, true);
    document.addEventListener("keydown", onDocumentKeydown, true);
    listening = true;
  }

  function detachListeners(): void {
    if (!listening || typeof document === "undefined") {
      return;
    }
    document.removeEventListener("pointerdown", onDocumentPointerDown, true);
    document.removeEventListener("keydown", onDocumentKeydown, true);
    listening = false;
  }

  watch(open, (isOpen) => {
    if (isOpen) {
      attachListeners();
    } else {
      detachListeners();
    }
  });

  watch(
    () => props.disabled,
    (isDisabled) => {
      if (isDisabled && open.value) {
        close();
      }
    },
  );

  if (getCurrentScope()) {
    onScopeDispose(() => {
      detachListeners();
    });
  }

  defineExpose({
    open,
    searchQuery,
    filteredLocal,
    filteredRemote,
    filteredTags,
    toggleOpen,
    close,
    onToggleOption,
    onClearSelection,
    onSelectAllLocal,
  });
</script>

<style scoped>
  .ws-gg-bf {
    position: relative;
    display: inline-flex;
    align-items: center;
  }

  .ws-gg-bf-trigger {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 26px;
    max-width: 196px;
    padding: 0 8px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--card));
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    line-height: 1;
    font-weight: 500;
    white-space: nowrap;
    transition:
      border-color 120ms ease,
      background-color 120ms ease,
      color 120ms ease;
  }

  .ws-gg-bf-trigger:hover:not(:disabled),
  .ws-gg-bf-trigger.is-open {
    background: hsl(var(--muted));
  }

  .ws-gg-bf-trigger.is-filtered {
    border-color: hsl(var(--primary) / 0.45);
    background: hsl(var(--primary) / 0.1);
    color: hsl(var(--primary));
  }

  .ws-gg-bf-trigger:disabled {
    opacity: 0.48;
  }

  .ws-gg-bf-trigger:focus-visible,
  .ws-gg-bf-search:focus-visible,
  .ws-gg-bf-quick-btn:focus-visible,
  .ws-gg-bf-option:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: -1px;
  }

  .ws-gg-bf-label {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .ws-gg-bf-count {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    min-width: 16px;
    height: 16px;
    padding: 0 4px;
    border-radius: 999px;
    background: hsl(var(--primary));
    color: hsl(var(--primary-foreground));
    font-size: var(--font-size-micro);
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }

  .ws-gg-bf-chevron {
    flex-shrink: 0;
    color: hsl(var(--muted-foreground));
    transition: transform 120ms ease;
  }

  .ws-gg-bf-chevron.is-open {
    transform: rotate(180deg);
  }

  .ws-gg-bf-popover {
    position: absolute;
    top: calc(100% + 4px);
    left: 0;
    z-index: 40;
    display: flex;
    flex-direction: column;
    width: 268px;
    max-height: 320px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--card));
    color: hsl(var(--foreground));
    box-shadow: var(--shadow-lg, 0 10px 28px rgba(0, 0, 0, 0.18));
    overflow: hidden;
  }

  .ws-gg-bf-search-row {
    position: relative;
    display: flex;
    align-items: center;
    padding: 6px 8px;
    border-bottom: 1px solid hsl(var(--border));
  }

  .ws-gg-bf-search-icon {
    position: absolute;
    left: 14px;
    color: hsl(var(--muted-foreground));
    pointer-events: none;
  }

  .ws-gg-bf-search {
    width: 100%;
    height: 24px;
    padding: 0 22px 0 22px;
    border: 1px solid hsl(var(--input));
    border-radius: var(--radius-xs);
    background: hsl(var(--background) / 0.6);
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
  }

  .ws-gg-bf-search::placeholder {
    color: hsl(var(--muted-foreground));
  }

  .ws-gg-bf-search-clear {
    position: absolute;
    right: 11px;
    display: grid;
    place-items: center;
    width: 16px;
    height: 16px;
    border: 0;
    border-radius: var(--radius-xs);
    background: transparent;
    color: hsl(var(--muted-foreground));
  }

  .ws-gg-bf-search-clear:hover {
    background: hsl(var(--muted));
    color: hsl(var(--foreground));
  }

  .ws-gg-bf-quick-actions {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 5px 8px;
    border-bottom: 1px solid hsl(var(--border) / 0.7);
    background: hsl(var(--background) / 0.4);
  }

  .ws-gg-bf-quick-btn {
    height: 22px;
    padding: 0 7px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--card));
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    line-height: 1;
    font-weight: 500;
  }

  .ws-gg-bf-quick-btn:hover {
    background: hsl(var(--muted));
    color: hsl(var(--foreground));
  }

  .ws-gg-bf-quick-btn.is-active {
    border-color: hsl(var(--primary) / 0.35);
    background: hsl(var(--primary) / 0.1);
    color: hsl(var(--primary));
  }

  .ws-gg-bf-list {
    display: flex;
    flex-direction: column;
    flex: 1 1 0;
    min-height: 0;
    padding: 4px 0;
    overflow-y: auto;
  }

  .ws-gg-bf-group-label {
    padding: 5px 10px 3px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    font-weight: 600;
    letter-spacing: 0.02em;
    text-transform: uppercase;
  }

  .ws-gg-bf-option {
    display: flex;
    align-items: center;
    gap: 6px;
    width: 100%;
    padding: 5px 10px;
    border: 0;
    background: transparent;
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    line-height: 1.3;
    text-align: left;
  }

  .ws-gg-bf-option:hover {
    background: hsl(var(--foreground) / 0.05);
  }

  .ws-gg-bf-option.is-selected {
    background: hsl(var(--primary) / 0.08);
  }

  .ws-gg-bf-check {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    width: 14px;
    height: 14px;
    border: 1px solid hsl(var(--border));
    border-radius: 3px;
    background: hsl(var(--background));
    color: hsl(var(--primary-foreground));
  }

  .ws-gg-bf-check.is-checked {
    border-color: hsl(var(--primary));
    background: hsl(var(--primary));
  }

  .ws-gg-bf-kind-icon {
    flex-shrink: 0;
  }

  .ws-gg-bf-kind-icon.is-local {
    color: hsl(var(--primary));
  }

  .ws-gg-bf-kind-icon.is-remote {
    color: hsl(var(--success));
  }

  .ws-gg-bf-kind-icon.is-tag {
    color: hsl(var(--warning));
  }

  .ws-gg-bf-option-name {
    flex: 1 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .ws-gg-bf-head-pill {
    flex-shrink: 0;
    padding: 1px 5px;
    border-radius: var(--radius-xs);
    background: hsl(var(--primary));
    color: hsl(var(--primary-foreground));
    font-size: var(--font-size-micro);
    line-height: 1.25;
    font-weight: 600;
  }

  .ws-gg-bf-empty {
    padding: 14px 10px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    text-align: center;
  }
</style>
