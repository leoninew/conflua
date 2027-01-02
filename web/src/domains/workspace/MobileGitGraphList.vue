<template>
  <div class="mgg-root" data-testid="mobile-git-graph-list">
    <div class="mgg-filter-bar">
      <div class="mgg-filter-row">
        <button
          type="button"
          class="mgg-branch-trigger"
          :class="{ 'is-filtered': gitGraph.selectedBranches.value.length > 0 }"
          :disabled="!gitGraph.isSelectedRootGitRepo.value"
          :aria-expanded="branchSheetOpen"
          :aria-label="t('workspace.mobile.gitBranchPickerTitle')"
          data-testid="mobile-git-branch-trigger"
          @click="openBranchSheet"
        >
          <GitBranch :size="13" aria-hidden="true" />
          <span class="mgg-branch-trigger-label">{{ branchTriggerLabel }}</span>
          <ChevronDown :size="13" aria-hidden="true" />
        </button>

        <button
          type="button"
          class="mgg-chip-btn"
          :class="{ 'is-active': gitGraph.includeRemotes.value }"
          :disabled="!gitGraph.isSelectedRootGitRepo.value"
          :aria-pressed="gitGraph.includeRemotes.value"
          data-testid="mobile-git-remotes-toggle"
          @click="onToggleRemotes"
        >
          <Globe :size="13" aria-hidden="true" />
          <span>{{ t("workspace.gitGraph.showRemotes") }}</span>
        </button>

        <button
          type="button"
          class="mgg-icon-btn"
          :class="{ 'is-active': searchExpanded || Boolean(gitGraph.activeSearchQuery.value) }"
          :disabled="!gitGraph.isSelectedRootGitRepo.value"
          :aria-pressed="searchExpanded"
          :aria-label="t('workspace.mobile.gitSearchToggle')"
          :title="t('workspace.mobile.gitSearchToggle')"
          data-testid="mobile-git-search-toggle"
          @click="toggleSearch"
        >
          <Search :size="15" aria-hidden="true" />
        </button>
      </div>

      <div v-if="searchExpanded" class="mgg-search-row" data-testid="mobile-git-search-bar">
        <div class="mgg-search-field">
          <Search class="mgg-search-icon" :size="14" aria-hidden="true" />
          <input
            ref="searchInputRef"
            :value="gitGraph.searchQuery.value"
            type="search"
            class="mgg-search-input"
            :placeholder="t('workspace.gitGraph.searchPlaceholder')"
            :aria-label="t('workspace.gitGraph.searchPlaceholder')"
            data-testid="mobile-git-search-input"
            @input="onSearchInput"
            @keydown.escape.prevent="closeSearch"
          />
          <button
            type="button"
            class="mgg-search-clear"
            :aria-label="t('workspace.gitGraph.clearSearch')"
            data-testid="mobile-git-search-clear"
            @click="onClearOrCloseSearch"
          >
            <X :size="14" aria-hidden="true" />
          </button>
        </div>
      </div>
    </div>

    <div
      v-if="workspace.roots.value.length === 0"
      class="mgg-state"
      data-testid="mobile-git-no-roots"
    >
      <GitBranch :size="20" aria-hidden="true" />
      <span>{{ t("workspace.gitGraph.noRoots") }}</span>
    </div>

    <div
      v-else-if="activeRoot && !activeRoot.isGitRepo"
      class="mgg-empty-card"
      data-testid="mobile-git-non-git"
    >
      <GitBranch :size="20" aria-hidden="true" />
      <p class="mgg-empty-title">{{ t("workspace.gitGraph.nonGitRepoTitle") }}</p>
      <p class="mgg-empty-hint">{{ t("workspace.gitGraph.nonGitRepoHint") }}</p>
    </div>

    <div
      v-else-if="gitGraph.logLoading.value && gitGraph.commits.value.length === 0"
      class="mgg-state"
      data-testid="mobile-git-loading"
    >
      <LoaderCircle class="mgg-spin" :size="18" aria-hidden="true" />
      <span>{{ t("workspace.gitGraph.loading") }}</span>
    </div>

    <div
      v-else-if="gitGraph.logError.value && gitGraph.commits.value.length === 0"
      class="mgg-state is-error"
      data-testid="mobile-git-error"
    >
      <AlertCircle :size="18" aria-hidden="true" />
      <span>{{ t("workspace.gitGraph.loadError") }}</span>
      <button type="button" class="mgg-action-btn" data-testid="mobile-git-retry" @click="refresh">
        {{ t("workspace.sidebar.retry") }}
      </button>
    </div>

    <div
      v-else-if="gitGraph.commits.value.length === 0 && isFilteringActive"
      class="mgg-empty-card"
      data-testid="mobile-git-empty-filtered"
    >
      <Search :size="18" aria-hidden="true" />
      <p class="mgg-empty-title">{{ t("workspace.gitGraph.emptySearchTitle") }}</p>
      <button
        type="button"
        class="mgg-action-btn"
        data-testid="mobile-git-clear-filters"
        @click="onClearAllFilters"
      >
        {{ t("workspace.gitGraph.clearAllFilters") }}
      </button>
    </div>

    <div
      v-else-if="gitGraph.commits.value.length === 0"
      class="mgg-empty-card"
      data-testid="mobile-git-empty"
    >
      <GitBranch :size="18" aria-hidden="true" />
      <p class="mgg-empty-title">{{ t("workspace.gitGraph.emptyRepoTitle") }}</p>
      <p class="mgg-empty-hint">{{ t("workspace.gitGraph.emptyRepoHint") }}</p>
    </div>

    <template v-else>
      <ul class="mgg-list" data-testid="mobile-git-list">
        <li
          v-for="(commit, index) in gitGraph.commits.value"
          :key="commit.sha"
          class="mgg-list-item"
        >
          <button
            type="button"
            class="mgg-row"
            :class="{
              'is-selected': gitGraph.selectedCommitSha.value === commit.sha,
              'is-head': commit.isHead,
            }"
            :data-commit-sha="commit.sha"
            data-testid="mobile-git-commit-row"
            @click="onSelectCommit(commit.sha)"
          >
            <span class="mgg-graph-col" aria-hidden="true">
              <WorkspaceGitGraphSvgCell
                :row="rowLayout(commit.sha, index)"
                :max-lanes="effectiveMaxLanes"
                :geometry="MOBILE_GIT_GRAPH_GEOMETRY"
              />
            </span>

            <span class="mgg-card">
              <span class="mgg-line-top">
                <span
                  v-for="refItem in visibleCommitRefs(commit)"
                  :key="refItem.fullName"
                  class="mgg-ref-badge"
                  :class="refBadgeClass(refItem)"
                >
                  <span class="mgg-ref-badge-text">{{ refItem.name }}</span>
                  <FolderGit2
                    v-if="hasOtherWorktreeCheckout(refItem)"
                    class="mgg-ref-wt-icon"
                    :size="10"
                    aria-hidden="true"
                  />
                </span>
                <span v-if="overflowRefCount(commit) > 0" class="mgg-ref-overflow">
                  +{{ overflowRefCount(commit) }}
                </span>
                <span class="mgg-subject">
                  {{ commit.subject || t("workspace.gitGraph.noSubject") }}
                </span>
              </span>

              <span class="mgg-line-meta">
                <span class="mgg-author">{{ commit.authorName }}</span>
                <span class="mgg-dot" aria-hidden="true">·</span>
                <span class="mgg-date">{{ formatCommitTime(commit.authoredAt) }}</span>
                <span class="mgg-dot" aria-hidden="true">·</span>
                <code class="mgg-sha">{{ commit.shortSha }}</code>
              </span>
            </span>
          </button>
        </li>
      </ul>

      <div v-if="gitGraph.hasMore.value" class="mgg-footer">
        <button
          type="button"
          class="mgg-load-more"
          :disabled="gitGraph.logLoadingMore.value"
          data-testid="mobile-git-load-more"
          @click="gitGraph.loadMore()"
        >
          <LoaderCircle
            v-if="gitGraph.logLoadingMore.value"
            class="mgg-spin"
            :size="15"
            aria-hidden="true"
          />
          <span>
            {{
              gitGraph.logLoadingMore.value
                ? t("workspace.gitGraph.loadingMore")
                : t("workspace.gitGraph.loadMore")
            }}
          </span>
        </button>
      </div>
    </template>

    <AppSheet
      :open="active && branchSheetOpen"
      :title="t('workspace.mobile.gitBranchPickerTitle')"
      content-class="mgg-branch-sheet"
      @close="closeBranchSheet"
    >
      <div class="mgg-bs-body" data-testid="mobile-git-branch-sheet">
        <div class="mgg-bs-search-field">
          <Search class="mgg-search-icon" :size="14" aria-hidden="true" />
          <input
            v-model="branchSearchQuery"
            type="search"
            class="mgg-search-input"
            :placeholder="t('workspace.gitGraph.branchFilterSearchPlaceholder')"
            :aria-label="t('workspace.gitGraph.branchFilterSearchPlaceholder')"
            data-testid="mobile-git-branch-search"
          />
          <button
            v-if="branchSearchQuery"
            type="button"
            class="mgg-search-clear"
            :aria-label="t('workspace.gitGraph.clearSearch')"
            @click="branchSearchQuery = ''"
          >
            <X :size="14" aria-hidden="true" />
          </button>
        </div>

        <button
          v-if="!branchSearchQuery.trim()"
          type="button"
          class="mgg-bs-option"
          :class="{ 'is-selected': gitGraph.selectedBranches.value.length === 0 }"
          data-testid="mobile-git-branch-all"
          @click="selectBranch(null)"
        >
          <span class="mgg-bs-option-main">
            <GitBranch class="mgg-bs-icon" :size="14" aria-hidden="true" />
            <span class="mgg-bs-option-name">{{ t("workspace.gitGraph.allBranches") }}</span>
          </span>
          <Check
            v-if="gitGraph.selectedBranches.value.length === 0"
            class="mgg-bs-check"
            :size="16"
            aria-hidden="true"
          />
        </button>

        <template v-if="filteredLocalBranches.length > 0">
          <p class="mgg-bs-group-title">{{ t("workspace.gitGraph.localBranches") }}</p>
          <button
            v-for="item in filteredLocalBranches"
            :key="item.fullName"
            type="button"
            class="mgg-bs-option"
            :class="{ 'is-selected': isBranchSelected(item) }"
            :data-ref-full-name="item.fullName"
            data-testid="mobile-git-branch-option"
            @click="selectBranch(item.fullName)"
          >
            <span class="mgg-bs-option-main">
              <GitBranch class="mgg-bs-icon is-local" :size="14" aria-hidden="true" />
              <span class="mgg-bs-option-name">{{ item.name }}</span>
              <span v-if="item.isHead" class="mgg-bs-head-pill">
                {{ t("workspace.gitGraph.headBadge") }}
              </span>
              <span
                v-if="hasOtherWorktreeCheckout(item)"
                class="mgg-bs-wt-badge"
                :title="formatWorktreeTooltip(item.checkedOutWorktree!)"
                data-testid="mobile-git-worktree-badge"
              >
                <FolderGit2 :size="11" aria-hidden="true" />
                <span>{{ formatWorktreeLabel(item.checkedOutWorktree!) }}</span>
              </span>
            </span>
            <Check
              v-if="isBranchSelected(item)"
              class="mgg-bs-check"
              :size="16"
              aria-hidden="true"
            />
          </button>
        </template>

        <template v-if="filteredRemoteBranches.length > 0">
          <p class="mgg-bs-group-title">{{ t("workspace.gitGraph.remoteBranches") }}</p>
          <button
            v-for="item in filteredRemoteBranches"
            :key="item.fullName"
            type="button"
            class="mgg-bs-option"
            :class="{ 'is-selected': isBranchSelected(item) }"
            :data-ref-full-name="item.fullName"
            data-testid="mobile-git-branch-option"
            @click="selectBranch(item.fullName)"
          >
            <span class="mgg-bs-option-main">
              <Globe class="mgg-bs-icon is-remote" :size="14" aria-hidden="true" />
              <span class="mgg-bs-option-name">{{ item.name }}</span>
            </span>
            <Check
              v-if="isBranchSelected(item)"
              class="mgg-bs-check"
              :size="16"
              aria-hidden="true"
            />
          </button>
        </template>

        <template v-if="filteredTags.length > 0">
          <p class="mgg-bs-group-title">{{ t("workspace.gitGraph.tags") }}</p>
          <button
            v-for="item in filteredTags"
            :key="item.fullName"
            type="button"
            class="mgg-bs-option"
            :class="{ 'is-selected': isBranchSelected(item) }"
            :data-ref-full-name="item.fullName"
            data-testid="mobile-git-branch-option"
            @click="selectBranch(item.fullName)"
          >
            <span class="mgg-bs-option-main">
              <Tag class="mgg-bs-icon is-tag" :size="14" aria-hidden="true" />
              <span class="mgg-bs-option-name">{{ item.name }}</span>
            </span>
            <Check
              v-if="isBranchSelected(item)"
              class="mgg-bs-check"
              :size="16"
              aria-hidden="true"
            />
          </button>
        </template>

        <p
          v-if="totalFilteredRefs === 0"
          class="mgg-bs-empty"
          data-testid="mobile-git-branch-empty"
        >
          {{ t("workspace.gitGraph.branchFilterEmpty") }}
        </p>
      </div>
    </AppSheet>

    <MobileGitCommitSheet
      :open="Boolean(gitGraph.selectedCommitSha.value)"
      :active="active"
      :detail="gitGraph.commitDetail.value"
      :loading="gitGraph.commitDetailLoading.value"
      :error="gitGraph.commitDetailError.value"
      :selected-sha="gitGraph.selectedCommitSha.value"
      :selected-commit-summary="gitGraph.selectedCommit.value"
      :selected-parent-index="gitGraph.selectedParentIndex.value"
      :parent-out-of-view-hint="parentOutOfViewHint"
      @close="onCloseCommitSheet"
      @retry="onRetryCommitDetail"
      @select-parent="onSelectParent"
      @select-parent-index="onSelectParentIndex"
      @open-commit-diff="onOpenCommitDiff"
    />
  </div>
</template>

<script lang="ts">
  import type { GitGraphGeometry } from "./gitGraphLayout";

  export const MOBILE_GIT_GRAPH_GEOMETRY: Readonly<GitGraphGeometry> = {
    laneWidth: 12,
    rowHeight: 52,
    paddingX: 8,
    nodeRadius: 3.5,
    headNodeRadius: 4.2,
    mergeNodeRadius: 4.5,
    strokeWidth: 1.8,
  };

  export type MobileOpenCommitDiffPayload = {
    rootId: string;
    commitSha: string;
    commitShortSha: string;
    parentSha: string | null;
    parentIndex: number;
    path: string;
    oldPath: string | null;
  };
</script>

<script setup lang="ts">
  import {
    AlertCircle,
    Check,
    ChevronDown,
    FolderGit2,
    GitBranch,
    Globe,
    LoaderCircle,
    Search,
    Tag,
    X,
  } from "@lucide/vue";
  import { computed, nextTick, onMounted, ref, watch } from "vue";

  import AppSheet from "@/components/AppSheet.vue";
  import type {
    WorkspaceGitCheckedOutWorktree,
    WorkspaceGitCommit,
    WorkspaceGitCommitFile,
    WorkspaceGitCommitRef,
    WorkspaceGitRef,
  } from "@/services/workspaceFilesApi";
  import { formatCompactDateTime } from "@/utils/time";
  import type { GitGraphRowLayout } from "./gitGraphLayout";
  import MobileGitCommitSheet from "./MobileGitCommitSheet.vue";
  import { useWorkspaceGitGraph } from "./useWorkspaceGitGraph";
  import type { WorkspaceMultiRootStore } from "./useWorkspaceMultiRoot";
  import WorkspaceGitGraphSvgCell from "./WorkspaceGitGraphSvgCell.vue";
  import { useWorkspaceText } from "./workspaceI18n";

  const MAX_INLINE_REFS = 2;

  const props = withDefaults(
    defineProps<{
      workspace: WorkspaceMultiRootStore;
      rootId: string;
      active?: boolean;
    }>(),
    {
      active: true,
    },
  );

  const emit = defineEmits<{
    (e: "open-commit-diff", payload: MobileOpenCommitDiffPayload): void;
  }>();

  const t = useWorkspaceText();

  const gitGraph = useWorkspaceGitGraph({
    roomId: () => props.workspace.roomId.value,
    roots: () => props.workspace.roots.value,
    activeChannelId: () => props.workspace.activeChannelId.value,
    autoLoad: false,
  });

  const branchSheetOpen = ref(false);
  const branchSearchQuery = ref("");
  const searchExpanded = ref(false);
  const searchInputRef = ref<HTMLInputElement | null>(null);
  const parentOutOfViewHint = ref(false);
  let loadedContextKey = "";

  const activeRoot = computed(() =>
    props.rootId
      ? (props.workspace.rootById.value.get(props.rootId) ?? gitGraph.selectedRoot.value)
      : gitGraph.selectedRoot.value,
  );

  const effectiveMaxLanes = computed(() => Math.max(gitGraph.maxLanes.value, 1));

  const isFilteringActive = computed(
    () =>
      gitGraph.selectedBranches.value.length > 0 ||
      Boolean(gitGraph.activeSearchQuery.value.trim()),
  );

  const isInitialLoading = computed(
    () => gitGraph.logLoading.value && gitGraph.commits.value.length === 0,
  );

  const isRefreshing = computed(() => gitGraph.logLoading.value || gitGraph.refsLoading.value);

  const allRefsByName = computed(() => {
    const map = new Map<string, WorkspaceGitRef>();
    for (const item of gitGraph.refs.value) {
      map.set(item.fullName, item);
      map.set(item.name, item);
    }
    return map;
  });

  const branchTriggerLabel = computed(() => {
    const selected = gitGraph.selectedBranches.value;
    if (selected.length === 0) {
      return t("workspace.gitGraph.allBranches");
    }
    if (selected.length === 1) {
      const raw = selected[0]!;
      const matched = allRefsByName.value.get(raw);
      return matched ? matched.name : raw.replace(/^refs\/(?:heads|remotes|tags)\//, "");
    }
    return t("workspace.gitGraph.branchFilterSelectedCount", { count: selected.length });
  });

  function filterRefList(items: readonly WorkspaceGitRef[]): WorkspaceGitRef[] {
    const q = branchSearchQuery.value.trim().toLowerCase();
    if (!q) {
      return [...items];
    }
    return items.filter(
      (item) => item.name.toLowerCase().includes(q) || item.fullName.toLowerCase().includes(q),
    );
  }

  const filteredLocalBranches = computed(() => filterRefList(gitGraph.localBranches.value));
  const filteredRemoteBranches = computed(() => filterRefList(gitGraph.remoteBranches.value));
  const filteredTags = computed(() => filterRefList(gitGraph.tags.value));
  const totalFilteredRefs = computed(
    () =>
      filteredLocalBranches.value.length +
      filteredRemoteBranches.value.length +
      filteredTags.value.length,
  );

  function isBranchSelected(item: WorkspaceGitRef): boolean {
    const selected = gitGraph.selectedBranches.value;
    return selected.includes(item.fullName) || selected.includes(item.name);
  }

  function hasOtherWorktreeCheckout(item: WorkspaceGitRef | WorkspaceGitCommitRef): boolean {
    return Boolean(
      item.kind === "local" && item.checkedOutWorktree && !item.checkedOutWorktree.isCurrentRoot,
    );
  }

  function formatWorktreeLabel(wt: WorkspaceGitCheckedOutWorktree): string {
    if (wt.isMain) {
      return t("workspace.gitGraph.worktreeMainShort");
    }
    return wt.channelName?.trim() || wt.label;
  }

  function formatWorktreeTooltip(wt: WorkspaceGitCheckedOutWorktree): string {
    if (wt.isMain) {
      return t("workspace.gitGraph.worktreeTooltipMain", { label: wt.label });
    }
    if (wt.channelName?.trim()) {
      return t("workspace.gitGraph.worktreeTooltipChannel", { channel: wt.channelName.trim() });
    }
    return t("workspace.gitGraph.worktreeTooltipExternal", { label: wt.label });
  }

  function refPriority(item: WorkspaceGitCommitRef): number {
    if (item.isHead) {
      return 0;
    }
    if (item.kind === "local") {
      return 1;
    }
    if (item.kind === "tag") {
      return 2;
    }
    return 3;
  }

  function visibleCommitRefs(commit: WorkspaceGitCommit): WorkspaceGitCommitRef[] {
    if (commit.refs.length <= MAX_INLINE_REFS) {
      return commit.refs;
    }
    return [...commit.refs]
      .sort((a, b) => refPriority(a) - refPriority(b))
      .slice(0, MAX_INLINE_REFS);
  }

  function overflowRefCount(commit: WorkspaceGitCommit): number {
    return Math.max(0, commit.refs.length - MAX_INLINE_REFS);
  }

  function refBadgeClass(item: WorkspaceGitCommitRef): Record<string, boolean> {
    return {
      "is-local": item.kind === "local",
      "is-remote": item.kind === "remote",
      "is-tag": item.kind === "tag",
      "is-head": item.isHead,
    };
  }

  function rowLayout(sha: string, index: number): GitGraphRowLayout {
    const existing = gitGraph.layoutBySha.value.get(sha);
    if (existing) {
      return existing;
    }
    return {
      sha,
      rowIndex: index,
      lane: 0,
      colorIndex: 0,
      isHead: false,
      isMerge: false,
      isRoot: false,
      laneCount: 1,
      maxLanes: effectiveMaxLanes.value,
      passThroughRails: [],
      incomingCurves: [],
      outgoingEdges: [],
    };
  }

  function formatCommitTime(iso: string): string {
    if (!iso || Number.isNaN(Date.parse(iso))) {
      return iso;
    }
    return formatCompactDateTime(iso);
  }

  async function ensureRootLoaded(): Promise<void> {
    const roomId = props.workspace.roomId.value.trim();
    const targetRootId = props.rootId.trim();
    const targetRoot = targetRootId
      ? (props.workspace.rootById.value.get(targetRootId) ?? null)
      : null;
    if (!roomId || !targetRoot) {
      return;
    }
    const contextKey = `${roomId}\0${targetRoot.rootId}\0${targetRoot.isGitRepo ? "1" : "0"}`;
    if (gitGraph.selectedRootId.value !== targetRoot.rootId) {
      loadedContextKey = contextKey;
      branchSheetOpen.value = false;
      branchSearchQuery.value = "";
      searchExpanded.value = false;
      parentOutOfViewHint.value = false;
      await gitGraph.selectRoot(targetRoot.rootId);
      return;
    }
    if (loadedContextKey === contextKey) {
      return;
    }
    loadedContextKey = contextKey;
    if (!targetRoot.isGitRepo) {
      return;
    }
    await Promise.all([gitGraph.loadRefs(), gitGraph.loadLog({ append: false })]);
  }

  async function refresh(): Promise<void> {
    if (!props.workspace.roomId.value.trim()) {
      return;
    }
    await ensureRootLoaded();
    if (!gitGraph.isSelectedRootGitRepo.value) {
      return;
    }
    await gitGraph.refresh();
  }

  function openBranchSheet(): void {
    if (!gitGraph.isSelectedRootGitRepo.value) {
      return;
    }
    branchSearchQuery.value = "";
    branchSheetOpen.value = true;
  }

  function closeBranchSheet(): void {
    branchSheetOpen.value = false;
    branchSearchQuery.value = "";
  }

  function selectBranch(refName: string | null): void {
    closeBranchSheet();
    parentOutOfViewHint.value = false;
    void gitGraph.setBranch(refName);
  }

  function onToggleRemotes(): void {
    if (!gitGraph.isSelectedRootGitRepo.value) {
      return;
    }
    void gitGraph.setIncludeRemotes(!gitGraph.includeRemotes.value);
  }

  async function openSearch(): Promise<void> {
    if (!gitGraph.isSelectedRootGitRepo.value) {
      return;
    }
    searchExpanded.value = true;
    await nextTick();
    searchInputRef.value?.focus();
  }

  function closeSearch(): void {
    searchExpanded.value = false;
    if (gitGraph.searchQuery.value || gitGraph.activeSearchQuery.value) {
      gitGraph.clearSearch();
    }
  }

  function toggleSearch(): void {
    if (searchExpanded.value) {
      closeSearch();
      return;
    }
    void openSearch();
  }

  function onSearchInput(event: Event): void {
    const value = (event.target as HTMLInputElement | null)?.value ?? "";
    gitGraph.setSearchQuery(value);
  }

  function onClearOrCloseSearch(): void {
    if (gitGraph.searchQuery.value) {
      gitGraph.clearSearch();
      return;
    }
    closeSearch();
  }

  function onClearAllFilters(): void {
    searchExpanded.value = false;
    parentOutOfViewHint.value = false;
    void gitGraph.clearAllFilters();
  }

  function onSelectCommit(sha: string): void {
    parentOutOfViewHint.value = false;
    void gitGraph.selectCommit(sha);
  }

  function onCloseCommitSheet(): void {
    parentOutOfViewHint.value = false;
    void gitGraph.selectCommit(null);
  }

  function onRetryCommitDetail(): void {
    const sha = gitGraph.selectedCommitSha.value;
    if (sha) {
      void gitGraph.loadCommitDetail(sha, true, gitGraph.selectedParentIndex.value);
    }
  }

  function onSelectParent(parentSha: string): void {
    const inLoadedList = gitGraph.commits.value.some((item) => item.sha === parentSha);
    parentOutOfViewHint.value = !inLoadedList;
    void gitGraph.selectCommit(parentSha);
  }

  function onSelectParentIndex(index: number): void {
    void gitGraph.selectCommitParentIndex(index);
  }

  function onOpenCommitDiff(payload: {
    file: WorkspaceGitCommitFile;
    parentIndex: number;
    parentSha: string | null;
  }): void {
    const rootId = gitGraph.selectedRootId.value || props.rootId;
    const commitSha = gitGraph.commitDetail.value?.sha ?? gitGraph.selectedCommitSha.value;
    if (!rootId || !commitSha) {
      return;
    }
    const commitShortSha =
      gitGraph.commitDetail.value?.shortSha ??
      gitGraph.selectedCommit.value?.shortSha ??
      commitSha.slice(0, 8);
    emit("open-commit-diff", {
      rootId,
      commitSha,
      commitShortSha,
      parentSha: payload.parentSha,
      parentIndex: payload.parentIndex,
      path: payload.file.path,
      oldPath: payload.file.oldPath ?? null,
    });
  }

  function hasInternalBackState(): boolean {
    return (
      branchSheetOpen.value || searchExpanded.value || Boolean(gitGraph.selectedCommitSha.value)
    );
  }

  function handleBack(): boolean {
    if (branchSheetOpen.value) {
      closeBranchSheet();
      return true;
    }
    if (gitGraph.selectedCommitSha.value) {
      onCloseCommitSheet();
      return true;
    }
    if (searchExpanded.value) {
      closeSearch();
      return true;
    }
    return false;
  }

  watch(
    () => [props.workspace.roomId.value, props.rootId, props.workspace.roots.value] as const,
    ([nextRoomId], [prevRoomId]) => {
      if (nextRoomId !== prevRoomId) {
        loadedContextKey = "";
        branchSheetOpen.value = false;
        branchSearchQuery.value = "";
        searchExpanded.value = false;
        parentOutOfViewHint.value = false;
      }
      void ensureRootLoaded();
    },
  );

  watch(
    () => props.active,
    (isActive) => {
      if (!isActive) {
        branchSheetOpen.value = false;
      }
    },
  );

  onMounted(() => {
    void ensureRootLoaded();
  });

  defineExpose({
    gitGraph,
    branchSheetOpen,
    branchSearchQuery,
    searchExpanded,
    parentOutOfViewHint,
    isInitialLoading,
    isRefreshing,
    refresh,
    openBranchSheet,
    closeBranchSheet,
    selectBranch,
    openSearch,
    closeSearch,
    toggleSearch,
    onSelectCommit,
    onCloseCommitSheet,
    onSelectParent,
    onSelectParentIndex,
    onOpenCommitDiff,
    hasInternalBackState,
    handleBack,
  });
</script>

<style scoped>
  .mgg-root {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }

  .mgg-filter-bar {
    position: sticky;
    top: 0;
    z-index: 2;
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 8px 12px;
    border-bottom: 1px solid hsl(var(--border));
    background: hsl(var(--card));
  }

  .mgg-filter-row {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .mgg-branch-trigger {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex: 1 1 auto;
    min-width: 0;
    min-height: 36px;
    padding: 0 10px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--background) / 0.55);
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    font-weight: 500;
    text-align: left;
  }

  .mgg-branch-trigger.is-filtered {
    border-color: hsl(var(--primary) / 0.45);
    background: hsl(var(--primary) / 0.1);
    color: hsl(var(--primary));
  }

  .mgg-branch-trigger:disabled {
    opacity: 0.45;
  }

  .mgg-branch-trigger-label {
    flex: 1 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .mgg-chip-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    flex-shrink: 0;
    min-height: 36px;
    padding: 0 10px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--background) / 0.55);
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    font-weight: 500;
    white-space: nowrap;
  }

  .mgg-chip-btn.is-active {
    border-color: hsl(var(--primary) / 0.45);
    background: hsl(var(--primary) / 0.12);
    color: hsl(var(--primary));
  }

  .mgg-chip-btn:disabled {
    opacity: 0.45;
  }

  .mgg-icon-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    width: 36px;
    height: 36px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--background) / 0.55);
    color: hsl(var(--muted-foreground));
  }

  .mgg-icon-btn.is-active {
    border-color: hsl(var(--primary) / 0.45);
    background: hsl(var(--primary) / 0.12);
    color: hsl(var(--primary));
  }

  .mgg-icon-btn:disabled {
    opacity: 0.45;
  }

  .mgg-search-row {
    display: flex;
    align-items: center;
  }

  .mgg-search-field,
  .mgg-bs-search-field {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    min-height: 38px;
    padding: 0 6px 0 10px;
    border: 1px solid hsl(var(--input));
    border-radius: var(--radius-sm);
    background: hsl(var(--card));
  }

  .mgg-search-field:focus-within,
  .mgg-bs-search-field:focus-within {
    border-color: hsl(var(--primary) / 0.55);
  }

  .mgg-search-icon {
    flex-shrink: 0;
    color: hsl(var(--muted-foreground));
  }

  .mgg-search-input {
    flex: 1 1 auto;
    min-width: 0;
    border: 0;
    background: transparent;
    color: hsl(var(--foreground));
    font-size: var(--font-size-body);
    line-height: 1.3;
    outline: none;
  }

  .mgg-search-input::placeholder {
    color: hsl(var(--muted-foreground));
  }

  .mgg-search-input::-webkit-search-cancel-button {
    appearance: none;
  }

  .mgg-search-clear {
    display: grid;
    place-items: center;
    flex-shrink: 0;
    width: 28px;
    height: 28px;
    border: 0;
    border-radius: var(--radius-xs);
    background: transparent;
    color: hsl(var(--muted-foreground));
  }

  .mgg-list {
    display: flex;
    flex-direction: column;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .mgg-list-item {
    min-width: 0;
  }

  .mgg-row {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    min-height: 52px;
    padding: 0 12px 0 6px;
    border: 0;
    border-bottom: 1px solid hsl(var(--border) / 0.45);
    background: transparent;
    color: hsl(var(--foreground));
    text-align: left;
  }

  .mgg-row:active {
    background: hsl(var(--muted) / 0.7);
  }

  .mgg-row.is-selected {
    background: hsl(var(--primary) / 0.08);
  }

  .mgg-graph-col {
    display: flex;
    align-items: center;
    flex-shrink: 0;
    height: 52px;
    max-width: 88px;
    overflow: hidden;
  }

  .mgg-card {
    display: flex;
    flex: 1 1 0;
    flex-direction: column;
    justify-content: center;
    gap: 3px;
    min-width: 0;
    padding: 6px 0;
  }

  .mgg-line-top {
    display: flex;
    align-items: center;
    gap: 5px;
    min-width: 0;
  }

  .mgg-ref-badge {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    flex-shrink: 0;
    max-width: 96px;
    padding: 1px 5px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    font-size: var(--font-size-micro);
    line-height: 1.3;
    font-weight: 500;
    overflow: hidden;
  }

  .mgg-ref-badge-text {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .mgg-ref-wt-icon {
    flex-shrink: 0;
    opacity: 0.85;
  }

  .mgg-ref-badge.is-local {
    border-color: hsl(var(--primary) / 0.3);
    background: hsl(var(--primary) / 0.12);
    color: hsl(var(--primary));
  }

  .mgg-ref-badge.is-remote {
    border-color: hsl(var(--success) / 0.32);
    background: hsl(var(--success) / 0.12);
    color: hsl(var(--success));
  }

  .mgg-ref-badge.is-tag {
    border-color: hsl(var(--warning) / 0.32);
    background: hsl(var(--warning) / 0.12);
    color: hsl(var(--warning));
  }

  .mgg-ref-badge.is-head {
    border-color: hsl(var(--primary));
    background: hsl(var(--primary));
    color: hsl(var(--primary-foreground));
  }

  .mgg-ref-overflow {
    flex-shrink: 0;
    padding: 1px 4px;
    border-radius: var(--radius-xs);
    background: hsl(var(--muted));
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    line-height: 1.3;
    font-weight: 500;
  }

  .mgg-subject {
    flex: 1 1 0;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: hsl(var(--foreground));
    font-size: var(--font-size-body);
    line-height: 1.3;
    font-weight: 500;
  }

  .mgg-row.is-head .mgg-subject {
    font-weight: 600;
  }

  .mgg-line-meta {
    display: flex;
    align-items: center;
    gap: 5px;
    min-width: 0;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    line-height: 1.3;
  }

  .mgg-author {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .mgg-dot {
    flex-shrink: 0;
    opacity: 0.6;
  }

  .mgg-date {
    flex-shrink: 0;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  .mgg-sha {
    flex-shrink: 0;
    font-family: "Cascadia Mono", "Cascadia Code", Consolas, "Liberation Mono", monospace;
    font-size: var(--font-size-micro);
    color: hsl(var(--muted-foreground));
  }

  .mgg-footer {
    display: flex;
    justify-content: center;
    padding: 12px 14px 8px;
  }

  .mgg-load-more {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    width: 100%;
    min-height: 44px;
    padding: 0 16px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--background) / 0.5);
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    font-weight: 500;
  }

  .mgg-load-more:disabled {
    opacity: 0.55;
  }

  .mgg-state {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 8px;
    padding: 36px 20px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    text-align: center;
  }

  .mgg-state.is-error {
    color: hsl(var(--destructive));
  }

  .mgg-empty-card {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    margin: 14px;
    padding: 20px 16px;
    border: 1px dashed hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--muted) / 0.25);
    color: hsl(var(--muted-foreground));
    text-align: center;
  }

  .mgg-empty-title {
    margin: 0;
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    font-weight: 600;
  }

  .mgg-empty-hint {
    margin: 0;
    font-size: var(--font-size-caption);
    line-height: 1.45;
  }

  .mgg-action-btn {
    min-height: 36px;
    margin-top: 4px;
    padding: 0 14px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--card));
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    font-weight: 500;
  }

  .mgg-bs-body {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding-bottom: 6px;
  }

  .mgg-bs-group-title {
    margin: 8px 2px 2px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    font-weight: 600;
    letter-spacing: 0.02em;
    text-transform: uppercase;
  }

  .mgg-bs-option {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    width: 100%;
    min-height: 46px;
    padding: 8px 12px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--background) / 0.45);
    color: hsl(var(--foreground));
    font-size: var(--font-size-body);
    text-align: left;
  }

  .mgg-bs-option.is-selected {
    border-color: hsl(var(--primary) / 0.45);
    background: hsl(var(--primary) / 0.08);
  }

  .mgg-bs-option-main {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    flex: 1 1 auto;
  }

  .mgg-bs-icon {
    flex-shrink: 0;
    color: hsl(var(--muted-foreground));
  }

  .mgg-bs-icon.is-local {
    color: hsl(var(--primary));
  }

  .mgg-bs-icon.is-remote {
    color: hsl(var(--success));
  }

  .mgg-bs-icon.is-tag {
    color: hsl(var(--warning));
  }

  .mgg-bs-option-name {
    flex: 1 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-caption);
    font-weight: 500;
  }

  .mgg-bs-head-pill {
    flex-shrink: 0;
    padding: 1px 6px;
    border-radius: var(--radius-xs);
    background: hsl(var(--primary));
    color: hsl(var(--primary-foreground));
    font-size: var(--font-size-micro);
    line-height: 1.3;
    font-weight: 600;
  }

  .mgg-bs-wt-badge {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    flex-shrink: 0;
    max-width: 108px;
    padding: 1px 6px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--muted) / 0.65);
    color: hsl(var(--foreground));
    font-size: var(--font-size-micro);
    line-height: 1.3;
    overflow: hidden;
  }

  .mgg-bs-wt-badge > span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .mgg-bs-check {
    flex-shrink: 0;
    color: hsl(var(--primary));
  }

  .mgg-bs-empty {
    margin: 12px 0;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    text-align: center;
  }

  .mgg-spin {
    animation: mgg-spin 800ms linear infinite;
  }

  @keyframes mgg-spin {
    to {
      transform: rotate(360deg);
    }
  }
</style>
