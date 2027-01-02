<template>
  <section
    ref="rootSectionRef"
    class="ws-git-graph"
    data-testid="ws-git-graph-view"
    @keydown="onGraphKeydown"
  >
    <div class="ws-gg-toolbar">
      <div class="ws-gg-filter-group">
        <label class="ws-gg-select-wrap" :title="t('workspace.gitGraph.repoLabel')">
          <span class="ws-gg-field-label">{{ t("workspace.gitGraph.repoLabel") }}</span>
          <select
            class="ws-gg-select"
            :value="gitGraph.selectedRootId.value ?? ''"
            :disabled="workspace.roots.value.length === 0"
            :aria-label="t('workspace.gitGraph.repoLabel')"
            data-testid="ws-gg-repo-select"
            @change="onRepoChange"
          >
            <option v-for="root in workspace.roots.value" :key="root.rootId" :value="root.rootId">
              {{ formatRootOptionLabel(root) }}
            </option>
          </select>
        </label>
      </div>

      <div class="ws-gg-actions-group">
        <div class="ws-gg-sync-group" role="group">
          <button
            type="button"
            class="ws-gg-sync-btn"
            :disabled="isSyncDisabled"
            :title="t('workspace.gitGraph.fetchTooltip')"
            :aria-label="t('workspace.gitGraph.fetchTooltip')"
            data-testid="ws-gg-fetch"
            @click="onClickFetch"
          >
            <LoaderCircle
              v-if="gitGraph.syncOperation.value === 'fetch'"
              class="ws-gg-spin"
              :size="12"
              aria-hidden="true"
            />
            <Download v-else :size="12" aria-hidden="true" />
            <span>{{ t("workspace.gitGraph.fetch") }}</span>
          </button>

          <button
            type="button"
            class="ws-gg-sync-btn"
            :disabled="isSyncDisabled"
            :title="t('workspace.gitGraph.pullTooltip')"
            :aria-label="t('workspace.gitGraph.pullTooltip')"
            data-testid="ws-gg-pull"
            @click="onClickPull"
          >
            <LoaderCircle
              v-if="gitGraph.syncOperation.value === 'pull'"
              class="ws-gg-spin"
              :size="12"
              aria-hidden="true"
            />
            <ArrowDown v-else :size="12" aria-hidden="true" />
            <span>{{ t("workspace.gitGraph.pull") }}</span>
            <span
              v-if="gitGraph.behind.value > 0"
              class="ws-gg-sync-badge is-behind"
              :title="t('workspace.gitGraph.behindBadge', { count: gitGraph.behind.value })"
              data-testid="ws-gg-behind-badge"
            >
              ↓{{ gitGraph.behind.value }}
            </span>
          </button>

          <button
            type="button"
            class="ws-gg-sync-btn"
            :disabled="isSyncDisabled"
            :title="t('workspace.gitGraph.pushTooltip')"
            :aria-label="t('workspace.gitGraph.pushTooltip')"
            data-testid="ws-gg-push"
            @click="onClickPush"
          >
            <LoaderCircle
              v-if="gitGraph.syncOperation.value === 'push'"
              class="ws-gg-spin"
              :size="12"
              aria-hidden="true"
            />
            <ArrowUp v-else :size="12" aria-hidden="true" />
            <span>{{ t("workspace.gitGraph.push") }}</span>
            <span
              v-if="gitGraph.ahead.value > 0"
              class="ws-gg-sync-badge is-ahead"
              :title="t('workspace.gitGraph.aheadBadge', { count: gitGraph.ahead.value })"
              data-testid="ws-gg-ahead-badge"
            >
              ↑{{ gitGraph.ahead.value }}
            </span>
          </button>
        </div>

        <span class="ws-gg-toolbar-divider" aria-hidden="true" />

        <div class="ws-gg-search-wrap">
          <Search class="ws-gg-search-icon" :size="13" aria-hidden="true" />
          <input
            type="text"
            class="ws-gg-search-input"
            :value="gitGraph.searchQuery.value"
            :disabled="!gitGraph.isSelectedRootGitRepo.value"
            :placeholder="t('workspace.gitGraph.searchPlaceholder')"
            :aria-label="t('workspace.gitGraph.searchPlaceholder')"
            data-testid="ws-gg-search-input"
            @input="onSearchInput"
          />
          <button
            v-if="gitGraph.searchQuery.value"
            type="button"
            class="ws-gg-search-clear"
            :title="t('workspace.gitGraph.clearSearch')"
            :aria-label="t('workspace.gitGraph.clearSearch')"
            data-testid="ws-gg-search-clear"
            @click="gitGraph.clearSearch()"
          >
            <X :size="12" aria-hidden="true" />
          </button>
        </div>

        <button
          type="button"
          class="ws-gg-icon-btn"
          :class="{ 'is-active': showAdvancedFilters || hasAdvancedFilterValues }"
          :aria-pressed="showAdvancedFilters"
          :disabled="!gitGraph.isSelectedRootGitRepo.value"
          :title="t('workspace.gitGraph.toggleFilters')"
          :aria-label="t('workspace.gitGraph.toggleFilters')"
          data-testid="ws-gg-toggle-filters"
          @click="filtersExpanded = !filtersExpanded"
        >
          <SlidersHorizontal :size="13" aria-hidden="true" />
        </button>

        <button
          type="button"
          class="ws-gg-icon-btn"
          :disabled="!gitGraph.isSelectedRootGitRepo.value"
          :title="t('workspace.gitGraph.jumpToHead')"
          :aria-label="t('workspace.gitGraph.jumpToHead')"
          data-testid="ws-gg-jump-head"
          @click="onJumpToHead"
        >
          <LocateFixed :size="13" aria-hidden="true" />
        </button>

        <button
          type="button"
          class="ws-gg-icon-btn"
          :disabled="!gitGraph.selectedRootId.value || !gitGraph.isSelectedRootGitRepo.value"
          :title="t('workspace.gitGraph.refresh')"
          :aria-label="t('workspace.gitGraph.refresh')"
          data-testid="ws-gg-refresh"
          @click="onClickRefresh"
        >
          <RefreshCw :class="{ 'ws-gg-spin': isRefreshing }" :size="14" aria-hidden="true" />
        </button>

        <div ref="settingsContainerRef" class="ws-gg-settings-wrap">
          <button
            ref="settingsTriggerRef"
            type="button"
            class="ws-gg-icon-btn ws-gg-settings-btn"
            :class="{
              'is-active': settingsOpen || hasCustomViewPreferences,
            }"
            :aria-expanded="settingsOpen"
            aria-haspopup="dialog"
            :disabled="!gitGraph.isSelectedRootGitRepo.value"
            :title="t('workspace.gitGraph.settingsButton')"
            :aria-label="t('workspace.gitGraph.settingsButton')"
            data-testid="ws-gg-settings-btn"
            @click="toggleSettingsOpen"
          >
            <Settings :size="14" aria-hidden="true" />
            <span v-if="hasCustomViewPreferences" class="ws-gg-settings-dot" aria-hidden="true" />
          </button>

          <div
            v-if="settingsOpen"
            class="ws-gg-settings-popover"
            role="dialog"
            :aria-label="t('workspace.gitGraph.settingsTitle')"
            data-testid="ws-gg-settings-popover"
            @keydown.escape.stop.prevent="closeSettingsAndFocusTrigger"
          >
            <div class="ws-gg-settings-header">
              <span class="ws-gg-settings-title">
                {{ t("workspace.gitGraph.settingsTitle") }}
              </span>
              <button
                v-if="hasCustomViewPreferences"
                type="button"
                class="ws-gg-settings-reset"
                data-testid="ws-gg-settings-reset"
                @click="onResetViewPreferences"
              >
                {{ t("workspace.gitGraph.settingsReset") }}
              </button>
            </div>

            <div class="ws-gg-settings-section">
              <span class="ws-gg-settings-label">{{ t("workspace.gitGraph.orderLabel") }}</span>
              <div
                class="ws-gg-settings-segmented"
                role="radiogroup"
                :aria-label="t('workspace.gitGraph.orderLabel')"
                data-testid="ws-gg-order-select"
              >
                <button
                  type="button"
                  class="ws-gg-settings-seg-btn"
                  :class="{ 'is-active': gitGraph.commitOrder.value === 'topo' }"
                  role="radio"
                  :aria-checked="gitGraph.commitOrder.value === 'topo'"
                  data-order-value="topo"
                  data-testid="ws-gg-order-topo"
                  @click="onSelectCommitOrder('topo')"
                >
                  {{ t("workspace.gitGraph.orderTopo") }}
                </button>
                <button
                  type="button"
                  class="ws-gg-settings-seg-btn"
                  :class="{ 'is-active': gitGraph.commitOrder.value === 'date' }"
                  role="radio"
                  :aria-checked="gitGraph.commitOrder.value === 'date'"
                  data-order-value="date"
                  data-testid="ws-gg-order-date"
                  @click="onSelectCommitOrder('date')"
                >
                  {{ t("workspace.gitGraph.orderDate") }}
                </button>
                <button
                  type="button"
                  class="ws-gg-settings-seg-btn"
                  :class="{ 'is-active': gitGraph.commitOrder.value === 'author-date' }"
                  role="radio"
                  :aria-checked="gitGraph.commitOrder.value === 'author-date'"
                  data-order-value="author-date"
                  data-testid="ws-gg-order-author-date"
                  @click="onSelectCommitOrder('author-date')"
                >
                  {{ t("workspace.gitGraph.orderAuthorDate") }}
                </button>
              </div>
            </div>

            <div class="ws-gg-settings-section">
              <button
                type="button"
                class="ws-gg-settings-switch-row"
                role="switch"
                :aria-checked="gitGraph.firstParent.value"
                :title="t('workspace.gitGraph.firstParentTooltip')"
                data-testid="ws-gg-first-parent"
                @click="onToggleFirstParentPreference"
              >
                <span class="ws-gg-settings-switch-copy">
                  <span class="ws-gg-settings-switch-title">
                    <GitCommitHorizontal :size="12" aria-hidden="true" />
                    <span>{{ t("workspace.gitGraph.firstParent") }}</span>
                  </span>
                  <span class="ws-gg-settings-switch-hint">
                    {{ t("workspace.gitGraph.settingsFirstParentHint") }}
                  </span>
                </span>
                <span
                  class="ws-gg-settings-switch-track"
                  :class="{ 'is-on': gitGraph.firstParent.value }"
                  aria-hidden="true"
                >
                  <span class="ws-gg-settings-switch-thumb" />
                </span>
              </button>

              <button
                type="button"
                class="ws-gg-settings-switch-row"
                role="switch"
                :aria-checked="gitGraph.showStashes.value"
                :title="t('workspace.gitGraph.showStashesTooltip')"
                data-testid="ws-gg-show-stashes"
                @click="onToggleShowStashesPreference"
              >
                <span class="ws-gg-settings-switch-copy">
                  <span class="ws-gg-settings-switch-title">
                    <Archive :size="12" aria-hidden="true" />
                    <span>{{ t("workspace.gitGraph.showStashes") }}</span>
                    <span
                      v-if="gitGraph.stashes.value.length > 0"
                      class="ws-gg-toggle-count"
                      data-testid="ws-gg-stash-count"
                    >
                      {{ gitGraph.stashes.value.length }}
                    </span>
                  </span>
                  <span class="ws-gg-settings-switch-hint">
                    {{ t("workspace.gitGraph.settingsShowStashesHint") }}
                  </span>
                </span>
                <span
                  class="ws-gg-settings-switch-track"
                  :class="{ 'is-on': gitGraph.showStashes.value }"
                  aria-hidden="true"
                >
                  <span class="ws-gg-settings-switch-thumb" />
                </span>
              </button>
            </div>
          </div>
        </div>
      </div>
    </div>

    <div
      v-if="showAdvancedFilters && gitGraph.isSelectedRootGitRepo.value"
      class="ws-gg-advanced-filters"
      data-testid="ws-gg-advanced-filters"
    >
      <div class="ws-gg-adv-field">
        <span class="ws-gg-field-label">{{ t("workspace.gitGraph.authorFilterLabel") }}</span>
        <div class="ws-gg-adv-input-wrap">
          <input
            type="text"
            class="ws-gg-adv-input"
            :value="gitGraph.authorQuery.value"
            :placeholder="t('workspace.gitGraph.authorFilterPlaceholder')"
            :aria-label="t('workspace.gitGraph.authorFilterLabel')"
            data-testid="ws-gg-author-input"
            @input="onAuthorInput"
          />
          <button
            v-if="gitGraph.authorQuery.value"
            type="button"
            class="ws-gg-search-clear"
            :aria-label="t('workspace.gitGraph.clearSearch')"
            @click="gitGraph.clearAuthorQuery()"
          >
            <X :size="11" aria-hidden="true" />
          </button>
        </div>
      </div>

      <div class="ws-gg-adv-field ws-gg-adv-field-path">
        <span class="ws-gg-field-label">{{ t("workspace.gitGraph.pathFilterLabel") }}</span>
        <div class="ws-gg-adv-input-wrap">
          <input
            v-model="pathDraft"
            type="text"
            class="ws-gg-adv-input ws-gg-mono"
            :placeholder="t('workspace.gitGraph.pathFilterPlaceholder')"
            :aria-label="t('workspace.gitGraph.pathFilterLabel')"
            data-testid="ws-gg-path-input"
            @keydown.enter.prevent="onApplyPathDraft"
          />
          <button
            v-if="pathDraft || gitGraph.activePathFilter.value"
            type="button"
            class="ws-gg-search-clear"
            :aria-label="t('workspace.gitGraph.clearPathFilter')"
            @click="onClearPathFilter"
          >
            <X :size="11" aria-hidden="true" />
          </button>
        </div>
        <button
          type="button"
          class="ws-gg-adv-apply-btn"
          data-testid="ws-gg-path-apply"
          @click="onApplyPathDraft"
        >
          {{ t("workspace.gitGraph.applyPathFilter") }}
        </button>
      </div>
    </div>

    <div
      v-if="gitGraph.activePathFilter.value && gitGraph.isSelectedRootGitRepo.value"
      class="ws-gg-file-history-banner"
      data-testid="ws-gg-file-history-banner"
    >
      <History :size="13" aria-hidden="true" />
      <span class="ws-gg-fh-label">{{ t("workspace.gitGraph.fileHistoryBanner") }}</span>
      <code class="ws-gg-fh-path" :title="gitGraph.activePathFilter.value">
        {{ gitGraph.activePathFilter.value }}
      </code>
      <button
        type="button"
        class="ws-gg-fh-clear-btn"
        data-testid="ws-gg-clear-path-filter"
        @click="onClearPathFilter"
      >
        <X :size="12" aria-hidden="true" />
        <span>{{ t("workspace.gitGraph.clearPathFilter") }}</span>
      </button>
    </div>

    <WorkspaceGitConflictBanner
      v-if="showConflictBanner"
      :in-progress-op="gitGraph.inProgressOp.value"
      :conflicted-files="effectiveConflictedFiles"
      :show-external-ide-button="showExternalIdeButton"
      :external-ide-label="externalIdeLabel"
      :busy="isActionBusy"
      @continue="onClickContinue"
      @abort="onClickAbort"
      @open-external="onOpenConflictExternal"
      @open-file="onOpenConflictFile"
    />

    <div
      v-if="workspace.rootsLoading.value && workspace.roots.value.length === 0"
      class="ws-gg-state"
      data-testid="ws-gg-loading"
    >
      <LoaderCircle class="ws-gg-spin" :size="18" aria-hidden="true" />
      <span>{{ t("workspace.gitGraph.loading") }}</span>
    </div>

    <div
      v-else-if="workspace.roots.value.length === 0"
      class="ws-gg-state"
      data-testid="ws-gg-no-roots"
    >
      <GitBranch :size="22" aria-hidden="true" />
      <p class="ws-gg-state-title">{{ t("workspace.gitGraph.noRoots") }}</p>
    </div>

    <div
      v-else-if="gitGraph.selectedRoot.value && !gitGraph.isSelectedRootGitRepo.value"
      class="ws-gg-state"
      data-testid="ws-gg-non-git"
    >
      <FileWarning :size="22" aria-hidden="true" />
      <p class="ws-gg-state-title">{{ t("workspace.gitGraph.nonGitRepoTitle") }}</p>
      <p class="ws-gg-state-hint">{{ t("workspace.gitGraph.nonGitRepoHint") }}</p>
    </div>

    <div
      v-else-if="gitGraph.logLoading.value && gitGraph.commits.value.length === 0"
      class="ws-gg-state"
      data-testid="ws-gg-loading"
    >
      <LoaderCircle class="ws-gg-spin" :size="18" aria-hidden="true" />
      <span>{{ t("workspace.gitGraph.loading") }}</span>
    </div>

    <div
      v-else-if="gitGraph.logError.value && gitGraph.commits.value.length === 0"
      class="ws-gg-state is-error"
      data-testid="ws-gg-error"
    >
      <AlertCircle :size="20" aria-hidden="true" />
      <p class="ws-gg-state-title">{{ t("workspace.gitGraph.loadError") }}</p>
      <button type="button" class="ws-gg-action-btn" @click="gitGraph.refresh()">
        {{ t("workspace.sidebar.retry") }}
      </button>
    </div>

    <div
      v-else-if="
        gitGraph.commits.value.length === 0 &&
        !showUncommittedRow &&
        visibleStashCount === 0 &&
        isFilteringActive
      "
      class="ws-gg-state"
      data-testid="ws-gg-empty-search"
    >
      <Search :size="20" aria-hidden="true" />
      <p class="ws-gg-state-title">
        {{
          gitGraph.activeSearchQuery.value
            ? t("workspace.gitGraph.emptySearchTitle")
            : t("workspace.gitGraph.emptyFilterTitle")
        }}
      </p>
      <button type="button" class="ws-gg-action-btn" @click="onClearAllFilters">
        {{
          gitGraph.activeSearchQuery.value && !hasOtherFiltersBesideSearch
            ? t("workspace.gitGraph.clearSearch")
            : t("workspace.gitGraph.clearAllFilters")
        }}
      </button>
    </div>

    <div
      v-else-if="
        gitGraph.commits.value.length === 0 && !showUncommittedRow && visibleStashCount === 0
      "
      class="ws-gg-state"
      data-testid="ws-gg-empty-repo"
    >
      <GitCommitHorizontal :size="22" aria-hidden="true" />
      <p class="ws-gg-state-title">{{ t("workspace.gitGraph.emptyRepoTitle") }}</p>
      <p class="ws-gg-state-hint">{{ t("workspace.gitGraph.emptyRepoHint") }}</p>
    </div>

    <div v-else class="ws-gg-body">
      <div class="ws-gg-main-pane">
        <div
          v-if="gitGraph.logError.value"
          class="ws-gg-inline-error"
          data-testid="ws-gg-inline-error"
        >
          <AlertCircle :size="13" aria-hidden="true" />
          <span>{{ t("workspace.gitGraph.loadError") }}</span>
          <button
            type="button"
            class="ws-gg-inline-retry"
            @click="gitGraph.hasMore.value ? gitGraph.loadMore() : gitGraph.refresh()"
          >
            {{ t("workspace.sidebar.retry") }}
          </button>
        </div>

        <ContextMenuRoot :modal="false">
          <ContextMenuTrigger as-child>
            <div
              ref="tableScrollRef"
              class="ws-gg-table-scroll"
              @scroll="onTableScroll"
              @contextmenu.capture="onTableContextMenuCapture"
            >
              <table class="ws-gg-table">
                <thead>
                  <tr>
                    <th
                      class="ws-gg-th ws-gg-th-graph"
                      scope="col"
                      :style="{ width: `${graphColumnWidth}px`, minWidth: `${graphColumnWidth}px` }"
                    >
                      {{ t("workspace.gitGraph.colGraph") }}
                    </th>
                    <th class="ws-gg-th ws-gg-th-desc" scope="col">
                      {{ t("workspace.gitGraph.colDescription") }}
                    </th>
                    <th class="ws-gg-th ws-gg-th-date" scope="col">
                      {{ t("workspace.gitGraph.colDate") }}
                    </th>
                    <th class="ws-gg-th ws-gg-th-author" scope="col">
                      {{ t("workspace.gitGraph.colAuthor") }}
                    </th>
                    <th class="ws-gg-th ws-gg-th-commit" scope="col">
                      {{ t("workspace.gitGraph.colCommit") }}
                    </th>
                  </tr>
                </thead>
                <tbody>
                  <tr
                    v-if="showUncommittedRow"
                    class="ws-gg-row ws-gg-uncommitted-row"
                    :class="{
                      'is-selected': gitGraph.uncommittedSelected.value,
                      'is-expanded':
                        gitGraph.uncommittedSelected.value || compareInlineAnchor === 'uncommitted',
                      'is-compare-head': Boolean(gitGraph.compareTarget.value?.headIsWorking),
                    }"
                    :aria-selected="
                      gitGraph.uncommittedSelected.value ||
                      Boolean(gitGraph.compareTarget.value?.headIsWorking)
                    "
                    :aria-expanded="
                      gitGraph.uncommittedSelected.value || compareInlineAnchor === 'uncommitted'
                    "
                    :data-commit-sha="GIT_GRAPH_UNCOMMITTED_SHA"
                    data-testid="ws-gg-uncommitted-row"
                    tabindex="0"
                    @click="onUncommittedRowClick($event)"
                    @keydown.enter.self.prevent="onToggleUncommittedRow"
                    @keydown.space.self.prevent="onToggleUncommittedRow"
                  >
                    <td
                      class="ws-gg-cell ws-gg-cell-graph"
                      :style="{ width: `${graphColumnWidth}px`, minWidth: `${graphColumnWidth}px` }"
                    >
                      <WorkspaceGitGraphSvgCell
                        :row="uncommittedRowLayout"
                        :max-lanes="graphMaxLanes"
                      />
                    </td>
                    <td class="ws-gg-cell ws-gg-cell-desc">
                      <div class="ws-gg-desc-inner">
                        <span
                          v-if="gitGraph.compareTarget.value?.headIsWorking"
                          class="ws-gg-compare-pill is-head"
                          data-testid="ws-gg-compare-head-badge"
                        >
                          {{ t("workspace.gitGraph.compareHeadBadge") }}
                        </span>
                        <span class="ws-gg-uncommitted-title">
                          {{
                            t("workspace.gitGraph.uncommittedChanges", {
                              count: filteredUncommittedFiles.length,
                            })
                          }}
                        </span>
                        <span v-if="uncommittedCounts.staged > 0" class="ws-gg-uc-badge is-staged">
                          {{
                            t("workspace.gitGraph.uncommittedStagedCount", {
                              count: uncommittedCounts.staged,
                            })
                          }}
                        </span>
                        <span
                          v-if="uncommittedCounts.unstaged > 0"
                          class="ws-gg-uc-badge is-unstaged"
                        >
                          {{
                            t("workspace.gitGraph.uncommittedUnstagedCount", {
                              count: uncommittedCounts.unstaged,
                            })
                          }}
                        </span>
                        <span
                          v-if="uncommittedCounts.conflicted > 0"
                          class="ws-gg-uc-badge is-conflicted"
                        >
                          {{
                            t("workspace.gitGraph.uncommittedConflictedCount", {
                              count: uncommittedCounts.conflicted,
                            })
                          }}
                        </span>
                      </div>
                    </td>
                    <td class="ws-gg-cell ws-gg-cell-date">—</td>
                    <td class="ws-gg-cell ws-gg-cell-author">
                      {{ t("workspace.gitGraph.uncommittedWorkingTreeLabel") }}
                    </td>
                    <td class="ws-gg-cell ws-gg-cell-commit">
                      <span class="ws-gg-sha-placeholder">*</span>
                    </td>
                  </tr>

                  <WorkspaceGitInlineDetailRow
                    v-if="showUncommittedRow && gitGraph.uncommittedSelected.value"
                    :row-layout="uncommittedRowLayout"
                    :max-lanes="graphMaxLanes"
                    :graph-column-width="graphColumnWidth"
                    :height-px="uncommittedInlineHeightPx"
                    :narrow="isInlineNarrow"
                    row-test-id="ws-gg-uncommitted-panel"
                    rail-test-id="ws-gg-uncommitted-inline-rail"
                    resizer-test-id="ws-gg-uncommitted-resizer"
                    :resizer-aria-label="t('workspace.gitGraph.uncommittedInlineResizerAria')"
                    @resize-start="onInlineResizerMouseDown"
                    @resize-reset="onResetInlineDetailHeight"
                  >
                    <div class="ws-gg-uc-inline-body" :class="{ 'is-narrow': isInlineNarrow }">
                      <div class="ws-gg-uc-inline-summary">
                        <p class="ws-gg-uc-inline-summary-text">
                          {{
                            gitGraph.pathFilter.value
                              ? t("workspace.gitGraph.uncommittedInlineFilteredSummary", {
                                  path: gitGraph.pathFilter.value,
                                })
                              : t("workspace.gitGraph.uncommittedInlineSummary")
                          }}
                        </p>

                        <div class="ws-gg-uc-inline-meta">
                          <span
                            v-if="uncommittedCounts.staged > 0"
                            class="ws-gg-uc-badge is-staged"
                          >
                            {{
                              t("workspace.gitGraph.uncommittedStagedCount", {
                                count: uncommittedCounts.staged,
                              })
                            }}
                          </span>
                          <span
                            v-if="uncommittedCounts.unstaged > 0"
                            class="ws-gg-uc-badge is-unstaged"
                          >
                            {{
                              t("workspace.gitGraph.uncommittedUnstagedCount", {
                                count: uncommittedCounts.unstaged,
                              })
                            }}
                          </span>
                          <span
                            v-if="uncommittedCounts.conflicted > 0"
                            class="ws-gg-uc-badge is-conflicted"
                          >
                            {{
                              t("workspace.gitGraph.uncommittedConflictedCount", {
                                count: uncommittedCounts.conflicted,
                              })
                            }}
                          </span>
                          <span
                            v-if="
                              uncommittedTotalStats.insertions > 0 ||
                              uncommittedTotalStats.deletions > 0
                            "
                            class="ws-gg-uc-inline-totals"
                          >
                            <span
                              v-if="uncommittedTotalStats.insertions > 0"
                              class="ws-gg-uc-stat-add"
                            >
                              +{{ uncommittedTotalStats.insertions }}
                            </span>
                            <span
                              v-if="uncommittedTotalStats.deletions > 0"
                              class="ws-gg-uc-stat-del"
                            >
                              -{{ uncommittedTotalStats.deletions }}
                            </span>
                          </span>
                        </div>

                        <div class="ws-gg-uc-inline-footer">
                          <p class="ws-gg-uc-inline-hint">
                            {{ t("workspace.gitGraph.uncommittedDetailHint") }}
                          </p>
                          <button
                            type="button"
                            class="ws-gg-uc-inline-stash-btn"
                            :disabled="isActionBusy"
                            data-testid="ws-gg-uncommitted-stash-btn"
                            @click="onContextOpenStashPush"
                          >
                            <Archive :size="12" aria-hidden="true" />
                            <span>{{ t("workspace.gitGraph.menuStashPush") }}</span>
                          </button>
                        </div>
                      </div>

                      <div class="ws-gg-uc-inline-files">
                        <WorkspaceGitChangedFiles
                          ref="uncommittedFilesRef"
                          variant="inline"
                          :view-mode="uncommittedFilesViewMode"
                          :show-filter="uncommittedFilterOpen"
                          :files="filteredUncommittedFiles"
                          :total-files="filteredUncommittedFiles.length"
                          :truncated="Boolean(currentRootChanges?.truncated)"
                          mode="uncommitted"
                          :can-view-snapshot="false"
                          @select-file="onOpenUncommittedFileDiff"
                          @view-working-file="onOpenWorkingFile"
                          @view-file-history="onViewFileHistory"
                          @update:view-mode="setUncommittedFilesViewMode"
                        />
                      </div>

                      <div class="ws-gg-uc-inline-rail" role="toolbar">
                        <button
                          type="button"
                          class="ws-gg-uc-rail-btn"
                          :title="t('workspace.gitGraph.detailClose')"
                          :aria-label="t('workspace.gitGraph.detailClose')"
                          data-testid="ws-gg-uncommitted-close"
                          @click="gitGraph.selectUncommitted(false)"
                        >
                          <X :size="14" aria-hidden="true" />
                        </button>

                        <button
                          type="button"
                          class="ws-gg-uc-rail-btn"
                          :class="{ 'is-active': uncommittedFilesViewMode === 'tree' }"
                          :title="t('workspace.gitGraph.filesViewTree')"
                          :aria-label="t('workspace.gitGraph.filesViewTree')"
                          :aria-pressed="uncommittedFilesViewMode === 'tree'"
                          data-testid="ws-gg-uncommitted-view-tree"
                          @click="setUncommittedFilesViewMode('tree')"
                        >
                          <FolderTree :size="13" aria-hidden="true" />
                        </button>

                        <button
                          type="button"
                          class="ws-gg-uc-rail-btn"
                          :class="{ 'is-active': uncommittedFilesViewMode === 'list' }"
                          :title="t('workspace.gitGraph.filesViewList')"
                          :aria-label="t('workspace.gitGraph.filesViewList')"
                          :aria-pressed="uncommittedFilesViewMode === 'list'"
                          data-testid="ws-gg-uncommitted-view-list"
                          @click="setUncommittedFilesViewMode('list')"
                        >
                          <List :size="13" aria-hidden="true" />
                        </button>

                        <span class="ws-gg-uc-rail-sep" aria-hidden="true" />

                        <button
                          v-if="uncommittedFilesViewMode === 'tree' && uncommittedHasDirs"
                          type="button"
                          class="ws-gg-uc-rail-btn"
                          :title="
                            uncommittedAllDirsExpanded
                              ? t('workspace.gitGraph.filesCollapseAll')
                              : t('workspace.gitGraph.filesExpandAll')
                          "
                          :aria-label="
                            uncommittedAllDirsExpanded
                              ? t('workspace.gitGraph.filesCollapseAll')
                              : t('workspace.gitGraph.filesExpandAll')
                          "
                          data-testid="ws-gg-uncommitted-expand-toggle"
                          @click="onToggleUncommittedExpandAll"
                        >
                          <ChevronsDownUp
                            v-if="uncommittedAllDirsExpanded"
                            :size="13"
                            aria-hidden="true"
                          />
                          <ChevronsUpDown v-else :size="13" aria-hidden="true" />
                        </button>

                        <button
                          type="button"
                          class="ws-gg-uc-rail-btn"
                          :class="{ 'is-active': uncommittedFilterOpen }"
                          :title="t('workspace.gitGraph.uncommittedInlineFilterToggle')"
                          :aria-label="t('workspace.gitGraph.uncommittedInlineFilterToggle')"
                          :aria-pressed="uncommittedFilterOpen"
                          data-testid="ws-gg-uncommitted-filter-toggle"
                          @click="onToggleUncommittedFilter"
                        >
                          <Search :size="13" aria-hidden="true" />
                        </button>
                      </div>
                    </div>
                  </WorkspaceGitInlineDetailRow>

                  <WorkspaceGitInlineDetailRow
                    v-else-if="
                      (showUncommittedRow && compareInlineAnchor === 'uncommitted') ||
                      compareInlineAnchor === 'fallback'
                    "
                    :row-layout="
                      compareInlineAnchor === 'uncommitted' ? uncommittedRowLayout : null
                    "
                    :max-lanes="graphMaxLanes"
                    :graph-column-width="graphColumnWidth"
                    :height-px="compareInlineHeightPx"
                    :narrow="isInlineNarrow"
                    row-test-id="ws-gg-compare-panel"
                    rail-test-id="ws-gg-compare-inline-rail"
                    resizer-test-id="ws-gg-compare-resizer"
                    :resizer-aria-label="t('workspace.gitGraph.detailResizerAria')"
                    @resize-start="onInlineResizerMouseDown"
                    @resize-reset="onResetInlineDetailHeight"
                  >
                    <div class="ws-gg-uc-inline-body" :class="{ 'is-narrow': isInlineNarrow }">
                      <div class="ws-gg-uc-inline-summary">
                        <div class="ws-gg-inline-panel-head">
                          <ArrowLeftRight :size="13" aria-hidden="true" />
                          <span class="ws-gg-mono ws-gg-inline-panel-title">
                            {{ compareHeaderTitle }}
                          </span>
                        </div>

                        <div
                          v-if="gitGraph.compareLoading.value && !gitGraph.compareDetail.value"
                          class="ws-gg-panel-state"
                          data-testid="ws-gg-compare-loading"
                        >
                          <LoaderCircle class="ws-gg-spin" :size="16" aria-hidden="true" />
                          <span>{{ t("workspace.gitGraph.compareLoading") }}</span>
                        </div>

                        <div
                          v-else-if="gitGraph.compareError.value && !gitGraph.compareDetail.value"
                          class="ws-gg-panel-state is-error"
                          data-testid="ws-gg-compare-error"
                        >
                          <AlertCircle :size="16" aria-hidden="true" />
                          <span>{{ t("workspace.gitGraph.compareLoadError") }}</span>
                          <button type="button" class="ws-gg-action-btn" @click="onRetryCompare">
                            {{ t("workspace.sidebar.retry") }}
                          </button>
                        </div>

                        <template v-else-if="gitGraph.compareDetail.value">
                          <div class="ws-gg-compare-inline-endpoints">
                            <div class="ws-gg-compare-endpoint">
                              <span class="ws-gg-compare-pill is-base">
                                {{ t("workspace.gitGraph.compareBaseBadge") }}
                              </span>
                              <span class="ws-gg-mono">{{
                                gitGraph.compareDetail.value.baseCommit.shortSha
                              }}</span>
                              <span class="ws-gg-compare-subject">
                                {{
                                  gitGraph.compareDetail.value.baseCommit.subject ||
                                  t("workspace.gitGraph.noSubject")
                                }}
                              </span>
                            </div>
                            <div class="ws-gg-compare-endpoint">
                              <span class="ws-gg-compare-pill is-head">
                                {{ t("workspace.gitGraph.compareHeadBadge") }}
                              </span>
                              <template v-if="gitGraph.compareDetail.value.headIsWorking">
                                <span class="ws-gg-compare-subject">
                                  {{ t("workspace.gitGraph.compareDiffWorkingLabel") }}
                                </span>
                              </template>
                              <template v-else-if="gitGraph.compareDetail.value.headCommit">
                                <span class="ws-gg-mono">
                                  {{ gitGraph.compareDetail.value.headCommit.shortSha }}
                                </span>
                                <span class="ws-gg-compare-subject">
                                  {{
                                    gitGraph.compareDetail.value.headCommit.subject ||
                                    t("workspace.gitGraph.noSubject")
                                  }}
                                </span>
                              </template>
                            </div>
                          </div>

                          <div class="ws-gg-uc-inline-footer">
                            <div class="ws-gg-inline-stats-caption">
                              <span>
                                {{
                                  t("workspace.gitGraph.filesChanged", {
                                    count: gitGraph.compareDetail.value.totalFiles,
                                  })
                                }}
                              </span>
                              <span
                                v-if="gitGraph.compareDetail.value.stats.insertions > 0"
                                class="ws-gg-uc-stat-add"
                              >
                                +{{ gitGraph.compareDetail.value.stats.insertions }}
                              </span>
                              <span
                                v-if="gitGraph.compareDetail.value.stats.deletions > 0"
                                class="ws-gg-uc-stat-del"
                              >
                                -{{ gitGraph.compareDetail.value.stats.deletions }}
                              </span>
                            </div>
                            <button
                              v-if="
                                gitGraph.compareTarget.value &&
                                !gitGraph.compareTarget.value.headIsWorking
                              "
                              type="button"
                              class="ws-gg-uc-inline-stash-btn"
                              :disabled="gitGraph.compareLoading.value"
                              data-testid="ws-gg-compare-swap"
                              @click="gitGraph.swapCompareDirection()"
                            >
                              <ArrowLeftRight :size="12" aria-hidden="true" />
                              <span>{{ t("workspace.gitGraph.compareSwapDirection") }}</span>
                            </button>
                          </div>
                        </template>
                      </div>

                      <div class="ws-gg-uc-inline-files">
                        <WorkspaceGitChangedFiles
                          v-if="gitGraph.compareDetail.value"
                          ref="compareFilesRef"
                          variant="inline"
                          :view-mode="uncommittedFilesViewMode"
                          :show-filter="compareFilterOpen"
                          :files="gitGraph.compareDetail.value.files"
                          :total-files="gitGraph.compareDetail.value.totalFiles"
                          :truncated="gitGraph.compareDetail.value.truncated"
                          :stats="gitGraph.compareDetail.value.stats"
                          :empty-text="t('workspace.gitGraph.compareNoChanges')"
                          mode="compare"
                          :can-view-snapshot="false"
                          @select-file="onOpenCompareDiff"
                          @view-working-file="onOpenWorkingFile"
                          @view-file-history="onViewFileHistory"
                          @update:view-mode="setUncommittedFilesViewMode"
                        />
                      </div>

                      <div class="ws-gg-uc-inline-rail" role="toolbar">
                        <button
                          type="button"
                          class="ws-gg-uc-rail-btn"
                          :title="t('workspace.gitGraph.compareClose')"
                          :aria-label="t('workspace.gitGraph.compareClose')"
                          data-testid="ws-gg-compare-close"
                          @click="gitGraph.clearCompare()"
                        >
                          <X :size="14" aria-hidden="true" />
                        </button>
                        <button
                          type="button"
                          class="ws-gg-uc-rail-btn"
                          :class="{ 'is-active': uncommittedFilesViewMode === 'tree' }"
                          :title="t('workspace.gitGraph.filesViewTree')"
                          :aria-label="t('workspace.gitGraph.filesViewTree')"
                          :aria-pressed="uncommittedFilesViewMode === 'tree'"
                          @click="setUncommittedFilesViewMode('tree')"
                        >
                          <FolderTree :size="13" aria-hidden="true" />
                        </button>
                        <button
                          type="button"
                          class="ws-gg-uc-rail-btn"
                          :class="{ 'is-active': uncommittedFilesViewMode === 'list' }"
                          :title="t('workspace.gitGraph.filesViewList')"
                          :aria-label="t('workspace.gitGraph.filesViewList')"
                          :aria-pressed="uncommittedFilesViewMode === 'list'"
                          @click="setUncommittedFilesViewMode('list')"
                        >
                          <List :size="13" aria-hidden="true" />
                        </button>
                        <span class="ws-gg-uc-rail-sep" aria-hidden="true" />
                        <button
                          type="button"
                          class="ws-gg-uc-rail-btn"
                          :class="{ 'is-active': compareFilterOpen }"
                          :title="t('workspace.gitGraph.filesFilterPlaceholder')"
                          :aria-label="t('workspace.gitGraph.filesFilterPlaceholder')"
                          :aria-pressed="compareFilterOpen"
                          @click="onToggleCompareFilter"
                        >
                          <Search :size="13" aria-hidden="true" />
                        </button>
                      </div>
                    </div>
                  </WorkspaceGitInlineDetailRow>

                  <template v-for="item in displayRows" :key="item.key">
                    <template v-if="item.kind === 'stash'">
                      <tr
                        class="ws-gg-row ws-gg-stash-row"
                        :class="{
                          'is-selected': gitGraph.selectedStashIndex.value === item.stash.index,
                          'is-expanded': gitGraph.selectedStashIndex.value === item.stash.index,
                        }"
                        :aria-selected="gitGraph.selectedStashIndex.value === item.stash.index"
                        :aria-expanded="gitGraph.selectedStashIndex.value === item.stash.index"
                        :data-stash-index="item.stash.index"
                        data-testid="ws-gg-stash-row"
                        tabindex="0"
                        @click="onToggleStashRow(item.stash.index)"
                        @keydown.enter.self.prevent="onToggleStashRow(item.stash.index)"
                        @keydown.space.self.prevent="onToggleStashRow(item.stash.index)"
                      >
                        <td
                          class="ws-gg-cell ws-gg-cell-graph"
                          :style="{
                            width: `${graphColumnWidth}px`,
                            minWidth: `${graphColumnWidth}px`,
                          }"
                        >
                          <WorkspaceGitGraphSvgCell :row="item.layout" :max-lanes="graphMaxLanes" />
                        </td>
                        <td class="ws-gg-cell ws-gg-cell-desc">
                          <div class="ws-gg-desc-inner">
                            <span
                              class="ws-gg-ref-badge is-stash"
                              :title="item.stash.selector"
                              data-testid="ws-gg-stash-badge"
                            >
                              <Archive :size="10" aria-hidden="true" />
                              <span>{{ item.stash.selector }}</span>
                            </span>
                            <span
                              class="ws-gg-subject"
                              :class="{ 'is-empty': !item.stash.message }"
                              :title="
                                item.stash.message || t('workspace.gitGraph.stashDefaultMessage')
                              "
                            >
                              {{
                                item.stash.message || t("workspace.gitGraph.stashDefaultMessage")
                              }}
                            </span>
                          </div>
                        </td>
                        <td
                          class="ws-gg-cell ws-gg-cell-date"
                          :title="formatFullCommitDate(item.stash.createdAt)"
                        >
                          {{ formatShortCommitDate(item.stash.createdAt) }}
                        </td>
                        <td
                          class="ws-gg-cell ws-gg-cell-author"
                          :title="item.stash.branchName || t('workspace.gitGraph.stashBadge')"
                        >
                          {{ item.stash.branchName || t("workspace.gitGraph.stashBadge") }}
                        </td>
                        <td class="ws-gg-cell ws-gg-cell-commit">
                          <button
                            type="button"
                            class="ws-gg-sha-btn"
                            :class="{ 'is-copied': copiedSha === item.stash.sha }"
                            :title="
                              copiedSha === item.stash.sha
                                ? t('workspace.gitGraph.copiedSha', { sha: item.stash.shortSha })
                                : t('workspace.gitGraph.copySha', { sha: item.stash.sha })
                            "
                            :aria-label="
                              copiedSha === item.stash.sha
                                ? t('workspace.gitGraph.copiedSha', { sha: item.stash.shortSha })
                                : t('workspace.gitGraph.copySha', { sha: item.stash.sha })
                            "
                            data-testid="ws-gg-copy-stash-sha"
                            @click.stop="copyCommitSha(item.stash.sha)"
                          >
                            <span class="ws-gg-sha-text">{{ item.stash.shortSha }}</span>
                            <Check
                              v-if="copiedSha === item.stash.sha"
                              :size="11"
                              aria-hidden="true"
                            />
                            <Copy v-else class="ws-gg-copy-icon" :size="11" aria-hidden="true" />
                          </button>
                        </td>
                      </tr>

                      <WorkspaceGitInlineDetailRow
                        v-if="gitGraph.selectedStashIndex.value === item.stash.index"
                        :row-layout="item.layout"
                        :max-lanes="graphMaxLanes"
                        :graph-column-width="graphColumnWidth"
                        :height-px="stashInlineHeightPx"
                        :narrow="isInlineNarrow"
                        row-test-id="ws-gg-stash-panel"
                        rail-test-id="ws-gg-stash-inline-rail"
                        resizer-test-id="ws-gg-stash-resizer"
                        :resizer-aria-label="t('workspace.gitGraph.detailResizerAria')"
                        @resize-start="onInlineResizerMouseDown"
                        @resize-reset="onResetInlineDetailHeight"
                      >
                        <div class="ws-gg-uc-inline-body" :class="{ 'is-narrow': isInlineNarrow }">
                          <div class="ws-gg-uc-inline-summary">
                            <div class="ws-gg-inline-panel-head">
                              <Archive :size="13" aria-hidden="true" />
                              <span class="ws-gg-mono ws-gg-inline-panel-title">
                                {{ activeStashSelector }}
                              </span>
                            </div>

                            <div
                              v-if="
                                gitGraph.stashDetailLoading.value && !gitGraph.stashDetail.value
                              "
                              class="ws-gg-panel-state"
                              data-testid="ws-gg-stash-loading"
                            >
                              <LoaderCircle class="ws-gg-spin" :size="16" aria-hidden="true" />
                              <span>{{ t("workspace.gitGraph.stashDetailLoading") }}</span>
                            </div>

                            <div
                              v-else-if="
                                gitGraph.stashDetailError.value && !gitGraph.stashDetail.value
                              "
                              class="ws-gg-panel-state is-error"
                              data-testid="ws-gg-stash-error"
                            >
                              <AlertCircle :size="16" aria-hidden="true" />
                              <span>{{ t("workspace.gitGraph.stashDetailLoadError") }}</span>
                              <button
                                type="button"
                                class="ws-gg-action-btn"
                                @click="onRetryStashDetail"
                              >
                                {{ t("workspace.sidebar.retry") }}
                              </button>
                            </div>

                            <template v-else-if="gitGraph.stashDetail.value">
                              <p class="ws-gg-uc-inline-summary-text">
                                {{
                                  gitGraph.stashDetail.value.message ||
                                  t("workspace.gitGraph.stashDefaultMessage")
                                }}
                              </p>

                              <div class="ws-gg-stash-inline-meta">
                                <span class="ws-gg-stash-meta-item">
                                  <span class="ws-gg-stash-meta-label">
                                    {{ t("workspace.gitGraph.stashDetailParentLabel") }}:
                                  </span>
                                  <button
                                    type="button"
                                    class="ws-gg-stash-parent-link ws-gg-mono"
                                    @click="onSelectParent(gitGraph.stashDetail.value.parentSha)"
                                  >
                                    {{ gitGraph.stashDetail.value.parentSha.slice(0, 8) }}
                                  </button>
                                </span>
                                <span
                                  v-if="gitGraph.stashDetail.value.branchName"
                                  class="ws-gg-stash-meta-item"
                                >
                                  <span class="ws-gg-stash-meta-label">
                                    {{ t("workspace.gitGraph.stashDetailBranchLabel") }}:
                                  </span>
                                  <span>{{ gitGraph.stashDetail.value.branchName }}</span>
                                </span>
                                <span
                                  v-if="gitGraph.stashDetail.value.createdAt"
                                  class="ws-gg-stash-meta-item"
                                >
                                  <span class="ws-gg-stash-meta-label">
                                    {{ t("workspace.gitGraph.stashDetailCreatedLabel") }}:
                                  </span>
                                  <span>{{
                                    formatFullCommitDate(gitGraph.stashDetail.value.createdAt)
                                  }}</span>
                                </span>
                              </div>

                              <div v-if="activeStashSummary" class="ws-gg-stash-inline-actions">
                                <button
                                  type="button"
                                  class="ws-gg-panel-btn"
                                  :disabled="isActionBusy"
                                  data-testid="ws-gg-stash-panel-apply"
                                  @click="onContextStashApply(activeStashSummary)"
                                >
                                  {{ t("workspace.gitGraph.menuStashApply") }}
                                </button>
                                <button
                                  type="button"
                                  class="ws-gg-panel-btn"
                                  :disabled="isActionBusy"
                                  data-testid="ws-gg-stash-panel-pop"
                                  @click="onContextStashPop(activeStashSummary)"
                                >
                                  {{ t("workspace.gitGraph.menuStashPop") }}
                                </button>
                                <button
                                  type="button"
                                  class="ws-gg-panel-btn is-danger"
                                  :disabled="isActionBusy"
                                  data-testid="ws-gg-stash-panel-drop"
                                  @click="onContextStashDrop(activeStashSummary)"
                                >
                                  {{ t("workspace.gitGraph.menuStashDrop") }}
                                </button>
                              </div>
                            </template>
                          </div>

                          <div class="ws-gg-uc-inline-files">
                            <WorkspaceGitChangedFiles
                              v-if="gitGraph.stashDetail.value"
                              ref="stashFilesRef"
                              variant="inline"
                              :view-mode="uncommittedFilesViewMode"
                              :show-filter="stashFilterOpen"
                              :files="gitGraph.stashDetail.value.files"
                              :total-files="gitGraph.stashDetail.value.totalFiles"
                              :truncated="gitGraph.stashDetail.value.truncated"
                              :stats="gitGraph.stashDetail.value.stats"
                              :empty-text="t('workspace.gitGraph.stashNoChangedFiles')"
                              mode="stash"
                              :can-view-snapshot="false"
                              @select-file="onOpenStashFileDiff"
                              @view-working-file="onOpenWorkingFile"
                              @view-file-history="onViewFileHistory"
                              @update:view-mode="setUncommittedFilesViewMode"
                            />
                          </div>

                          <div class="ws-gg-uc-inline-rail" role="toolbar">
                            <button
                              type="button"
                              class="ws-gg-uc-rail-btn"
                              :title="t('workspace.gitGraph.detailClose')"
                              :aria-label="t('workspace.gitGraph.detailClose')"
                              data-testid="ws-gg-stash-close"
                              @click="gitGraph.selectStash(null)"
                            >
                              <X :size="14" aria-hidden="true" />
                            </button>
                            <button
                              type="button"
                              class="ws-gg-uc-rail-btn"
                              :class="{ 'is-active': uncommittedFilesViewMode === 'tree' }"
                              :title="t('workspace.gitGraph.filesViewTree')"
                              :aria-label="t('workspace.gitGraph.filesViewTree')"
                              :aria-pressed="uncommittedFilesViewMode === 'tree'"
                              @click="setUncommittedFilesViewMode('tree')"
                            >
                              <FolderTree :size="13" aria-hidden="true" />
                            </button>
                            <button
                              type="button"
                              class="ws-gg-uc-rail-btn"
                              :class="{ 'is-active': uncommittedFilesViewMode === 'list' }"
                              :title="t('workspace.gitGraph.filesViewList')"
                              :aria-label="t('workspace.gitGraph.filesViewList')"
                              :aria-pressed="uncommittedFilesViewMode === 'list'"
                              @click="setUncommittedFilesViewMode('list')"
                            >
                              <List :size="13" aria-hidden="true" />
                            </button>
                            <span class="ws-gg-uc-rail-sep" aria-hidden="true" />
                            <button
                              type="button"
                              class="ws-gg-uc-rail-btn"
                              :class="{ 'is-active': stashFilterOpen }"
                              :title="t('workspace.gitGraph.filesFilterPlaceholder')"
                              :aria-label="t('workspace.gitGraph.filesFilterPlaceholder')"
                              :aria-pressed="stashFilterOpen"
                              @click="onToggleStashFilter"
                            >
                              <Search :size="13" aria-hidden="true" />
                            </button>
                          </div>
                        </div>
                      </WorkspaceGitInlineDetailRow>
                    </template>

                    <template v-else>
                      <tr
                        class="ws-gg-row"
                        :class="commitRowClass(item.commit.sha)"
                        :aria-selected="isRowSelectedOrCompared(item.commit.sha)"
                        :aria-expanded="
                          item.commit.sha === gitGraph.selectedCommitSha.value ||
                          compareInlineAnchor === item.commit.sha
                        "
                        :data-commit-sha="item.commit.sha"
                        data-testid="ws-gg-row"
                        tabindex="0"
                        @click="onCommitRowClick($event, item.commit.sha)"
                        @keydown.enter.self.prevent="onToggleCommitRow(item.commit.sha)"
                        @keydown.space.self.prevent="onToggleCommitRow(item.commit.sha)"
                      >
                        <td
                          class="ws-gg-cell ws-gg-cell-graph"
                          :style="{
                            width: `${graphColumnWidth}px`,
                            minWidth: `${graphColumnWidth}px`,
                          }"
                        >
                          <WorkspaceGitGraphSvgCell
                            v-if="item.layout"
                            :row="item.layout"
                            :max-lanes="graphMaxLanes"
                          />
                        </td>
                        <td class="ws-gg-cell ws-gg-cell-desc">
                          <div class="ws-gg-desc-inner">
                            <span
                              v-if="gitGraph.compareTarget.value?.baseSha === item.commit.sha"
                              class="ws-gg-compare-pill is-base"
                              data-testid="ws-gg-compare-base-badge"
                            >
                              {{ t("workspace.gitGraph.compareBaseBadge") }}
                            </span>
                            <span
                              v-else-if="
                                !gitGraph.compareTarget.value?.headIsWorking &&
                                gitGraph.compareTarget.value?.headSha === item.commit.sha
                              "
                              class="ws-gg-compare-pill is-head"
                              data-testid="ws-gg-compare-head-badge"
                            >
                              {{ t("workspace.gitGraph.compareHeadBadge") }}
                            </span>
                            <span
                              v-else-if="
                                !gitGraph.compareTarget.value &&
                                gitGraph.compareAnchorSha.value === item.commit.sha
                              "
                              class="ws-gg-compare-pill is-anchor"
                              data-testid="ws-gg-compare-anchor-badge"
                            >
                              {{ t("workspace.gitGraph.compareAnchorBadge") }}
                            </span>

                            <span
                              v-if="item.commit.isHead && gitGraph.isDetached.value"
                              class="ws-gg-ref-badge is-head"
                              data-testid="ws-gg-ref-badge"
                            >
                              {{ t("workspace.gitGraph.headBadge") }}
                            </span>
                            <span
                              v-for="refItem in item.commit.refs"
                              :key="refItem.fullName"
                              class="ws-gg-ref-badge"
                              :class="refBadgeClass(refItem)"
                              :title="formatRefBadgeTitle(refItem)"
                              :data-ref-full-name="refItem.fullName"
                              data-testid="ws-gg-ref-badge"
                            >
                              <Tag v-if="refItem.kind === 'tag'" :size="10" aria-hidden="true" />
                              <Globe
                                v-else-if="refItem.kind === 'remote'"
                                :size="10"
                                aria-hidden="true"
                              />
                              <GitBranch v-else :size="10" aria-hidden="true" />
                              <span class="ws-gg-ref-name">{{ refItem.name }}</span>
                              <span
                                v-if="hasOtherWorktreeCheckout(refItem)"
                                class="ws-gg-worktree-badge"
                                :title="formatWorktreeTooltip(refItem.checkedOutWorktree!)"
                                data-testid="ws-gg-worktree-badge"
                              >
                                <FolderGit2 :size="10" aria-hidden="true" />
                                <span>{{ formatWorktreeLabel(refItem.checkedOutWorktree!) }}</span>
                              </span>
                            </span>
                            <span
                              class="ws-gg-subject"
                              :class="{ 'is-empty': !item.commit.subject }"
                              :title="item.commit.subject || t('workspace.gitGraph.noSubject')"
                            >
                              {{ item.commit.subject || t("workspace.gitGraph.noSubject") }}
                            </span>
                          </div>
                        </td>
                        <td
                          class="ws-gg-cell ws-gg-cell-date"
                          :title="formatFullCommitDate(item.commit.committedAt)"
                        >
                          {{ formatShortCommitDate(item.commit.committedAt) }}
                        </td>
                        <td
                          class="ws-gg-cell ws-gg-cell-author"
                          :title="
                            formatAuthorTitle(item.commit.authorName, item.commit.authorEmail)
                          "
                        >
                          {{ item.commit.authorName }}
                        </td>
                        <td class="ws-gg-cell ws-gg-cell-commit">
                          <button
                            type="button"
                            class="ws-gg-sha-btn"
                            :class="{ 'is-copied': copiedSha === item.commit.sha }"
                            :title="
                              copiedSha === item.commit.sha
                                ? t('workspace.gitGraph.copiedSha', { sha: item.commit.shortSha })
                                : t('workspace.gitGraph.copySha', { sha: item.commit.sha })
                            "
                            :aria-label="
                              copiedSha === item.commit.sha
                                ? t('workspace.gitGraph.copiedSha', { sha: item.commit.shortSha })
                                : t('workspace.gitGraph.copySha', { sha: item.commit.sha })
                            "
                            data-testid="ws-gg-copy-sha"
                            @click.stop="copyCommitSha(item.commit.sha)"
                          >
                            <span class="ws-gg-sha-text">{{ item.commit.shortSha }}</span>
                            <Check
                              v-if="copiedSha === item.commit.sha"
                              :size="11"
                              aria-hidden="true"
                            />
                            <Copy v-else class="ws-gg-copy-icon" :size="11" aria-hidden="true" />
                          </button>
                        </td>
                      </tr>

                      <WorkspaceGitInlineDetailRow
                        v-if="gitGraph.selectedCommitSha.value === item.commit.sha"
                        :row-layout="item.layout ?? null"
                        :max-lanes="graphMaxLanes"
                        :graph-column-width="graphColumnWidth"
                        :height-px="commitInlineHeightPx"
                        :narrow="isInlineNarrow"
                        rail-test-id="ws-gg-commit-inline-rail"
                        resizer-test-id="ws-gg-commit-resizer"
                        :resizer-aria-label="t('workspace.gitGraph.detailResizerAria')"
                        @resize-start="onInlineResizerMouseDown"
                        @resize-reset="onResetInlineDetailHeight"
                      >
                        <WorkspaceGitCommitDetail
                          :detail="gitGraph.commitDetail.value"
                          :loading="gitGraph.commitDetailLoading.value"
                          :error="gitGraph.commitDetailError.value"
                          :selected-sha="gitGraph.selectedCommitSha.value"
                          :selected-commit-summary="gitGraph.selectedCommit.value"
                          :selected-parent-index="gitGraph.selectedParentIndex.value"
                          :parent-out-of-view-hint="parentOutOfViewHint"
                          :can-quote-to-chat="canQuoteToChat"
                          :narrow="isInlineNarrow"
                          :files-view-mode="uncommittedFilesViewMode"
                          @close="onCloseDetail"
                          @retry="onRetryDetail"
                          @select-parent="onSelectParent"
                          @select-parent-index="gitGraph.selectCommitParentIndex"
                          @open-commit-diff="onOpenCommitDiff"
                          @open-commit-file="onOpenCommitFile"
                          @open-working-file="onOpenWorkingFile"
                          @view-file-history="onViewFileHistory"
                          @quote-commit="emit('quote-commit', $event)"
                          @update:files-view-mode="setUncommittedFilesViewMode"
                        />
                      </WorkspaceGitInlineDetailRow>

                      <WorkspaceGitInlineDetailRow
                        v-else-if="compareInlineAnchor === item.commit.sha"
                        :row-layout="item.layout ?? null"
                        :max-lanes="graphMaxLanes"
                        :graph-column-width="graphColumnWidth"
                        :height-px="compareInlineHeightPx"
                        :narrow="isInlineNarrow"
                        row-test-id="ws-gg-compare-panel"
                        rail-test-id="ws-gg-compare-inline-rail"
                        resizer-test-id="ws-gg-compare-resizer"
                        :resizer-aria-label="t('workspace.gitGraph.detailResizerAria')"
                        @resize-start="onInlineResizerMouseDown"
                        @resize-reset="onResetInlineDetailHeight"
                      >
                        <div class="ws-gg-uc-inline-body" :class="{ 'is-narrow': isInlineNarrow }">
                          <div class="ws-gg-uc-inline-summary">
                            <div class="ws-gg-inline-panel-head">
                              <ArrowLeftRight :size="13" aria-hidden="true" />
                              <span class="ws-gg-mono ws-gg-inline-panel-title">
                                {{ compareHeaderTitle }}
                              </span>
                            </div>

                            <div
                              v-if="gitGraph.compareLoading.value && !gitGraph.compareDetail.value"
                              class="ws-gg-panel-state"
                              data-testid="ws-gg-compare-loading"
                            >
                              <LoaderCircle class="ws-gg-spin" :size="16" aria-hidden="true" />
                              <span>{{ t("workspace.gitGraph.compareLoading") }}</span>
                            </div>

                            <div
                              v-else-if="
                                gitGraph.compareError.value && !gitGraph.compareDetail.value
                              "
                              class="ws-gg-panel-state is-error"
                              data-testid="ws-gg-compare-error"
                            >
                              <AlertCircle :size="16" aria-hidden="true" />
                              <span>{{ t("workspace.gitGraph.compareLoadError") }}</span>
                              <button
                                type="button"
                                class="ws-gg-action-btn"
                                @click="onRetryCompare"
                              >
                                {{ t("workspace.sidebar.retry") }}
                              </button>
                            </div>

                            <template v-else-if="gitGraph.compareDetail.value">
                              <div class="ws-gg-compare-inline-endpoints">
                                <div class="ws-gg-compare-endpoint">
                                  <span class="ws-gg-compare-pill is-base">
                                    {{ t("workspace.gitGraph.compareBaseBadge") }}
                                  </span>
                                  <span class="ws-gg-mono">{{
                                    gitGraph.compareDetail.value.baseCommit.shortSha
                                  }}</span>
                                  <span class="ws-gg-compare-subject">
                                    {{
                                      gitGraph.compareDetail.value.baseCommit.subject ||
                                      t("workspace.gitGraph.noSubject")
                                    }}
                                  </span>
                                </div>
                                <div class="ws-gg-compare-endpoint">
                                  <span class="ws-gg-compare-pill is-head">
                                    {{ t("workspace.gitGraph.compareHeadBadge") }}
                                  </span>
                                  <template v-if="gitGraph.compareDetail.value.headIsWorking">
                                    <span class="ws-gg-compare-subject">
                                      {{ t("workspace.gitGraph.compareDiffWorkingLabel") }}
                                    </span>
                                  </template>
                                  <template v-else-if="gitGraph.compareDetail.value.headCommit">
                                    <span class="ws-gg-mono">
                                      {{ gitGraph.compareDetail.value.headCommit.shortSha }}
                                    </span>
                                    <span class="ws-gg-compare-subject">
                                      {{
                                        gitGraph.compareDetail.value.headCommit.subject ||
                                        t("workspace.gitGraph.noSubject")
                                      }}
                                    </span>
                                  </template>
                                </div>
                              </div>

                              <div class="ws-gg-uc-inline-footer">
                                <div class="ws-gg-inline-stats-caption">
                                  <span>
                                    {{
                                      t("workspace.gitGraph.filesChanged", {
                                        count: gitGraph.compareDetail.value.totalFiles,
                                      })
                                    }}
                                  </span>
                                  <span
                                    v-if="gitGraph.compareDetail.value.stats.insertions > 0"
                                    class="ws-gg-uc-stat-add"
                                  >
                                    +{{ gitGraph.compareDetail.value.stats.insertions }}
                                  </span>
                                  <span
                                    v-if="gitGraph.compareDetail.value.stats.deletions > 0"
                                    class="ws-gg-uc-stat-del"
                                  >
                                    -{{ gitGraph.compareDetail.value.stats.deletions }}
                                  </span>
                                </div>
                                <button
                                  v-if="
                                    gitGraph.compareTarget.value &&
                                    !gitGraph.compareTarget.value.headIsWorking
                                  "
                                  type="button"
                                  class="ws-gg-uc-inline-stash-btn"
                                  :disabled="gitGraph.compareLoading.value"
                                  data-testid="ws-gg-compare-swap"
                                  @click="gitGraph.swapCompareDirection()"
                                >
                                  <ArrowLeftRight :size="12" aria-hidden="true" />
                                  <span>{{ t("workspace.gitGraph.compareSwapDirection") }}</span>
                                </button>
                              </div>
                            </template>
                          </div>

                          <div class="ws-gg-uc-inline-files">
                            <WorkspaceGitChangedFiles
                              v-if="gitGraph.compareDetail.value"
                              ref="compareFilesRef"
                              variant="inline"
                              :view-mode="uncommittedFilesViewMode"
                              :show-filter="compareFilterOpen"
                              :files="gitGraph.compareDetail.value.files"
                              :total-files="gitGraph.compareDetail.value.totalFiles"
                              :truncated="gitGraph.compareDetail.value.truncated"
                              :stats="gitGraph.compareDetail.value.stats"
                              :empty-text="t('workspace.gitGraph.compareNoChanges')"
                              mode="compare"
                              :can-view-snapshot="false"
                              @select-file="onOpenCompareDiff"
                              @view-working-file="onOpenWorkingFile"
                              @view-file-history="onViewFileHistory"
                              @update:view-mode="setUncommittedFilesViewMode"
                            />
                          </div>

                          <div class="ws-gg-uc-inline-rail" role="toolbar">
                            <button
                              type="button"
                              class="ws-gg-uc-rail-btn"
                              :title="t('workspace.gitGraph.compareClose')"
                              :aria-label="t('workspace.gitGraph.compareClose')"
                              data-testid="ws-gg-compare-close"
                              @click="gitGraph.clearCompare()"
                            >
                              <X :size="14" aria-hidden="true" />
                            </button>
                            <button
                              type="button"
                              class="ws-gg-uc-rail-btn"
                              :class="{ 'is-active': uncommittedFilesViewMode === 'tree' }"
                              :title="t('workspace.gitGraph.filesViewTree')"
                              :aria-label="t('workspace.gitGraph.filesViewTree')"
                              :aria-pressed="uncommittedFilesViewMode === 'tree'"
                              @click="setUncommittedFilesViewMode('tree')"
                            >
                              <FolderTree :size="13" aria-hidden="true" />
                            </button>
                            <button
                              type="button"
                              class="ws-gg-uc-rail-btn"
                              :class="{ 'is-active': uncommittedFilesViewMode === 'list' }"
                              :title="t('workspace.gitGraph.filesViewList')"
                              :aria-label="t('workspace.gitGraph.filesViewList')"
                              :aria-pressed="uncommittedFilesViewMode === 'list'"
                              @click="setUncommittedFilesViewMode('list')"
                            >
                              <List :size="13" aria-hidden="true" />
                            </button>
                            <span class="ws-gg-uc-rail-sep" aria-hidden="true" />
                            <button
                              type="button"
                              class="ws-gg-uc-rail-btn"
                              :class="{ 'is-active': compareFilterOpen }"
                              :title="t('workspace.gitGraph.filesFilterPlaceholder')"
                              :aria-label="t('workspace.gitGraph.filesFilterPlaceholder')"
                              :aria-pressed="compareFilterOpen"
                              @click="onToggleCompareFilter"
                            >
                              <Search :size="13" aria-hidden="true" />
                            </button>
                          </div>
                        </div>
                      </WorkspaceGitInlineDetailRow>
                    </template>
                  </template>

                  <WorkspaceGitInlineDetailRow
                    v-if="isSelectedCommitOutOfView"
                    :row-layout="null"
                    :max-lanes="graphMaxLanes"
                    :graph-column-width="graphColumnWidth"
                    :height-px="commitInlineHeightPx"
                    :narrow="isInlineNarrow"
                    rail-test-id="ws-gg-commit-inline-rail"
                    resizer-test-id="ws-gg-commit-resizer"
                    :resizer-aria-label="t('workspace.gitGraph.detailResizerAria')"
                    @resize-start="onInlineResizerMouseDown"
                    @resize-reset="onResetInlineDetailHeight"
                  >
                    <WorkspaceGitCommitDetail
                      :detail="gitGraph.commitDetail.value"
                      :loading="gitGraph.commitDetailLoading.value"
                      :error="gitGraph.commitDetailError.value"
                      :selected-sha="gitGraph.selectedCommitSha.value"
                      :selected-commit-summary="gitGraph.selectedCommit.value"
                      :selected-parent-index="gitGraph.selectedParentIndex.value"
                      :parent-out-of-view-hint="parentOutOfViewHint"
                      :can-quote-to-chat="canQuoteToChat"
                      :narrow="isInlineNarrow"
                      :files-view-mode="uncommittedFilesViewMode"
                      @close="onCloseDetail"
                      @retry="onRetryDetail"
                      @select-parent="onSelectParent"
                      @select-parent-index="gitGraph.selectCommitParentIndex"
                      @open-commit-diff="onOpenCommitDiff"
                      @open-commit-file="onOpenCommitFile"
                      @open-working-file="onOpenWorkingFile"
                      @view-file-history="onViewFileHistory"
                      @quote-commit="emit('quote-commit', $event)"
                      @update:files-view-mode="setUncommittedFilesViewMode"
                    />
                  </WorkspaceGitInlineDetailRow>
                </tbody>
              </table>
            </div>
          </ContextMenuTrigger>

          <ContextMenuPortal>
            <ContextMenuContent
              v-if="contextTarget"
              class="room-switcher-menu ws-gg-context-menu"
              :collision-padding="12"
              data-testid="ws-gg-context-menu"
              @contextmenu.prevent.stop
            >
              <template v-if="contextTarget.kind === 'uncommitted'">
                <ContextMenuLabel class="ws-gg-menu-label">
                  {{ t("workspace.gitGraph.menuGroupUncommitted") }}
                </ContextMenuLabel>
                <ContextMenuItem
                  class="room-menu-action"
                  :disabled="isActionBusy"
                  data-testid="ws-gg-menu-stash-push"
                  @select="onContextOpenStashPush"
                >
                  <Archive :size="14" aria-hidden="true" />
                  <span>{{ t("workspace.gitGraph.menuStashPush") }}</span>
                </ContextMenuItem>
              </template>

              <template v-else-if="contextTarget.kind === 'stash'">
                <ContextMenuLabel class="ws-gg-menu-label">
                  {{
                    t("workspace.gitGraph.menuGroupStash", {
                      selector: contextTarget.stash.selector,
                    })
                  }}
                </ContextMenuLabel>
                <ContextMenuItem
                  class="room-menu-action"
                  :disabled="isActionBusy"
                  data-testid="ws-gg-menu-stash-apply"
                  @select="onContextStashApply(contextTarget.stash)"
                >
                  <Play :size="14" aria-hidden="true" />
                  <span>{{ t("workspace.gitGraph.menuStashApply") }}</span>
                </ContextMenuItem>
                <ContextMenuItem
                  class="room-menu-action"
                  :disabled="isActionBusy"
                  data-testid="ws-gg-menu-stash-pop"
                  @select="onContextStashPop(contextTarget.stash)"
                >
                  <ArrowUp :size="14" aria-hidden="true" />
                  <span>{{ t("workspace.gitGraph.menuStashPop") }}</span>
                </ContextMenuItem>
                <ContextMenuItem
                  class="room-menu-action"
                  :disabled="isActionBusy"
                  data-testid="ws-gg-menu-stash-branch"
                  @select="onContextOpenStashBranch(contextTarget.stash)"
                >
                  <GitBranchPlus :size="14" aria-hidden="true" />
                  <span>{{ t("workspace.gitGraph.menuStashBranch") }}</span>
                </ContextMenuItem>
                <ContextMenuItem
                  class="room-menu-action room-menu-danger"
                  :disabled="isActionBusy"
                  data-testid="ws-gg-menu-stash-drop"
                  @select="onContextStashDrop(contextTarget.stash)"
                >
                  <Trash2 :size="14" aria-hidden="true" />
                  <span>{{ t("workspace.gitGraph.menuStashDrop") }}</span>
                </ContextMenuItem>
                <ContextMenuSeparator class="ws-gg-menu-separator" />
                <ContextMenuItem
                  class="room-menu-action"
                  data-testid="ws-gg-menu-copy-stash-sha"
                  @select="copyCommitSha(contextTarget.stash.sha)"
                >
                  <Copy :size="14" aria-hidden="true" />
                  <span>{{ t("workspace.gitGraph.menuCopyStashSha") }}</span>
                </ContextMenuItem>
              </template>

              <template v-else>
                <template v-for="tagRef in contextTags" :key="tagRef.fullName">
                  <ContextMenuLabel class="ws-gg-menu-label">
                    {{ t("workspace.gitGraph.menuGroupTag", { tag: tagRef.name }) }}
                  </ContextMenuLabel>
                  <ContextMenuItem
                    class="room-menu-action"
                    data-testid="ws-gg-menu-tag-details"
                    @select="onContextViewTagDetails(tagRef.name)"
                  >
                    <Info :size="14" aria-hidden="true" />
                    <span>{{ t("workspace.gitGraph.menuViewTagDetails") }}</span>
                  </ContextMenuItem>
                  <ContextMenuItem
                    class="room-menu-action"
                    :disabled="isActionBusy || gitGraph.remotes.value.length === 0"
                    data-testid="ws-gg-menu-tag-push"
                    @select="onContextPushTag(tagRef.name)"
                  >
                    <Upload :size="14" aria-hidden="true" />
                    <span>{{ t("workspace.gitGraph.menuPushTag") }}</span>
                  </ContextMenuItem>
                  <ContextMenuItem
                    class="room-menu-action room-menu-danger"
                    :disabled="isActionBusy"
                    data-testid="ws-gg-menu-tag-delete"
                    @select="onContextDeleteTag(tagRef.name)"
                  >
                    <Trash2 :size="14" aria-hidden="true" />
                    <span>{{ t("workspace.gitGraph.menuDeleteTag", { tag: tagRef.name }) }}</span>
                  </ContextMenuItem>
                  <ContextMenuItem
                    class="room-menu-action"
                    data-testid="ws-gg-menu-copy-tag-name"
                    @select="copyNamedRef(tagRef.name, 'tag')"
                  >
                    <Copy :size="14" aria-hidden="true" />
                    <span>{{ t("workspace.gitGraph.menuCopyTagName") }}</span>
                  </ContextMenuItem>
                  <ContextMenuSeparator class="ws-gg-menu-separator" />
                </template>

                <template v-if="contextHeadBranch">
                  <ContextMenuLabel class="ws-gg-menu-label">
                    {{
                      t("workspace.gitGraph.menuGroupBranch", { branch: contextHeadBranch.name })
                    }}
                  </ContextMenuLabel>
                  <ContextMenuItem
                    v-if="canCreateWorktreeChannel"
                    class="room-menu-action"
                    data-testid="ws-gg-menu-create-worktree-head-branch"
                    @select="onContextCreateWorktreeChannel(contextHeadBranch.name)"
                  >
                    <FolderGit2 :size="14" aria-hidden="true" />
                    <span>{{ t("workspace.gitGraph.menuCreateWorktreeFromBranch") }}</span>
                  </ContextMenuItem>
                  <ContextMenuItem
                    class="room-menu-action"
                    :disabled="isActionBusy"
                    data-testid="ws-gg-menu-rename-head-branch"
                    @select="onContextOpenRenameBranch(contextHeadBranch.name)"
                  >
                    <Pencil :size="14" aria-hidden="true" />
                    <span>{{
                      t("workspace.gitGraph.menuRenameBranch", { branch: contextHeadBranch.name })
                    }}</span>
                  </ContextMenuItem>
                  <ContextMenuItem
                    class="room-menu-action"
                    :disabled="isActionBusy || gitGraph.remotes.value.length === 0"
                    data-testid="ws-gg-menu-push-head-branch"
                    @select="onContextPushBranch(contextHeadBranch.name)"
                  >
                    <Upload :size="14" aria-hidden="true" />
                    <span>{{
                      t("workspace.gitGraph.menuPushBranch", { branch: contextHeadBranch.name })
                    }}</span>
                  </ContextMenuItem>
                  <ContextMenuItem
                    class="room-menu-action"
                    data-testid="ws-gg-menu-copy-head-branch-name"
                    @select="copyNamedRef(contextHeadBranch.name, 'branch')"
                  >
                    <Copy :size="14" aria-hidden="true" />
                    <span>{{ t("workspace.gitGraph.menuCopyBranchName") }}</span>
                  </ContextMenuItem>
                  <ContextMenuSeparator class="ws-gg-menu-separator" />
                </template>

                <template v-for="branch in contextLocalBranches" :key="branch.fullName">
                  <ContextMenuLabel class="ws-gg-menu-label">
                    {{ t("workspace.gitGraph.menuGroupBranch", { branch: branch.name }) }}
                  </ContextMenuLabel>
                  <ContextMenuItem
                    v-if="hasOtherWorktreeCheckout(branch) && branch.checkedOutWorktree?.channelId"
                    class="room-menu-action"
                    data-testid="ws-gg-menu-switch-worktree-channel"
                    @select="onContextSwitchWorktreeChannel(branch.checkedOutWorktree!.channelId!)"
                  >
                    <ArrowUpRight :size="14" aria-hidden="true" />
                    <span>
                      {{
                        t("workspace.gitGraph.menuSwitchWorktreeChannel", {
                          channel: formatWorktreeLabel(branch.checkedOutWorktree!),
                        })
                      }}
                    </span>
                  </ContextMenuItem>
                  <ContextMenuItem
                    v-if="hasOtherWorktreeCheckout(branch) && branch.checkedOutWorktree?.rootId"
                    class="room-menu-action"
                    data-testid="ws-gg-menu-view-worktree-in-graph"
                    @select="onContextViewWorktreeInGraph(branch.checkedOutWorktree!.rootId!)"
                  >
                    <FolderGit2 :size="14" aria-hidden="true" />
                    <span>{{ t("workspace.gitGraph.menuViewWorktreeInGraph") }}</span>
                  </ContextMenuItem>
                  <ContextMenuItem
                    v-if="canCreateWorktreeChannel"
                    class="room-menu-action"
                    data-testid="ws-gg-menu-create-worktree-branch"
                    @select="onContextCreateWorktreeChannel(branch.name)"
                  >
                    <FolderGit2 :size="14" aria-hidden="true" />
                    <span>{{ t("workspace.gitGraph.menuCreateWorktreeFromBranch") }}</span>
                  </ContextMenuItem>
                  <ContextMenuItem
                    class="room-menu-action"
                    :disabled="isActionBusy"
                    data-testid="ws-gg-menu-checkout-local"
                    @select="onContextCheckout(branch.name)"
                  >
                    <ArrowRight :size="14" aria-hidden="true" />
                    <span>{{ t("workspace.gitGraph.menuCheckout", { ref: branch.name }) }}</span>
                  </ContextMenuItem>
                  <ContextMenuItem
                    class="room-menu-action"
                    :disabled="isActionBusy || !contextCanMerge"
                    data-testid="ws-gg-menu-merge-local"
                    @select="onContextMerge(branch.name)"
                  >
                    <GitMerge :size="14" aria-hidden="true" />
                    <span>
                      {{
                        contextCanMerge
                          ? t("workspace.gitGraph.menuMergeInto", {
                              ref: branch.name,
                              target: gitGraph.headBranch.value ?? "",
                            })
                          : t("workspace.gitGraph.menuMergeDetached", { ref: branch.name })
                      }}
                    </span>
                  </ContextMenuItem>
                  <ContextMenuItem
                    class="room-menu-action"
                    :disabled="isActionBusy || !contextCanMerge"
                    data-testid="ws-gg-menu-rebase-local"
                    @select="onContextRebase(branch.name)"
                  >
                    <GitBranch :size="14" aria-hidden="true" />
                    <span>
                      {{
                        contextCanMerge
                          ? t("workspace.gitGraph.menuRebaseOnto", {
                              current: gitGraph.headBranch.value ?? "",
                              target: branch.name,
                            })
                          : t("workspace.gitGraph.menuRebaseDetached", { target: branch.name })
                      }}
                    </span>
                  </ContextMenuItem>
                  <ContextMenuItem
                    class="room-menu-action"
                    :disabled="isActionBusy"
                    data-testid="ws-gg-menu-rename-branch"
                    @select="onContextOpenRenameBranch(branch.name)"
                  >
                    <Pencil :size="14" aria-hidden="true" />
                    <span>{{
                      t("workspace.gitGraph.menuRenameBranch", { branch: branch.name })
                    }}</span>
                  </ContextMenuItem>
                  <ContextMenuItem
                    class="room-menu-action"
                    :disabled="isActionBusy || gitGraph.remotes.value.length === 0"
                    data-testid="ws-gg-menu-push-branch"
                    @select="onContextPushBranch(branch.name)"
                  >
                    <Upload :size="14" aria-hidden="true" />
                    <span>{{
                      t("workspace.gitGraph.menuPushBranch", { branch: branch.name })
                    }}</span>
                  </ContextMenuItem>
                  <ContextMenuItem
                    class="room-menu-action room-menu-danger"
                    :disabled="isActionBusy"
                    data-testid="ws-gg-menu-delete-branch"
                    @select="onContextDeleteBranch(branch.name)"
                  >
                    <Trash2 :size="14" aria-hidden="true" />
                    <span>{{
                      t("workspace.gitGraph.menuDeleteBranch", { branch: branch.name })
                    }}</span>
                  </ContextMenuItem>
                  <ContextMenuItem
                    class="room-menu-action room-menu-danger"
                    :disabled="isActionBusy"
                    data-testid="ws-gg-menu-force-delete-branch"
                    @select="onContextForceDeleteBranch(branch.name)"
                  >
                    <Trash2 :size="14" aria-hidden="true" />
                    <span>{{
                      t("workspace.gitGraph.menuForceDeleteBranch", { branch: branch.name })
                    }}</span>
                  </ContextMenuItem>
                  <ContextMenuItem
                    class="room-menu-action"
                    data-testid="ws-gg-menu-copy-branch-name"
                    @select="copyNamedRef(branch.name, 'branch')"
                  >
                    <Copy :size="14" aria-hidden="true" />
                    <span>{{ t("workspace.gitGraph.menuCopyBranchName") }}</span>
                  </ContextMenuItem>
                  <ContextMenuSeparator class="ws-gg-menu-separator" />
                </template>

                <template v-for="branch in contextRemoteBranches" :key="branch.fullName">
                  <ContextMenuLabel class="ws-gg-menu-label">
                    {{ t("workspace.gitGraph.menuGroupBranch", { branch: branch.name }) }}
                  </ContextMenuLabel>
                  <ContextMenuItem
                    v-if="canCreateWorktreeChannel"
                    class="room-menu-action"
                    data-testid="ws-gg-menu-create-worktree-remote-branch"
                    @select="onContextCreateWorktreeChannel(branch.name)"
                  >
                    <FolderGit2 :size="14" aria-hidden="true" />
                    <span>{{ t("workspace.gitGraph.menuCreateWorktreeFromBranch") }}</span>
                  </ContextMenuItem>
                  <ContextMenuItem
                    class="room-menu-action"
                    :disabled="isActionBusy"
                    data-testid="ws-gg-menu-checkout-remote"
                    @select="onContextCheckout(branch.name)"
                  >
                    <ArrowRight :size="14" aria-hidden="true" />
                    <span>{{ t("workspace.gitGraph.menuCheckout", { ref: branch.name }) }}</span>
                  </ContextMenuItem>
                  <ContextMenuItem
                    class="room-menu-action"
                    :disabled="isActionBusy || !contextCanMerge"
                    data-testid="ws-gg-menu-merge-remote"
                    @select="onContextMerge(branch.name)"
                  >
                    <GitMerge :size="14" aria-hidden="true" />
                    <span>
                      {{
                        contextCanMerge
                          ? t("workspace.gitGraph.menuMergeInto", {
                              ref: branch.name,
                              target: gitGraph.headBranch.value ?? "",
                            })
                          : t("workspace.gitGraph.menuMergeDetached", { ref: branch.name })
                      }}
                    </span>
                  </ContextMenuItem>
                  <ContextMenuItem
                    class="room-menu-action"
                    :disabled="isActionBusy || !contextCanMerge"
                    data-testid="ws-gg-menu-rebase-remote"
                    @select="onContextRebase(branch.name)"
                  >
                    <GitBranch :size="14" aria-hidden="true" />
                    <span>
                      {{
                        contextCanMerge
                          ? t("workspace.gitGraph.menuRebaseOnto", {
                              current: gitGraph.headBranch.value ?? "",
                              target: branch.name,
                            })
                          : t("workspace.gitGraph.menuRebaseDetached", { target: branch.name })
                      }}
                    </span>
                  </ContextMenuItem>
                  <ContextMenuItem
                    class="room-menu-action room-menu-danger"
                    :disabled="isActionBusy"
                    data-testid="ws-gg-menu-delete-remote-branch"
                    @select="onContextDeleteRemoteBranch(branch)"
                  >
                    <Trash2 :size="14" aria-hidden="true" />
                    <span>{{
                      t("workspace.gitGraph.menuDeleteRemoteBranch", { branch: branch.name })
                    }}</span>
                  </ContextMenuItem>
                  <ContextMenuItem
                    class="room-menu-action"
                    data-testid="ws-gg-menu-copy-remote-branch-name"
                    @select="copyNamedRef(branch.name, 'branch')"
                  >
                    <Copy :size="14" aria-hidden="true" />
                    <span>{{ t("workspace.gitGraph.menuCopyBranchName") }}</span>
                  </ContextMenuItem>
                  <ContextMenuSeparator class="ws-gg-menu-separator" />
                </template>

                <ContextMenuLabel class="ws-gg-menu-label">
                  {{ t("workspace.gitGraph.menuGroupCommit") }}
                </ContextMenuLabel>
                <ContextMenuItem
                  class="room-menu-action"
                  data-testid="ws-gg-menu-select-compare"
                  @select="onContextSelectForCompare(contextTarget.commit)"
                >
                  <ArrowLeftRight :size="14" aria-hidden="true" />
                  <span>
                    {{
                      gitGraph.compareAnchorSha.value === contextTarget.commit.sha
                        ? t("workspace.gitGraph.menuClearCompareAnchor")
                        : t("workspace.gitGraph.menuSelectForCompare")
                    }}
                  </span>
                </ContextMenuItem>
                <ContextMenuItem
                  v-if="
                    gitGraph.compareAnchorSha.value &&
                    gitGraph.compareAnchorSha.value !== contextTarget.commit.sha
                  "
                  class="room-menu-action"
                  data-testid="ws-gg-menu-compare-with-anchor"
                  @select="onContextCompareWithAnchor(contextTarget.commit)"
                >
                  <ArrowLeftRight :size="14" aria-hidden="true" />
                  <span>
                    {{
                      t("workspace.gitGraph.menuCompareWithAnchor", {
                        sha: gitGraph.compareAnchorSha.value.slice(0, 8),
                      })
                    }}
                  </span>
                </ContextMenuItem>
                <ContextMenuItem
                  class="room-menu-action"
                  data-testid="ws-gg-menu-compare-working"
                  @select="gitGraph.compareWithWorking(contextTarget.commit.sha)"
                >
                  <FileDiff :size="14" aria-hidden="true" />
                  <span>{{ t("workspace.gitGraph.menuCompareWithWorking") }}</span>
                </ContextMenuItem>
                <ContextMenuSeparator class="ws-gg-menu-separator" />
                <ContextMenuItem
                  class="room-menu-action"
                  :disabled="isActionBusy"
                  data-testid="ws-gg-menu-create-branch"
                  @select="onContextOpenCreateBranch(contextTarget.commit)"
                >
                  <GitBranchPlus :size="14" aria-hidden="true" />
                  <span>{{ t("workspace.gitGraph.menuCreateBranchHere") }}</span>
                </ContextMenuItem>
                <ContextMenuItem
                  v-if="canCreateWorktreeChannel"
                  class="room-menu-action"
                  data-testid="ws-gg-menu-create-worktree-commit"
                  @select="
                    onContextCreateWorktreeChannel(
                      contextTarget.commit.shortSha || contextTarget.commit.sha.slice(0, 8),
                    )
                  "
                >
                  <FolderGit2 :size="14" aria-hidden="true" />
                  <span>{{ t("workspace.gitGraph.menuCreateWorktreeFromCommit") }}</span>
                </ContextMenuItem>
                <ContextMenuItem
                  class="room-menu-action"
                  :disabled="isActionBusy"
                  data-testid="ws-gg-menu-add-tag"
                  @select="onContextOpenAddTag(contextTarget.commit)"
                >
                  <Tag :size="14" aria-hidden="true" />
                  <span>{{ t("workspace.gitGraph.menuAddTag") }}</span>
                </ContextMenuItem>
                <ContextMenuItem
                  class="room-menu-action"
                  :disabled="isActionBusy || contextIsMergeCommit"
                  data-testid="ws-gg-menu-cherry-pick"
                  @select="onContextCherryPick(contextTarget.commit)"
                >
                  <GitCommitHorizontal :size="14" aria-hidden="true" />
                  <span>
                    {{
                      contextIsMergeCommit
                        ? t("workspace.gitGraph.menuCherryPickMergeDisabled")
                        : t("workspace.gitGraph.menuCherryPick")
                    }}
                  </span>
                </ContextMenuItem>
                <ContextMenuItem
                  class="room-menu-action"
                  :disabled="isActionBusy || contextIsMergeCommit"
                  data-testid="ws-gg-menu-revert-commit"
                  @select="onContextRevertCommit(contextTarget.commit)"
                >
                  <RotateCcw :size="14" aria-hidden="true" />
                  <span>
                    {{
                      contextIsMergeCommit
                        ? t("workspace.gitGraph.menuRevertMergeDisabled")
                        : t("workspace.gitGraph.menuRevertCommit")
                    }}
                  </span>
                </ContextMenuItem>
                <ContextMenuItem
                  class="room-menu-action"
                  :disabled="isActionBusy || !contextCanMerge"
                  data-testid="ws-gg-menu-merge-commit"
                  @select="onContextMergeCommit(contextTarget.commit)"
                >
                  <GitMerge :size="14" aria-hidden="true" />
                  <span>
                    {{
                      contextCanMerge
                        ? t("workspace.gitGraph.menuMergeCommitInto", {
                            target: gitGraph.headBranch.value ?? "",
                          })
                        : t("workspace.gitGraph.menuMergeCommitDetached")
                    }}
                  </span>
                </ContextMenuItem>
                <ContextMenuItem
                  class="room-menu-action"
                  :disabled="isActionBusy"
                  data-testid="ws-gg-menu-checkout-detached"
                  @select="onContextCheckoutDetached(contextTarget.commit)"
                >
                  <ArrowRight :size="14" aria-hidden="true" />
                  <span>{{ t("workspace.gitGraph.menuCheckoutDetached") }}</span>
                </ContextMenuItem>
                <ContextMenuItem
                  class="room-menu-action room-menu-danger"
                  :disabled="isActionBusy"
                  data-testid="ws-gg-menu-reset-commit"
                  @select="onContextOpenReset(contextTarget.commit)"
                >
                  <Undo2 :size="14" aria-hidden="true" />
                  <span>{{ t("workspace.gitGraph.menuResetToCommit") }}</span>
                </ContextMenuItem>
                <ContextMenuSeparator class="ws-gg-menu-separator" />
                <ContextMenuItem
                  v-if="canQuoteToChat"
                  class="room-menu-action"
                  data-testid="ws-gg-menu-quote-commit"
                  @select="onContextQuoteCommit(contextTarget.commit)"
                >
                  <MessageSquareQuote :size="14" aria-hidden="true" />
                  <span>{{ t("workspace.gitGraph.menuQuoteCommit") }}</span>
                </ContextMenuItem>
                <ContextMenuItem
                  class="room-menu-action"
                  data-testid="ws-gg-menu-copy-sha"
                  @select="copyCommitSha(contextTarget.commit.sha)"
                >
                  <Copy :size="14" aria-hidden="true" />
                  <span>{{ t("workspace.gitGraph.menuCopyFullSha") }}</span>
                </ContextMenuItem>
                <ContextMenuItem
                  class="room-menu-action"
                  data-testid="ws-gg-menu-copy-subject"
                  @select="copyCommitSubject(contextTarget.commit.subject)"
                >
                  <FileText :size="14" aria-hidden="true" />
                  <span>{{ t("workspace.gitGraph.menuCopySubject") }}</span>
                </ContextMenuItem>
                <ContextMenuItem
                  class="room-menu-action"
                  data-testid="ws-gg-menu-copy-full-message"
                  @select="copyCommitFullMessage(contextTarget.commit)"
                >
                  <FileText :size="14" aria-hidden="true" />
                  <span>{{ t("workspace.gitGraph.menuCopyFullMessage") }}</span>
                </ContextMenuItem>
              </template>
            </ContextMenuContent>
          </ContextMenuPortal>
        </ContextMenuRoot>

        <footer class="ws-gg-footer">
          <div class="ws-gg-footer-left">
            <span>
              {{ t("workspace.gitGraph.commitCount", { count: gitGraph.commits.value.length }) }}
            </span>
            <template v-if="gitGraph.isDetached.value">
              <span class="ws-gg-footer-sep">·</span>
              <span class="ws-gg-detached-tag">{{ t("workspace.gitGraph.detachedHead") }}</span>
            </template>
            <template v-if="gitGraph.compareAnchorSha.value && !gitGraph.compareTarget.value">
              <span class="ws-gg-footer-sep">·</span>
              <span class="ws-gg-compare-hint">{{ t("workspace.gitGraph.compareHint") }}</span>
            </template>
          </div>
          <div class="ws-gg-footer-right">
            <button
              v-if="gitGraph.hasMore.value"
              type="button"
              class="ws-gg-load-more-btn"
              :disabled="gitGraph.logLoadingMore.value || gitGraph.logLoading.value"
              data-testid="ws-gg-load-more"
              @click="gitGraph.loadMore()"
            >
              <LoaderCircle
                v-if="gitGraph.logLoadingMore.value"
                class="ws-gg-spin"
                :size="12"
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
        </footer>
      </div>
    </div>

    <div
      v-if="syncFeedback"
      class="ws-gg-sync-feedback"
      role="status"
      aria-live="polite"
      data-testid="ws-gg-sync-feedback"
    >
      <Check :size="12" aria-hidden="true" />
      <span>{{ syncFeedback }}</span>
    </div>

    <WorkspaceGitActionConfirmDialog
      :open="actionDialog.open"
      :title="actionDialog.title"
      :description="actionDialog.description"
      :confirm-label="actionDialog.confirmLabel"
      :confirm-tone="actionDialog.confirmTone"
      :busy="isActionBusy"
      :busy-agents="actionDialog.busyAgents"
      :git-stderr="actionDialog.gitStderr"
      :conflicted-files="actionDialog.conflictedFiles"
      :request-id="actionDialog.requestId"
      :expand-error-by-default="actionDialog.expandErrorByDefault"
      :checkbox-label="actionDialog.checkboxLabel"
      :checkbox-checked="actionDialog.checkboxChecked"
      :remote-options="actionDialogRemoteOptions"
      :selected-remote="actionDialog.selectedRemote"
      :remote-label="actionDialog.remoteLabel"
      @close="closeActionDialog"
      @confirm="onConfirmActionDialog"
      @update:checkbox-checked="onUpdateActionDialogCheckbox"
      @update:selected-remote="onUpdateActionDialogRemote"
    />

    <WorkspaceGitBranchDialog
      :open="branchDialog.open"
      :mode="branchDialog.mode"
      :start-point="branchDialog.startPoint"
      :start-point-label="branchDialog.startPointLabel"
      :initial-name="branchDialog.initialName"
      :busy="isActionBusy"
      :busy-agents="activeBusyAgents"
      :server-error="branchDialog.serverError"
      :server-error-stderr="branchDialog.serverErrorStderr"
      :server-error-request-id="branchDialog.serverErrorRequestId"
      @close="closeBranchDialog"
      @submit="onSubmitBranchDialog"
    />

    <WorkspaceGitStashDialog
      :open="stashDialog.open"
      :uncommitted-count="filteredUncommittedFiles.length"
      :busy="isActionBusy"
      :busy-agents="activeBusyAgents"
      :server-error="stashDialog.serverError"
      :server-error-stderr="stashDialog.serverErrorStderr"
      :server-error-request-id="stashDialog.serverErrorRequestId"
      @close="closeStashDialog"
      @submit="onSubmitStashPush"
    />

    <WorkspaceGitTagDialog
      :open="tagDialog.open"
      :target-sha="tagDialog.targetSha"
      :target-short-sha="tagDialog.targetShortSha"
      :remotes="gitGraph.remotes.value"
      :busy="isActionBusy"
      :busy-agents="activeBusyAgents"
      :server-error="tagDialog.serverError"
      :server-error-stderr="tagDialog.serverErrorStderr"
      :server-error-request-id="tagDialog.serverErrorRequestId"
      @close="closeTagDialog"
      @submit="onSubmitCreateTag"
    />

    <WorkspaceGitResetDialog
      :open="resetDialog.open"
      :target-sha="resetDialog.targetSha"
      :target-short-sha="resetDialog.targetShortSha"
      :target-subject="resetDialog.targetSubject"
      :current-branch="gitGraph.headBranch.value"
      :uncommitted-count="currentRootChanges?.files.length ?? 0"
      :busy="isActionBusy"
      :busy-agents="activeBusyAgents"
      :server-error="resetDialog.serverError"
      :server-error-stderr="resetDialog.serverErrorStderr"
      :server-error-request-id="resetDialog.serverErrorRequestId"
      @close="closeResetDialog"
      @submit="onSubmitReset"
    />

    <AppDialog
      :open="tagDetailDialog.open"
      :title="t('workspace.gitGraph.tagDetailTitle', { tag: tagDetailDialog.tagName })"
      :busy="false"
      content-class="ws-gg-tag-detail-dialog"
      @close="closeTagDetailDialog"
      @update:open="(open) => !open && closeTagDetailDialog()"
    >
      <div class="ws-gg-tag-detail-body" data-testid="ws-gg-tag-detail-dialog">
        <div v-if="tagDetailDialog.loading" class="ws-gg-panel-state">
          <LoaderCircle class="ws-gg-spin" :size="16" aria-hidden="true" />
          <span>{{ t("workspace.gitGraph.tagDetailLoading") }}</span>
        </div>

        <div v-else-if="tagDetailDialog.error" class="ws-gg-panel-state is-error">
          <AlertCircle :size="16" aria-hidden="true" />
          <span>{{ t("workspace.gitGraph.tagDetailLoadError") }}</span>
          <button
            type="button"
            class="ws-gg-action-btn"
            @click="loadTagDetail(tagDetailDialog.tagName)"
          >
            {{ t("workspace.sidebar.retry") }}
          </button>
        </div>

        <template v-else-if="tagDetailDialog.detail">
          <dl class="ws-gg-tag-detail-grid">
            <dt>{{ t("workspace.gitGraph.tagDetailTypeLabel") }}</dt>
            <dd>
              {{
                tagDetailDialog.detail.isAnnotated
                  ? t("workspace.gitGraph.tagDialogTypeAnnotated")
                  : t("workspace.gitGraph.tagDialogTypeLightweight")
              }}
            </dd>
            <dt>{{ t("workspace.gitGraph.tagDetailTargetLabel") }}</dt>
            <dd class="ws-gg-mono" :title="tagDetailDialog.detail.targetSha">
              {{ tagDetailDialog.detail.targetShortSha }}
            </dd>
            <template v-if="tagDetailDialog.detail.taggerName">
              <dt>{{ t("workspace.gitGraph.tagDetailTaggerLabel") }}</dt>
              <dd>
                {{
                  formatAuthorTitle(
                    tagDetailDialog.detail.taggerName,
                    tagDetailDialog.detail.taggerEmail ?? "",
                  )
                }}
              </dd>
            </template>
            <template v-if="tagDetailDialog.detail.taggedAt">
              <dt>{{ t("workspace.gitGraph.tagDetailDateLabel") }}</dt>
              <dd>{{ formatFullCommitDate(tagDetailDialog.detail.taggedAt) }}</dd>
            </template>
          </dl>

          <div v-if="tagDetailDialog.detail.isAnnotated" class="ws-gg-tag-detail-msg-wrap">
            <span class="ws-gg-tag-detail-msg-label">
              {{ t("workspace.gitGraph.tagDetailMessageLabel") }}
            </span>
            <pre class="ws-gg-tag-detail-msg">{{ tagDetailDialog.detail.message }}</pre>
          </div>
          <p v-else class="ws-gg-tag-detail-hint">
            {{ t("workspace.gitGraph.tagDetailLightweightHint") }}
          </p>
        </template>

        <footer class="ws-gg-tag-detail-footer">
          <button
            type="button"
            class="ws-gg-action-btn"
            data-testid="ws-gg-tag-detail-close"
            @click="closeTagDetailDialog"
          >
            {{ t("workspace.gitGraph.syncClose") }}
          </button>
        </footer>
      </div>
    </AppDialog>
  </section>
</template>

<script setup lang="ts">
  import {
    AlertCircle,
    Archive,
    ArrowDown,
    ArrowLeftRight,
    ArrowRight,
    ArrowUp,
    ArrowUpRight,
    Check,
    ChevronsDownUp,
    ChevronsUpDown,
    Copy,
    Download,
    FileDiff,
    FileText,
    FileWarning,
    FolderGit2,
    FolderTree,
    GitBranch,
    GitBranchPlus,
    GitCommitHorizontal,
    GitMerge,
    Globe,
    History,
    Info,
    List,
    LoaderCircle,
    LocateFixed,
    MessageSquareQuote,
    Pencil,
    Play,
    RefreshCw,
    RotateCcw,
    Search,
    Settings,
    SlidersHorizontal,
    Tag,
    Trash2,
    Undo2,
    Upload,
    X,
  } from "@lucide/vue";
  import {
    ContextMenuContent,
    ContextMenuItem,
    ContextMenuLabel,
    ContextMenuPortal,
    ContextMenuRoot,
    ContextMenuSeparator,
    ContextMenuTrigger,
  } from "reka-ui";
  import { computed, getCurrentScope, nextTick, onMounted, onScopeDispose, ref, watch } from "vue";

  import AppDialog from "@/components/AppDialog.vue";
  import { ApiClientError } from "@/services/api";
  import { shouldAllowNativeContextMenu } from "@/services/desktopContextMenuGuard";
  import {
    fetchWorkspaceGitCommitDetail,
    fetchWorkspaceGitTagDetail,
    postWorkspaceGitAbort,
    postWorkspaceGitCheckout,
    postWorkspaceGitCherryPick,
    postWorkspaceGitContinue,
    postWorkspaceGitCreateBranch,
    postWorkspaceGitCreateTag,
    postWorkspaceGitDeleteBranch,
    postWorkspaceGitDeleteRemoteBranch,
    postWorkspaceGitDeleteTag,
    postWorkspaceGitMerge,
    postWorkspaceGitPushBranch,
    postWorkspaceGitPushTag,
    postWorkspaceGitRebase,
    postWorkspaceGitRenameBranch,
    postWorkspaceGitReset,
    postWorkspaceGitRevert,
    postWorkspaceGitStashApply,
    postWorkspaceGitStashBranch,
    postWorkspaceGitStashDrop,
    postWorkspaceGitStashPop,
    postWorkspaceGitStashPush,
  } from "@/services/workspaceFilesApi";
  import type {
    WorkspaceBusyAgent,
    WorkspaceChangedFile,
    WorkspaceGitCheckedOutWorktree,
    WorkspaceGitCommit,
    WorkspaceGitCommitFile,
    WorkspaceGitCommitRef,
    WorkspaceGitInProgressOp,
    WorkspaceGitLogOrder,
    WorkspaceGitResetMode,
    WorkspaceGitStash,
    WorkspaceGitTagDetailResponse,
    WorkspaceGitWriteResult,
    WorkspaceRoot,
  } from "@/services/workspaceFilesApi";
  import { copyText } from "@/utils/clipboard";
  import { formatCompactDateTime, formatDateTime } from "@/utils/time";
  import type { GitChangedFileLike } from "./gitFileTree";
  import {
    GIT_GRAPH_DEFAULT_GEOMETRY,
    GIT_GRAPH_STASH_PREFIX,
    GIT_GRAPH_UNCOMMITTED_SHA,
    buildStashGraphRowLayout,
    buildUncommittedGraphRowLayout,
    collectIncomingRailsForRow,
    gitGraphRowSvgWidth,
    type GitGraphRowLayout,
  } from "./gitGraphLayout";
  import { isWorkspaceRequestCanceledError } from "./resolveWorkspaceFileLink";
  import { useWorkspaceGitGraph } from "./useWorkspaceGitGraph";
  import type {
    WorkspaceExternalOpenPayload,
    WorkspaceMultiRootStore,
  } from "./useWorkspaceMultiRoot";
  import WorkspaceGitActionConfirmDialog from "./WorkspaceGitActionConfirmDialog.vue";
  import WorkspaceGitBranchDialog, {
    type WorkspaceGitBranchDialogMode,
  } from "./WorkspaceGitBranchDialog.vue";
  import WorkspaceGitChangedFiles from "./WorkspaceGitChangedFiles.vue";
  import WorkspaceGitCommitDetail from "./WorkspaceGitCommitDetail.vue";
  import WorkspaceGitConflictBanner from "./WorkspaceGitConflictBanner.vue";
  import WorkspaceGitGraphSvgCell from "./WorkspaceGitGraphSvgCell.vue";
  import WorkspaceGitInlineDetailRow from "./WorkspaceGitInlineDetailRow.vue";
  import WorkspaceGitResetDialog from "./WorkspaceGitResetDialog.vue";
  import WorkspaceGitStashDialog from "./WorkspaceGitStashDialog.vue";
  import WorkspaceGitTagDialog from "./WorkspaceGitTagDialog.vue";
  import { formatWorkspaceCommitReference } from "./workspaceContextMenu";
  import { useWorkspaceText } from "./workspaceI18n";
  import { normalizeRelativePath } from "./workspacePaths";

  const FILES_VIEW_MODE_STORAGE_KEY = "conflua.gitGraph.filesViewMode";
  const INLINE_DETAIL_HEIGHT_STORAGE_KEY = "conflua.gitGraph.inlineDetailHeight";
  const COMMIT_ORDER_STORAGE_KEY = "conflua.gitGraph.commitOrder";
  const FIRST_PARENT_STORAGE_KEY = "conflua.gitGraph.firstParent";
  const SHOW_STASHES_STORAGE_KEY = "conflua.gitGraph.showStashes";
  const MIN_INLINE_HEIGHT = 140;
  const MAX_INLINE_HEIGHT = 560;
  const DEFAULT_INLINE_MAX_HEIGHT = 300;
  const DEFAULT_COMMIT_INLINE_MAX_HEIGHT = 340;
  const INLINE_NARROW_BREAKPOINT = 680;
  const AUTO_LOAD_SCROLL_THRESHOLD = 120;

  function readStoredFilesViewMode(): "tree" | "list" {
    return readStorageString(FILES_VIEW_MODE_STORAGE_KEY) === "list" ? "list" : "tree";
  }

  function readOptionalStoredHeight(key: string, min: number, max: number): number | null {
    const raw = readStorageString(key);
    if (!raw) {
      return null;
    }
    const parsed = Number(raw);
    if (!Number.isFinite(parsed)) {
      return null;
    }
    return clampNumber(parsed, min, max);
  }

  function removeStorageKey(key: string): void {
    if (typeof window === "undefined") {
      return;
    }
    try {
      window.localStorage?.removeItem(key);
    } catch {
      // Ignore storage errors in restricted environments.
    }
  }

  function readStorageString(key: string): string | null {
    if (typeof window === "undefined") {
      return null;
    }
    try {
      return window.localStorage?.getItem(key) ?? null;
    } catch {
      return null;
    }
  }

  function writeStorageString(key: string, value: string): void {
    if (typeof window === "undefined") {
      return;
    }
    try {
      window.localStorage?.setItem(key, value);
    } catch {
      // Ignore storage errors in restricted environments.
    }
  }

  function clampNumber(value: number, min: number, max: number): number {
    return Math.max(min, Math.min(max, Math.round(value)));
  }

  const props = withDefaults(
    defineProps<{
      workspace: WorkspaceMultiRootStore;
      showExternalIdeButton?: boolean;
      canQuoteToChat?: boolean;
      canCreateWorktreeChannel?: boolean;
      externalIdeLabel?: string;
    }>(),
    {
      showExternalIdeButton: false,
      canQuoteToChat: false,
      canCreateWorktreeChannel: false,
      externalIdeLabel: "",
    },
  );

  const emit = defineEmits<{
    (e: "open-external", payload: WorkspaceExternalOpenPayload): void;
    (e: "quote-commit", text: string): void;
    (e: "switch-channel", channelId: string): void;
    (e: "create-worktree-channel", payload: { baseBranch: string }): void;
  }>();

  const t = useWorkspaceText();

  const gitGraph = useWorkspaceGitGraph({
    roomId: () => props.workspace.roomId.value,
    roots: () => props.workspace.roots.value,
    activeChannelId: () => props.workspace.activeChannelId.value,
  });

  function readStoredCommitOrder(): WorkspaceGitLogOrder {
    const raw = readStorageString(COMMIT_ORDER_STORAGE_KEY);
    if (raw === "date" || raw === "author-date" || raw === "topo") {
      return raw;
    }
    return "topo";
  }

  function readStoredBoolean(key: string, fallback: boolean): boolean {
    const raw = readStorageString(key);
    if (raw === "true") {
      return true;
    }
    if (raw === "false") {
      return false;
    }
    return fallback;
  }

  const rootSectionRef = ref<HTMLElement | null>(null);
  const settingsContainerRef = ref<HTMLElement | null>(null);
  const settingsTriggerRef = ref<HTMLButtonElement | null>(null);
  const settingsOpen = ref(false);
  const copiedSha = ref<string | null>(null);
  const tableScrollRef = ref<HTMLElement | null>(null);
  const uncommittedFilesRef = ref<InstanceType<typeof WorkspaceGitChangedFiles> | null>(null);
  const compareFilesRef = ref<InstanceType<typeof WorkspaceGitChangedFiles> | null>(null);
  const stashFilesRef = ref<InstanceType<typeof WorkspaceGitChangedFiles> | null>(null);
  const uncommittedFilesViewMode = ref<"tree" | "list">(readStoredFilesViewMode());
  const uncommittedFilterOpen = ref(false);
  const compareFilterOpen = ref(false);
  const stashFilterOpen = ref(false);
  const inlineDetailHeight = ref<number | null>(
    readOptionalStoredHeight(
      INLINE_DETAIL_HEIGHT_STORAGE_KEY,
      MIN_INLINE_HEIGHT,
      MAX_INLINE_HEIGHT,
    ),
  );
  const parentOutOfViewHint = ref(false);
  const syncFeedback = ref<string | null>(null);
  const mutatingOp = ref<string | null>(null);
  const lastConflictFiles = ref<string[]>([]);
  const filtersExpanded = ref(false);
  const pathDraft = ref("");
  const containerWidth = ref(1200);

  let copyResetTimer: ReturnType<typeof setTimeout> | null = null;
  let syncFeedbackTimer: ReturnType<typeof setTimeout> | null = null;
  let mutationAbortController: AbortController | null = null;
  let tagDetailAbortController: AbortController | null = null;
  let tagDetailRequestSeq = 0;
  let resizeObserver: ResizeObserver | null = null;
  let activeDragCleanup: (() => void) | null = null;

  type SyncActionKind = "fetch" | "pull" | "push";
  type MutationActionKind =
    | "checkout"
    | "create-branch"
    | "rename-branch"
    | "push-branch"
    | "delete-branch"
    | "delete-remote-branch"
    | "merge"
    | "rebase"
    | "cherry-pick"
    | "revert"
    | "reset"
    | "abort"
    | "continue"
    | "stash-push"
    | "stash-apply"
    | "stash-pop"
    | "stash-drop"
    | "stash-branch"
    | "create-tag"
    | "delete-tag"
    | "push-tag";
  type ActionDialogConfirmMeta = {
    checkboxChecked: boolean;
    selectedRemote: string;
  };
  type ActionDialogState = {
    open: boolean;
    title: string;
    description: string;
    confirmLabel: string;
    confirmTone: "primary" | "destructive";
    busyAgents: WorkspaceBusyAgent[];
    gitStderr: string;
    conflictedFiles: string[];
    requestId: string;
    expandErrorByDefault: boolean;
    checkboxLabel: string;
    checkboxChecked: boolean;
    showRemoteSelector: boolean;
    remoteOnlyWhenChecked: boolean;
    selectedRemote: string;
    remoteLabel: string;
    onConfirm: ((meta: ActionDialogConfirmMeta) => Promise<void>) | null;
  };
  type BranchDialogState = {
    open: boolean;
    mode: WorkspaceGitBranchDialogMode;
    startPoint: string;
    startPointLabel: string;
    initialName: string;
    stashIndex: number | null;
    serverError: string;
    serverErrorStderr: string;
    serverErrorRequestId: string;
  };
  type StashDialogState = {
    open: boolean;
    serverError: string;
    serverErrorStderr: string;
    serverErrorRequestId: string;
  };
  type TagDialogState = {
    open: boolean;
    targetSha: string;
    targetShortSha: string;
    serverError: string;
    serverErrorStderr: string;
    serverErrorRequestId: string;
  };
  type ResetDialogState = {
    open: boolean;
    targetSha: string;
    targetShortSha: string;
    targetSubject: string;
    serverError: string;
    serverErrorStderr: string;
    serverErrorRequestId: string;
  };
  type TagDetailDialogState = {
    open: boolean;
    tagName: string;
    loading: boolean;
    error: unknown;
    detail: WorkspaceGitTagDetailResponse | null;
  };
  type GraphContextTarget =
    | { kind: "commit"; commit: WorkspaceGitCommit; refItem: WorkspaceGitCommitRef | null }
    | { kind: "uncommitted" }
    | { kind: "stash"; stash: WorkspaceGitStash };
  type DisplayGraphRow =
    | { kind: "stash"; key: string; stash: WorkspaceGitStash; layout: GitGraphRowLayout }
    | {
        kind: "commit";
        key: string;
        commit: WorkspaceGitCommit;
        commitIndex: number;
        layout: GitGraphRowLayout | undefined;
      };

  function emptyActionDialog(): ActionDialogState {
    return {
      open: false,
      title: "",
      description: "",
      confirmLabel: "",
      confirmTone: "primary",
      busyAgents: [],
      gitStderr: "",
      conflictedFiles: [],
      requestId: "",
      expandErrorByDefault: false,
      checkboxLabel: "",
      checkboxChecked: false,
      showRemoteSelector: false,
      remoteOnlyWhenChecked: false,
      selectedRemote: "",
      remoteLabel: "",
      onConfirm: null,
    };
  }

  function emptyBranchDialog(): BranchDialogState {
    return {
      open: false,
      mode: "create",
      startPoint: "",
      startPointLabel: "",
      initialName: "",
      stashIndex: null,
      serverError: "",
      serverErrorStderr: "",
      serverErrorRequestId: "",
    };
  }

  function emptyStashDialog(): StashDialogState {
    return {
      open: false,
      serverError: "",
      serverErrorStderr: "",
      serverErrorRequestId: "",
    };
  }

  function emptyTagDialog(): TagDialogState {
    return {
      open: false,
      targetSha: "",
      targetShortSha: "",
      serverError: "",
      serverErrorStderr: "",
      serverErrorRequestId: "",
    };
  }

  function emptyResetDialog(): ResetDialogState {
    return {
      open: false,
      targetSha: "",
      targetShortSha: "",
      targetSubject: "",
      serverError: "",
      serverErrorStderr: "",
      serverErrorRequestId: "",
    };
  }

  function emptyTagDetailDialog(): TagDetailDialogState {
    return {
      open: false,
      tagName: "",
      loading: false,
      error: null,
      detail: null,
    };
  }

  const actionDialog = ref<ActionDialogState>(emptyActionDialog());
  const branchDialog = ref<BranchDialogState>(emptyBranchDialog());
  const stashDialog = ref<StashDialogState>(emptyStashDialog());
  const tagDialog = ref<TagDialogState>(emptyTagDialog());
  const resetDialog = ref<ResetDialogState>(emptyResetDialog());
  const tagDetailDialog = ref<TagDetailDialogState>(emptyTagDetailDialog());
  const contextTarget = ref<GraphContextTarget | null>(null);

  const isActionBusy = computed(() => gitGraph.isSyncing.value || mutatingOp.value !== null);

  const isSyncDisabled = computed(
    () =>
      !gitGraph.selectedRootId.value || !gitGraph.isSelectedRootGitRepo.value || isActionBusy.value,
  );

  const hasCustomViewPreferences = computed(
    () =>
      gitGraph.commitOrder.value !== "topo" ||
      gitGraph.firstParent.value ||
      !gitGraph.showStashes.value,
  );

  const hasAdvancedFilterValues = computed(() =>
    Boolean(gitGraph.authorQuery.value.trim() || gitGraph.activePathFilter.value),
  );

  const showAdvancedFilters = computed(
    () => filtersExpanded.value || hasAdvancedFilterValues.value,
  );

  const isFilteringActive = computed(() =>
    Boolean(
      gitGraph.activeSearchQuery.value ||
      gitGraph.activeAuthorQuery.value ||
      gitGraph.activePathFilter.value ||
      gitGraph.selectedBranches.value.length > 0 ||
      gitGraph.firstParent.value,
    ),
  );

  const hasOtherFiltersBesideSearch = computed(() =>
    Boolean(
      gitGraph.activeAuthorQuery.value ||
      gitGraph.activePathFilter.value ||
      gitGraph.selectedBranches.value.length > 0 ||
      gitGraph.firstParent.value,
    ),
  );

  const currentRootChanges = computed(() => {
    const rootId = gitGraph.selectedRootId.value;
    if (!rootId) {
      return null;
    }
    return props.workspace.changesByRootId.value.get(rootId) ?? null;
  });

  const filteredUncommittedFiles = computed<WorkspaceChangedFile[]>(() => {
    const group = currentRootChanges.value;
    if (!group || !gitGraph.isSelectedRootGitRepo.value || group.files.length === 0) {
      return [];
    }
    if (gitGraph.activeSearchQuery.value || gitGraph.activeAuthorQuery.value) {
      return [];
    }
    const pathFilter = gitGraph.activePathFilter.value;
    if (!pathFilter) {
      return group.files;
    }
    const prefix = `${pathFilter}/`;
    return group.files.filter((file) => {
      const normalized = normalizeRelativePath(file.path);
      if (normalized === pathFilter || normalized.startsWith(prefix)) {
        return true;
      }
      if (file.oldPath) {
        const normalizedOld = normalizeRelativePath(file.oldPath);
        return normalizedOld === pathFilter || normalizedOld.startsWith(prefix);
      }
      return false;
    });
  });

  const showUncommittedRow = computed(
    () => gitGraph.isSelectedRootGitRepo.value && filteredUncommittedFiles.value.length > 0,
  );

  const uncommittedCounts = computed(() => {
    let staged = 0;
    let unstaged = 0;
    let conflicted = 0;
    for (const file of filteredUncommittedFiles.value) {
      if (file.conflicted === true) {
        conflicted += 1;
        continue;
      }
      if (file.staged === true) {
        staged += 1;
      }
      if (file.unstaged === true || !file.staged) {
        unstaged += 1;
      }
    }
    return { staged, unstaged, conflicted };
  });

  const headCommitLayout = computed(() => {
    const commits = gitGraph.commits.value;
    const headIndex = commits.findIndex(
      (commit) =>
        commit.isHead || (gitGraph.headSha.value && commit.sha === gitGraph.headSha.value),
    );
    if (headIndex >= 0) {
      return gitGraph.layoutRows.value[headIndex] ?? null;
    }
    return null;
  });

  const uncommittedRowLayout = computed(() =>
    buildUncommittedGraphRowLayout(
      headCommitLayout.value?.lane ?? 0,
      headCommitLayout.value?.colorIndex ?? 0,
      Math.max(gitGraph.maxLanes.value, 1),
      {
        headSha: gitGraph.headSha.value,
        hasHead: Boolean(gitGraph.headSha.value || gitGraph.commits.value.length > 0),
      },
    ),
  );

  const uncommittedTotalStats = computed(() => {
    let insertions = 0;
    let deletions = 0;
    for (const file of filteredUncommittedFiles.value) {
      if (typeof file.insertions === "number" && file.insertions > 0) {
        insertions += file.insertions;
      }
      if (typeof file.deletions === "number" && file.deletions > 0) {
        deletions += file.deletions;
      }
    }
    return { insertions, deletions };
  });

  const uncommittedHasDirs = computed(() =>
    filteredUncommittedFiles.value.some((file) => normalizeRelativePath(file.path).includes("/")),
  );

  const uncommittedAllDirsExpanded = computed(() => {
    const exposed = uncommittedFilesRef.value as { allDirsExpanded?: boolean } | null;
    return exposed?.allDirsExpanded ?? true;
  });

  const isInlineNarrow = computed(() => containerWidth.value < INLINE_NARROW_BREAKPOINT);

  function estimateFileTreeRows(files: readonly { path: string }[]): number {
    const dirs = new Set<string>();
    for (const file of files) {
      const normalized = normalizeRelativePath(file.path);
      const parts = normalized.split("/");
      let acc = "";
      for (let i = 0; i < parts.length - 1; i += 1) {
        acc = acc ? `${acc}/${parts[i]}` : parts[i]!;
        dirs.add(acc);
      }
    }
    return files.length + dirs.size;
  }

  const uncommittedInlineHeightPx = computed(() => {
    if (inlineDetailHeight.value !== null) {
      return inlineDetailHeight.value;
    }
    return clampNumber(
      estimateFileTreeRows(filteredUncommittedFiles.value) * 25 + 28,
      168,
      DEFAULT_INLINE_MAX_HEIGHT,
    );
  });

  const commitInlineHeightPx = computed(() => {
    if (inlineDetailHeight.value !== null) {
      return inlineDetailHeight.value;
    }
    const detail = gitGraph.commitDetail.value;
    if (!detail) {
      return 210;
    }
    const fileRows = estimateFileTreeRows(detail.files);
    const bodyLines = detail.body.trim() ? detail.body.trim().split(/\r?\n/).length : 0;
    const metaHeight = 148 + bodyLines * 20 + (detail.refs.length > 0 ? 24 : 0);
    const filesHeight = fileRows * 25 + 32 + (detail.parents.length > 1 ? 32 : 0);
    return clampNumber(Math.max(metaHeight, filesHeight), 210, DEFAULT_COMMIT_INLINE_MAX_HEIGHT);
  });

  const stashInlineHeightPx = computed(() => {
    if (inlineDetailHeight.value !== null) {
      return inlineDetailHeight.value;
    }
    const files = gitGraph.stashDetail.value?.files ?? [];
    return clampNumber(estimateFileTreeRows(files) * 25 + 48, 196, DEFAULT_INLINE_MAX_HEIGHT);
  });

  const compareInlineHeightPx = computed(() => {
    if (inlineDetailHeight.value !== null) {
      return inlineDetailHeight.value;
    }
    const files = gitGraph.compareDetail.value?.files ?? [];
    return clampNumber(estimateFileTreeRows(files) * 25 + 48, 196, DEFAULT_INLINE_MAX_HEIGHT);
  });

  const loadedCommitShaSet = computed(() => {
    const set = new Set<string>();
    for (const item of displayRows.value) {
      if (item.kind === "commit") {
        set.add(item.commit.sha);
      }
    }
    return set;
  });

  const isSelectedCommitOutOfView = computed(() => {
    const sha = gitGraph.selectedCommitSha.value;
    return Boolean(sha && !loadedCommitShaSet.value.has(sha));
  });

  const compareInlineAnchor = computed<string | null>(() => {
    const target = gitGraph.compareTarget.value;
    if (!target) {
      return null;
    }
    if (target.headIsWorking && showUncommittedRow.value) {
      return "uncommitted";
    }
    if (target.headSha && loadedCommitShaSet.value.has(target.headSha)) {
      return target.headSha;
    }
    if (loadedCommitShaSet.value.has(target.baseSha)) {
      return target.baseSha;
    }
    return "fallback";
  });

  const activeStashSummary = computed<WorkspaceGitStash | null>(() => {
    if (gitGraph.stashDetail.value) {
      return gitGraph.stashDetail.value;
    }
    return gitGraph.selectedStash.value;
  });

  const activeStashSelector = computed(() => {
    if (gitGraph.stashDetail.value?.selector) {
      return gitGraph.stashDetail.value.selector;
    }
    if (gitGraph.selectedStash.value?.selector) {
      return gitGraph.selectedStash.value.selector;
    }
    const index = gitGraph.selectedStashIndex.value;
    return index !== null ? `stash@{${index}}` : "";
  });

  const actionDialogRemoteOptions = computed(() => {
    if (!actionDialog.value.showRemoteSelector) {
      return [];
    }
    if (actionDialog.value.remoteOnlyWhenChecked && !actionDialog.value.checkboxChecked) {
      return [];
    }
    return gitGraph.remotes.value;
  });

  const compareHeaderTitle = computed(() => {
    const target = gitGraph.compareTarget.value;
    if (!target) {
      return "";
    }
    const baseShort =
      gitGraph.compareDetail.value?.baseCommit.shortSha || target.baseSha.slice(0, 8);
    const headLabel = target.headIsWorking
      ? t("workspace.gitGraph.compareDiffWorkingLabel")
      : gitGraph.compareDetail.value?.headCommit?.shortSha || target.headSha?.slice(0, 8) || "";
    return t("workspace.gitGraph.compareHeaderTitle", { base: baseShort, head: headLabel });
  });

  const contextTags = computed<WorkspaceGitCommitRef[]>(() => {
    const target = contextTarget.value;
    if (!target || target.kind !== "commit") {
      return [];
    }
    if (target.refItem) {
      return target.refItem.kind === "tag" ? [target.refItem] : [];
    }
    return target.commit.refs.filter((item) => item.kind === "tag");
  });

  const contextHeadBranch = computed<WorkspaceGitCommitRef | null>(() => {
    const target = contextTarget.value;
    if (!target || target.kind !== "commit") {
      return null;
    }
    if (target.refItem) {
      return target.refItem.kind === "local" && target.refItem.isHead ? target.refItem : null;
    }
    return target.commit.refs.find((item) => item.kind === "local" && item.isHead) ?? null;
  });

  const contextLocalBranches = computed<WorkspaceGitCommitRef[]>(() => {
    const target = contextTarget.value;
    if (!target || target.kind !== "commit") {
      return [];
    }
    if (target.refItem) {
      if (target.refItem.kind === "local" && !target.refItem.isHead) {
        return [target.refItem];
      }
      return [];
    }
    return target.commit.refs.filter((item) => item.kind === "local" && !item.isHead);
  });

  const contextRemoteBranches = computed<WorkspaceGitCommitRef[]>(() => {
    const target = contextTarget.value;
    if (!target || target.kind !== "commit") {
      return [];
    }
    if (target.refItem) {
      if (target.refItem.kind === "remote") {
        return [target.refItem];
      }
      return [];
    }
    return target.commit.refs.filter((item) => item.kind === "remote");
  });

  const contextIsMergeCommit = computed(
    () => contextTarget.value?.kind === "commit" && contextTarget.value.commit.parents.length > 1,
  );
  const contextCanMerge = computed(() =>
    Boolean(gitGraph.headBranch.value && !gitGraph.isDetached.value),
  );

  const changesConflictedFiles = computed<string[]>(() => {
    const rootId = gitGraph.selectedRootId.value;
    if (!rootId) {
      return [];
    }
    const files = props.workspace.changesByRootId.value.get(rootId)?.files ?? [];
    return files.filter((file) => file.conflicted === true).map((file) => file.path);
  });

  const effectiveConflictedFiles = computed<string[]>(() => {
    const seen = new Set<string>();
    const merged: string[] = [];
    for (const file of [...changesConflictedFiles.value, ...lastConflictFiles.value]) {
      if (seen.has(file)) {
        continue;
      }
      seen.add(file);
      merged.push(file);
    }
    return merged;
  });

  const showConflictBanner = computed(() =>
    Boolean(
      gitGraph.selectedRootId.value &&
      gitGraph.isSelectedRootGitRepo.value &&
      (gitGraph.inProgressOp.value !== null || effectiveConflictedFiles.value.length > 0),
    ),
  );

  const activeBusyAgents = computed<WorkspaceBusyAgent[]>(() => {
    const rootId = gitGraph.selectedRootId.value;
    const fromRefs = gitGraph.busyAgents.value;
    const fromChanges = rootId
      ? (props.workspace.changesByRootId.value.get(rootId)?.busyAgents ?? [])
      : [];
    const seen = new Set<string>();
    const merged: WorkspaceBusyAgent[] = [];
    for (const agent of [...fromRefs, ...fromChanges]) {
      const key = `${agent.channelId}\0${agent.memberId}`;
      if (seen.has(key)) {
        continue;
      }
      seen.add(key);
      merged.push(agent);
    }
    return merged;
  });

  const isRefreshing = computed(() => gitGraph.logLoading.value || gitGraph.refsLoading.value);

  const showStashesInGraph = computed(
    () =>
      gitGraph.isSelectedRootGitRepo.value &&
      gitGraph.showStashes.value &&
      gitGraph.stashes.value.length > 0 &&
      !gitGraph.activeSearchQuery.value &&
      !gitGraph.activeAuthorQuery.value &&
      !gitGraph.activePathFilter.value,
  );

  const displayRows = computed<DisplayGraphRow[]>(() => {
    const commits = gitGraph.commits.value;
    const baseMaxLanes = Math.max(gitGraph.maxLanes.value, 1);
    const rows: DisplayGraphRow[] = [];

    if (!showStashesInGraph.value) {
      for (let index = 0; index < commits.length; index += 1) {
        const commit = commits[index]!;
        rows.push({
          kind: "commit",
          key: commit.sha,
          commit,
          commitIndex: index,
          layout: rowLayout(commit.sha, index),
        });
      }
      return rows;
    }

    const commitShaSet = new Set(commits.map((item) => item.sha));
    const stashesByParent = new Map<string, WorkspaceGitStash[]>();
    const orphanStashes: WorkspaceGitStash[] = [];

    for (const stash of gitGraph.stashes.value) {
      if (commitShaSet.has(stash.parentSha)) {
        const bucket = stashesByParent.get(stash.parentSha);
        if (bucket) {
          bucket.push(stash);
        } else {
          stashesByParent.set(stash.parentSha, [stash]);
        }
      } else {
        orphanStashes.push(stash);
      }
    }

    const firstRow = commits.length > 0 ? rowLayout(commits[0]!.sha, 0) : undefined;
    const topPassThrough = firstRow ? collectIncomingRailsForRow(firstRow) : [];
    const fallbackLane = headCommitLayout.value?.lane ?? 0;
    const fallbackColor = headCommitLayout.value?.colorIndex ?? 0;

    for (const stash of orphanStashes) {
      rows.push({
        kind: "stash",
        key: `${GIT_GRAPH_STASH_PREFIX}${stash.index}:${stash.sha}`,
        stash,
        layout: buildStashGraphRowLayout(fallbackLane, fallbackColor, baseMaxLanes, {
          sha: `${GIT_GRAPH_STASH_PREFIX}${stash.index}`,
          parentSha: stash.parentSha,
          passThroughRails: topPassThrough,
        }),
      });
    }

    for (let index = 0; index < commits.length; index += 1) {
      const commit = commits[index]!;
      const layout = rowLayout(commit.sha, index);
      const attached = stashesByParent.get(commit.sha);
      if (attached && attached.length > 0) {
        const passThroughRails = layout ? collectIncomingRailsForRow(layout) : [];
        const parentLane = layout?.lane ?? 0;
        const parentColor = layout?.colorIndex ?? 0;
        for (const stash of attached) {
          rows.push({
            kind: "stash",
            key: `${GIT_GRAPH_STASH_PREFIX}${stash.index}:${stash.sha}`,
            stash,
            layout: buildStashGraphRowLayout(parentLane, parentColor, baseMaxLanes, {
              sha: `${GIT_GRAPH_STASH_PREFIX}${stash.index}`,
              parentSha: stash.parentSha,
              passThroughRails,
            }),
          });
        }
      }
      rows.push({
        kind: "commit",
        key: commit.sha,
        commit,
        commitIndex: index,
        layout,
      });
    }

    return rows;
  });

  const visibleStashCount = computed(() =>
    showStashesInGraph.value ? gitGraph.stashes.value.length : 0,
  );

  const graphMaxLanes = computed(() => {
    let max = Math.max(gitGraph.maxLanes.value, 1);
    for (const item of displayRows.value) {
      if (item.kind === "stash" && item.layout.maxLanes > max) {
        max = item.layout.maxLanes;
      }
    }
    return max;
  });
  const graphColumnWidth = computed(() =>
    Math.max(56, gitGraphRowSvgWidth(graphMaxLanes.value, GIT_GRAPH_DEFAULT_GEOMETRY) + 8),
  );

  function rowLayout(sha: string, index: number): GitGraphRowLayout | undefined {
    const row = gitGraph.layoutRows.value[index];
    if (row && row.sha === sha) {
      return row;
    }
    return gitGraph.layoutBySha.value.get(sha);
  }

  function commitRowClass(sha: string): Record<string, boolean> {
    const compare = gitGraph.compareTarget.value;
    const expanded = sha === gitGraph.selectedCommitSha.value || compareInlineAnchor.value === sha;
    return {
      "is-selected": sha === gitGraph.selectedCommitSha.value,
      "is-expanded": expanded,
      "is-compare-base": compare?.baseSha === sha,
      "is-compare-head": Boolean(compare && !compare.headIsWorking && compare.headSha === sha),
      "is-compare-anchor": !compare && gitGraph.compareAnchorSha.value === sha,
    };
  }

  function isRowSelectedOrCompared(sha: string): boolean {
    const compare = gitGraph.compareTarget.value;
    if (sha === gitGraph.selectedCommitSha.value) {
      return true;
    }
    if (compare) {
      return compare.baseSha === sha || (!compare.headIsWorking && compare.headSha === sha);
    }
    return gitGraph.compareAnchorSha.value === sha;
  }

  function formatRootOptionLabel(root: WorkspaceRoot): string {
    const base =
      root.kind === "main"
        ? root.label || t("workspace.sidebar.rootMainBadge")
        : root.channelName || root.label || t("workspace.sidebar.rootWorktreeBadge");
    if (!root.isGitRepo) {
      return `${base} ${t("workspace.gitGraph.nonGitSuffix")}`;
    }
    return root.branch ? `${base} (${root.branch})` : base;
  }

  function hasOtherWorktreeCheckout(item: WorkspaceGitCommitRef): boolean {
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

  function formatRefBadgeTitle(item: WorkspaceGitCommitRef): string {
    if (hasOtherWorktreeCheckout(item)) {
      return `${item.fullName} · ${formatWorktreeTooltip(item.checkedOutWorktree!)}`;
    }
    return item.fullName;
  }

  function refBadgeClass(item: WorkspaceGitCommitRef): Record<string, boolean> {
    return {
      "is-local": item.kind === "local",
      "is-remote": item.kind === "remote",
      "is-tag": item.kind === "tag",
      "is-head": item.isHead,
      "has-worktree": hasOtherWorktreeCheckout(item),
    };
  }

  function onContextSwitchWorktreeChannel(channelId: string): void {
    const trimmed = channelId.trim();
    if (!trimmed) {
      return;
    }
    emit("switch-channel", trimmed);
  }

  async function onContextViewWorktreeInGraph(rootId: string): Promise<void> {
    const trimmed = rootId.trim();
    if (!trimmed) {
      return;
    }
    if (!props.workspace.rootById.value.has(trimmed)) {
      await props.workspace.loadRoots(true);
    }
    await gitGraph.selectRoot(trimmed);
  }

  function onContextCreateWorktreeChannel(baseBranch: string): void {
    if (!props.canCreateWorktreeChannel) {
      return;
    }
    const trimmed = baseBranch.trim();
    if (!trimmed) {
      return;
    }
    emit("create-worktree-channel", { baseBranch: trimmed });
  }

  function onContextQuoteCommit(commit: WorkspaceGitCommit): void {
    if (!props.canQuoteToChat) {
      return;
    }
    const text = formatWorkspaceCommitReference({
      shortSha: commit.shortSha || commit.sha.slice(0, 8),
      subject: commit.subject,
    });
    if (text) {
      emit("quote-commit", text);
    }
  }

  function formatShortCommitDate(iso: string): string {
    if (!iso || Number.isNaN(Date.parse(iso))) {
      return iso;
    }
    return formatCompactDateTime(iso);
  }

  function formatFullCommitDate(iso: string): string {
    if (!iso || Number.isNaN(Date.parse(iso))) {
      return iso;
    }
    return formatDateTime(iso);
  }

  function formatAuthorTitle(name: string, email: string): string {
    return email ? `${name} <${email}>` : name;
  }

  function onRepoChange(event: Event): void {
    const value = (event.target as HTMLSelectElement | null)?.value ?? "";
    if (value) {
      void gitGraph.selectRoot(value);
    }
  }

  function onSelectCommitOrder(order: WorkspaceGitLogOrder): void {
    writeStorageString(COMMIT_ORDER_STORAGE_KEY, order);
    void gitGraph.setCommitOrder(order);
  }

  function onToggleFirstParentPreference(): void {
    const next = !gitGraph.firstParent.value;
    writeStorageString(FIRST_PARENT_STORAGE_KEY, String(next));
    void gitGraph.setFirstParent(next);
  }

  function onToggleShowStashesPreference(): void {
    const next = !gitGraph.showStashes.value;
    writeStorageString(SHOW_STASHES_STORAGE_KEY, String(next));
    gitGraph.setShowStashes(next);
  }

  function onResetViewPreferences(): void {
    writeStorageString(COMMIT_ORDER_STORAGE_KEY, "topo");
    writeStorageString(FIRST_PARENT_STORAGE_KEY, "false");
    writeStorageString(SHOW_STASHES_STORAGE_KEY, "true");
    gitGraph.setShowStashes(true);
    if (gitGraph.firstParent.value) {
      void gitGraph.setFirstParent(false);
    }
    if (gitGraph.commitOrder.value !== "topo") {
      void gitGraph.setCommitOrder("topo");
    }
  }

  function closeSettings(): void {
    settingsOpen.value = false;
  }

  function closeSettingsAndFocusTrigger(): void {
    settingsOpen.value = false;
    settingsTriggerRef.value?.focus();
  }

  function toggleSettingsOpen(): void {
    if (!gitGraph.isSelectedRootGitRepo.value) {
      return;
    }
    settingsOpen.value = !settingsOpen.value;
  }

  function onSettingsDocumentPointerDown(event: Event): void {
    if (!settingsOpen.value) {
      return;
    }
    const container = settingsContainerRef.value;
    const target = event.target;
    if (container && target instanceof Node && container.contains(target)) {
      return;
    }
    closeSettings();
  }

  let settingsListenersAttached = false;
  function attachSettingsListeners(): void {
    if (settingsListenersAttached || typeof document === "undefined") {
      return;
    }
    document.addEventListener("pointerdown", onSettingsDocumentPointerDown, true);
    settingsListenersAttached = true;
  }

  function detachSettingsListeners(): void {
    if (!settingsListenersAttached || typeof document === "undefined") {
      return;
    }
    document.removeEventListener("pointerdown", onSettingsDocumentPointerDown, true);
    settingsListenersAttached = false;
  }

  watch(settingsOpen, (isOpen) => {
    if (isOpen) {
      attachSettingsListeners();
    } else {
      detachSettingsListeners();
    }
  });

  watch(
    () => gitGraph.isSelectedRootGitRepo.value,
    (isGitRepo) => {
      if (!isGitRepo && settingsOpen.value) {
        closeSettings();
      }
    },
  );

  {
    const savedOrder = readStoredCommitOrder();
    if (savedOrder !== gitGraph.commitOrder.value) {
      gitGraph.commitOrder.value = savedOrder;
    }
    const savedFirstParent = readStoredBoolean(FIRST_PARENT_STORAGE_KEY, false);
    if (savedFirstParent !== gitGraph.firstParent.value) {
      gitGraph.firstParent.value = savedFirstParent;
    }
    const savedShowStashes = readStoredBoolean(SHOW_STASHES_STORAGE_KEY, true);
    if (savedShowStashes !== gitGraph.showStashes.value) {
      gitGraph.showStashes.value = savedShowStashes;
    }
  }

  function onSearchInput(event: Event): void {
    const value = (event.target as HTMLInputElement | null)?.value ?? "";
    gitGraph.setSearchQuery(value);
  }

  function onAuthorInput(event: Event): void {
    const value = (event.target as HTMLInputElement | null)?.value ?? "";
    gitGraph.setAuthorQuery(value);
  }

  async function onApplyPathDraft(): Promise<void> {
    await gitGraph.setPathFilter(pathDraft.value);
    pathDraft.value = gitGraph.activePathFilter.value;
  }

  async function onClearPathFilter(): Promise<void> {
    pathDraft.value = "";
    await gitGraph.clearPathFilter();
  }

  async function onClearAllFilters(): Promise<void> {
    pathDraft.value = "";
    await gitGraph.clearAllFilters();
  }

  function onSelectCommitRow(sha: string): void {
    parentOutOfViewHint.value = false;
    void gitGraph.selectCommit(sha);
  }

  function onToggleCommitRow(sha: string): void {
    if (gitGraph.selectedCommitSha.value === sha) {
      onCloseDetail();
      return;
    }
    onSelectCommitRow(sha);
  }

  function onSelectStashRow(index: number): void {
    parentOutOfViewHint.value = false;
    void gitGraph.selectStash(index);
  }

  function onToggleStashRow(index: number): void {
    if (gitGraph.selectedStashIndex.value === index) {
      void gitGraph.selectStash(null);
      return;
    }
    onSelectStashRow(index);
  }

  function onRetryStashDetail(): void {
    const index = gitGraph.selectedStashIndex.value;
    if (index !== null) {
      void gitGraph.loadStashDetail(index, true);
    }
  }

  function onCommitRowClick(event: MouseEvent, sha: string): void {
    if (event.ctrlKey || event.metaKey) {
      parentOutOfViewHint.value = false;
      void gitGraph.toggleCompareCommit(sha);
      return;
    }
    onToggleCommitRow(sha);
  }

  function onToggleUncommittedRow(): void {
    gitGraph.selectUncommitted(!gitGraph.uncommittedSelected.value);
  }

  function onUncommittedRowClick(event: MouseEvent): void {
    if (event.ctrlKey || event.metaKey) {
      const baseSha =
        gitGraph.compareAnchorSha.value ??
        gitGraph.compareTarget.value?.baseSha ??
        gitGraph.selectedCommitSha.value;
      if (baseSha) {
        void gitGraph.compareWithWorking(baseSha);
        return;
      }
    }
    onToggleUncommittedRow();
  }

  function setUncommittedFilesViewMode(mode: "tree" | "list"): void {
    uncommittedFilesViewMode.value = mode;
    writeStorageString(FILES_VIEW_MODE_STORAGE_KEY, mode);
  }

  function onToggleUncommittedExpandAll(): void {
    uncommittedFilesRef.value?.toggleExpandAllDirs();
  }

  function onToggleUncommittedFilter(): void {
    if (uncommittedFilterOpen.value) {
      uncommittedFilterOpen.value = false;
      const exposed = uncommittedFilesRef.value as { filterQuery?: string } | null;
      if (exposed && "filterQuery" in exposed) {
        exposed.filterQuery = "";
      }
    } else {
      uncommittedFilterOpen.value = true;
    }
  }

  function onToggleCompareFilter(): void {
    if (compareFilterOpen.value) {
      compareFilterOpen.value = false;
      const exposed = compareFilesRef.value as { filterQuery?: string } | null;
      if (exposed && "filterQuery" in exposed) {
        exposed.filterQuery = "";
      }
    } else {
      compareFilterOpen.value = true;
    }
  }

  function onToggleStashFilter(): void {
    if (stashFilterOpen.value) {
      stashFilterOpen.value = false;
      const exposed = stashFilesRef.value as { filterQuery?: string } | null;
      if (exposed && "filterQuery" in exposed) {
        exposed.filterQuery = "";
      }
    } else {
      stashFilterOpen.value = true;
    }
  }

  function onInlineResizerMouseDown(event: MouseEvent): void {
    if (typeof window === "undefined") {
      return;
    }
    cleanupActiveDrag();
    const startY = event.clientY;
    const shell = (event.currentTarget as HTMLElement | null)?.parentElement ?? null;
    const measuredHeight = shell?.getBoundingClientRect().height ?? 0;
    const startHeight =
      inlineDetailHeight.value ??
      clampNumber(
        measuredHeight > 0 ? measuredHeight : DEFAULT_INLINE_MAX_HEIGHT,
        MIN_INLINE_HEIGHT,
        MAX_INLINE_HEIGHT,
      );

    const onMove = (moveEvent: MouseEvent) => {
      const delta = moveEvent.clientY - startY;
      inlineDetailHeight.value = clampNumber(
        startHeight + delta,
        MIN_INLINE_HEIGHT,
        MAX_INLINE_HEIGHT,
      );
    };

    const onUp = () => {
      if (inlineDetailHeight.value !== null) {
        writeStorageString(INLINE_DETAIL_HEIGHT_STORAGE_KEY, String(inlineDetailHeight.value));
      }
      cleanupActiveDrag();
    };

    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
    activeDragCleanup = () => {
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
    };
  }

  function onResetInlineDetailHeight(): void {
    inlineDetailHeight.value = null;
    removeStorageKey(INLINE_DETAIL_HEIGHT_STORAGE_KEY);
  }

  function onContextSelectForCompare(commit: WorkspaceGitCommit): void {
    if (gitGraph.compareAnchorSha.value === commit.sha) {
      gitGraph.setCompareAnchor(null);
      return;
    }
    gitGraph.setCompareAnchor(commit.sha);
  }

  function onContextCompareWithAnchor(commit: WorkspaceGitCommit): void {
    const anchor = gitGraph.compareAnchorSha.value;
    if (!anchor || anchor === commit.sha) {
      return;
    }
    void gitGraph.startCompare(anchor, commit.sha);
  }

  function onCloseDetail(): void {
    parentOutOfViewHint.value = false;
    void gitGraph.selectCommit(null);
  }

  function onRetryDetail(): void {
    const sha = gitGraph.selectedCommitSha.value;
    if (sha) {
      void gitGraph.loadCommitDetail(sha, true, gitGraph.selectedParentIndex.value);
    }
  }

  function onRetryCompare(): void {
    const target = gitGraph.compareTarget.value;
    if (target) {
      void gitGraph.startCompare(target.baseSha, target.headSha, {
        headIsWorking: target.headIsWorking,
        force: true,
      });
    }
  }

  function scrollCommitRowIntoView(sha: string): void {
    const container = tableScrollRef.value;
    if (!container || typeof container.querySelectorAll !== "function") {
      return;
    }
    const rows = container.querySelectorAll<HTMLElement>("[data-commit-sha]");
    for (const row of rows) {
      if (row.dataset.commitSha === sha && typeof row.scrollIntoView === "function") {
        row.scrollIntoView({ block: "nearest" });
        return;
      }
    }
  }

  async function onJumpToHead(): Promise<void> {
    if (!gitGraph.isSelectedRootGitRepo.value) {
      return;
    }
    const findLoadedHead = () =>
      gitGraph.commits.value.find(
        (commit) =>
          commit.isHead || (gitGraph.headSha.value && commit.sha === gitGraph.headSha.value),
      );
    let headMatch = findLoadedHead();
    if (!headMatch && isFilteringActive.value) {
      await onClearAllFilters();
      headMatch = findLoadedHead();
      if (headMatch) {
        showSyncFeedback(t("workspace.gitGraph.jumpToHeadResetAndJump"));
      }
    }
    if (!headMatch) {
      showSyncFeedback(t("workspace.gitGraph.jumpToHeadNotFound"));
      return;
    }
    await gitGraph.selectCommit(headMatch.sha);
    await nextTick();
    scrollCommitRowIntoView(headMatch.sha);
  }

  function onTableScroll(): void {
    const el = tableScrollRef.value;
    if (
      !el ||
      !gitGraph.hasMore.value ||
      gitGraph.logLoadingMore.value ||
      gitGraph.logLoading.value
    ) {
      return;
    }
    const remaining = el.scrollHeight - el.scrollTop - el.clientHeight;
    if (remaining < AUTO_LOAD_SCROLL_THRESHOLD) {
      void gitGraph.loadMore();
    }
  }

  function isEditableTarget(target: EventTarget | null): boolean {
    if (!target || typeof target !== "object" || !("tagName" in target)) {
      return false;
    }
    const tag = String((target as { tagName: string }).tagName).toUpperCase();
    return tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT";
  }

  function onGraphKeydown(event: KeyboardEvent): void {
    if (event.key === "Escape") {
      if (settingsOpen.value) {
        event.preventDefault();
        closeSettingsAndFocusTrigger();
        return;
      }
      if (gitGraph.isComparing.value || gitGraph.compareAnchorSha.value) {
        event.preventDefault();
        gitGraph.clearCompare();
        return;
      }
      if (gitGraph.selectedStashIndex.value !== null) {
        event.preventDefault();
        void gitGraph.selectStash(null);
        return;
      }
      if (gitGraph.uncommittedSelected.value) {
        event.preventDefault();
        gitGraph.selectUncommitted(false);
        return;
      }
      if (gitGraph.selectedCommitSha.value) {
        event.preventDefault();
        onCloseDetail();
      }
      return;
    }

    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") {
      return;
    }
    if (isEditableTarget(event.target)) {
      return;
    }
    type NavEntry =
      | { kind: "uncommitted"; key: string }
      | { kind: "stash"; key: string; index: number }
      | { kind: "commit"; key: string; sha: string };
    const ordered: NavEntry[] = [
      ...(showUncommittedRow.value
        ? [{ kind: "uncommitted" as const, key: GIT_GRAPH_UNCOMMITTED_SHA }]
        : []),
      ...displayRows.value.map((item) =>
        item.kind === "stash"
          ? {
              kind: "stash" as const,
              key: `${GIT_GRAPH_STASH_PREFIX}${item.stash.index}`,
              index: item.stash.index,
            }
          : { kind: "commit" as const, key: item.commit.sha, sha: item.commit.sha },
      ),
    ];
    if (ordered.length === 0) {
      return;
    }
    event.preventDefault();
    const currentKey = gitGraph.uncommittedSelected.value
      ? GIT_GRAPH_UNCOMMITTED_SHA
      : gitGraph.selectedStashIndex.value !== null
        ? `${GIT_GRAPH_STASH_PREFIX}${gitGraph.selectedStashIndex.value}`
        : gitGraph.selectedCommitSha.value;
    const currentIndex = currentKey ? ordered.findIndex((entry) => entry.key === currentKey) : -1;
    const delta = event.key === "ArrowDown" ? 1 : -1;
    const nextIndex =
      currentIndex < 0
        ? delta > 0
          ? 0
          : ordered.length - 1
        : Math.max(0, Math.min(ordered.length - 1, currentIndex + delta));
    const nextEntry = ordered[nextIndex];
    if (!nextEntry || nextEntry.key === currentKey) {
      return;
    }
    if (nextEntry.kind === "uncommitted") {
      gitGraph.selectUncommitted(true);
      void nextTick(() => scrollCommitRowIntoView(GIT_GRAPH_UNCOMMITTED_SHA));
    } else if (nextEntry.kind === "stash") {
      onSelectStashRow(nextEntry.index);
    } else {
      onSelectCommitRow(nextEntry.sha);
      void nextTick(() => scrollCommitRowIntoView(nextEntry.sha));
    }
  }

  function cleanupActiveDrag(): void {
    if (activeDragCleanup) {
      activeDragCleanup();
      activeDragCleanup = null;
    }
  }

  async function onSelectParent(parentSha: string): Promise<void> {
    const loadedMatch = gitGraph.commits.value.find(
      (commit) => commit.sha === parentSha || commit.sha.startsWith(parentSha),
    );
    parentOutOfViewHint.value = !loadedMatch;
    const targetSha = loadedMatch?.sha ?? parentSha;
    await gitGraph.selectCommit(targetSha);
    if (loadedMatch) {
      await nextTick();
      scrollCommitRowIntoView(loadedMatch.sha);
    }
  }

  function onOpenCommitDiff(file: WorkspaceGitCommitFile): void {
    const rootId = gitGraph.selectedRootId.value;
    const detail = gitGraph.commitDetail.value;
    const sha = detail?.sha ?? gitGraph.selectedCommitSha.value;
    if (!rootId || !sha) {
      return;
    }
    props.workspace.openCommitDiff(rootId, sha, file.path, {
      oldPath: file.oldPath,
      shortSha: detail?.shortSha ?? sha.slice(0, 8),
      parentIndex: gitGraph.selectedParentIndex.value,
    });
  }

  function onOpenCommitFile(file: WorkspaceGitCommitFile): void {
    const rootId = gitGraph.selectedRootId.value;
    const detail = gitGraph.commitDetail.value;
    const sha = detail?.sha ?? gitGraph.selectedCommitSha.value;
    if (!rootId || !sha) {
      return;
    }
    props.workspace.openCommitFile(rootId, sha, file.path, {
      shortSha: detail?.shortSha ?? sha.slice(0, 8),
    });
  }

  function onOpenCompareDiff(file: GitChangedFileLike): void {
    const rootId = gitGraph.selectedRootId.value;
    const target = gitGraph.compareTarget.value;
    const detail = gitGraph.compareDetail.value;
    if (!rootId || !target) {
      return;
    }
    props.workspace.openCommitCompareDiff(rootId, target.baseSha, target.headSha, file.path, {
      oldPath: file.oldPath ?? null,
      baseShortSha: detail?.baseCommit.shortSha ?? target.baseSha.slice(0, 8),
      headShortSha: detail?.headCommit?.shortSha ?? target.headSha?.slice(0, 8),
      headIsWorking: target.headIsWorking,
    });
  }

  function onOpenUncommittedFileDiff(file: GitChangedFileLike): void {
    const rootId = gitGraph.selectedRootId.value;
    if (!rootId) {
      return;
    }
    props.workspace.openDiff(rootId, file.path);
  }

  function onOpenStashFileDiff(file: GitChangedFileLike): void {
    const rootId = gitGraph.selectedRootId.value;
    const detail = gitGraph.stashDetail.value;
    const index = detail?.index ?? gitGraph.selectedStashIndex.value;
    if (!rootId || index === null) {
      return;
    }
    props.workspace.openStashDiff(rootId, index, file.path, {
      oldPath: file.oldPath ?? null,
      selector: detail?.selector ?? `stash@{${index}}`,
    });
  }

  function onOpenWorkingFile(file: GitChangedFileLike): void {
    const rootId = gitGraph.selectedRootId.value;
    if (!rootId) {
      return;
    }
    props.workspace.openFile(rootId, file.path, { viewKind: "source" });
  }

  function onViewFileHistory(file: GitChangedFileLike): void {
    const normalized = normalizeRelativePath(file.path);
    pathDraft.value = normalized;
    void gitGraph.setPathFilter(normalized);
  }

  function actionDisplayName(action: SyncActionKind): string {
    if (action === "fetch") {
      return t("workspace.gitGraph.fetch");
    }
    if (action === "pull") {
      return t("workspace.gitGraph.pull");
    }
    return t("workspace.gitGraph.push");
  }

  function showSyncFeedback(message: string): void {
    syncFeedback.value = message;
    if (syncFeedbackTimer !== null) {
      clearTimeout(syncFeedbackTimer);
    }
    syncFeedbackTimer = setTimeout(() => {
      syncFeedbackTimer = null;
      syncFeedback.value = null;
    }, 4000);
  }

  function defaultRemoteName(preferred?: string | null): string {
    const remotes = gitGraph.remotes.value;
    if (preferred && remotes.some((item) => item.name === preferred)) {
      return preferred;
    }
    const upstream = gitGraph.upstream.value;
    if (upstream) {
      const matched = remotes.find((item) => upstream.startsWith(`${item.name}/`));
      if (matched) {
        return matched.name;
      }
    }
    const origin = remotes.find((item) => item.name === "origin");
    return origin?.name ?? remotes[0]?.name ?? "";
  }

  function parseRemoteBranchRef(refItem: WorkspaceGitCommitRef): {
    remote: string;
    branch: string;
  } | null {
    if (refItem.remote && refItem.name.startsWith(`${refItem.remote}/`)) {
      const branch = refItem.name.slice(refItem.remote.length + 1);
      if (branch) {
        return { remote: refItem.remote, branch };
      }
    }
    const sortedRemotes = [...gitGraph.remotes.value].sort((a, b) => b.name.length - a.name.length);
    for (const remote of sortedRemotes) {
      if (refItem.name.startsWith(`${remote.name}/`)) {
        const branch = refItem.name.slice(remote.name.length + 1);
        if (branch) {
          return { remote: remote.name, branch };
        }
      }
    }
    const slash = refItem.name.indexOf("/");
    if (slash > 0 && slash < refItem.name.length - 1) {
      return {
        remote: refItem.name.slice(0, slash),
        branch: refItem.name.slice(slash + 1),
      };
    }
    return null;
  }

  function closeActionDialog(): void {
    actionDialog.value = emptyActionDialog();
  }

  function onUpdateActionDialogCheckbox(checked: boolean): void {
    actionDialog.value = { ...actionDialog.value, checkboxChecked: checked };
  }

  function onUpdateActionDialogRemote(remote: string): void {
    actionDialog.value = { ...actionDialog.value, selectedRemote: remote };
  }

  async function onConfirmActionDialog(): Promise<void> {
    const callback = actionDialog.value.onConfirm;
    const meta: ActionDialogConfirmMeta = {
      checkboxChecked: actionDialog.value.checkboxChecked,
      selectedRemote: actionDialog.value.selectedRemote,
    };
    closeActionDialog();
    if (callback) {
      await callback(meta);
    }
  }

  function openSetUpstreamDialog(
    busyAgents: WorkspaceBusyAgent[],
    gitStderr = "",
    requestId = "",
    preferredRemote?: string,
  ): void {
    const branch = gitGraph.headBranch.value;
    const hasMultipleRemotes = gitGraph.remotes.value.length > 1;
    actionDialog.value = {
      ...emptyActionDialog(),
      open: true,
      title: t("workspace.gitGraph.pushSetUpstreamTitle"),
      description: branch
        ? t("workspace.gitGraph.pushSetUpstreamDescription", { branch })
        : t("workspace.gitGraph.pushSetUpstreamNoBranchDescription"),
      confirmLabel: t("workspace.gitGraph.pushSetUpstreamConfirm"),
      confirmTone: "primary",
      busyAgents,
      gitStderr,
      requestId,
      expandErrorByDefault: Boolean(gitStderr),
      showRemoteSelector: hasMultipleRemotes,
      selectedRemote: defaultRemoteName(preferredRemote),
      onConfirm: ({ selectedRemote }) => {
        const remote = hasMultipleRemotes ? selectedRemote || undefined : preferredRemote;
        return executeSync(
          "push",
          () => gitGraph.pushRemote({ setUpstream: true, ...(remote ? { remote } : {}) }),
          { remote },
        );
      },
    };
  }

  function openSyncErrorDialog(
    action: SyncActionKind,
    error: unknown,
    context: { remote?: string } = {},
  ): void {
    const actionLabel = actionDisplayName(action);
    if (error instanceof ApiClientError) {
      if (action === "pull" && error.code === "workspace_git_non_fast_forward") {
        actionDialog.value = {
          ...emptyActionDialog(),
          open: true,
          title: t("workspace.gitGraph.pullDivergedTitle"),
          description: t("workspace.gitGraph.pullDivergedDescription"),
          confirmLabel: t("workspace.gitGraph.pullMergeConfirm"),
          confirmTone: "primary",
          gitStderr: error.gitStderr ?? "",
          conflictedFiles: error.conflictedFiles ?? [],
          requestId: error.requestId ?? "",
          expandErrorByDefault: Boolean(error.gitStderr),
          onConfirm: () => executeSync("pull", () => gitGraph.pullRemote({ mode: "merge" })),
        };
        return;
      }
      if (action === "push" && error.code === "workspace_git_no_upstream") {
        openSetUpstreamDialog(
          activeBusyAgents.value,
          error.gitStderr ?? "",
          error.requestId ?? "",
          context.remote,
        );
        return;
      }
      if (action === "push" && error.code === "workspace_git_non_fast_forward") {
        actionDialog.value = {
          ...emptyActionDialog(),
          open: true,
          title: t("workspace.gitGraph.pushRejectedTitle"),
          description: t("workspace.gitGraph.pushRejectedDescription"),
          confirmLabel: t("workspace.gitGraph.pushForceWithLeaseConfirm"),
          confirmTone: "destructive",
          busyAgents: activeBusyAgents.value,
          gitStderr: error.gitStderr ?? "",
          conflictedFiles: error.conflictedFiles ?? [],
          requestId: error.requestId ?? "",
          expandErrorByDefault: true,
          onConfirm: () =>
            executeSync(
              "push",
              () =>
                gitGraph.pushRemote({
                  forceWithLease: true,
                  ...(context.remote ? { remote: context.remote } : {}),
                }),
              context,
            ),
        };
        return;
      }

      const description =
        error.code === "workspace_git_conflict"
          ? t("workspace.gitGraph.syncConflictDescription")
          : error.code === "workspace_git_detached_head"
            ? t("workspace.gitGraph.syncDetachedHeadDescription")
            : error.code === "workspace_git_dirty_worktree"
              ? t("workspace.gitGraph.syncDirtyWorktreeDescription")
              : error.code === "workspace_git_remote_required"
                ? t("workspace.gitGraph.syncRemoteRequiredDescription")
                : t("workspace.gitGraph.syncFallbackDescription");

      actionDialog.value = {
        ...emptyActionDialog(),
        open: true,
        title: t("workspace.gitGraph.syncFailedTitle", { action: actionLabel }),
        description,
        gitStderr: error.gitStderr ?? "",
        conflictedFiles: error.conflictedFiles ?? [],
        requestId: error.requestId ?? "",
        expandErrorByDefault: Boolean(error.gitStderr || error.conflictedFiles?.length),
      };
      return;
    }

    actionDialog.value = {
      ...emptyActionDialog(),
      open: true,
      title: t("workspace.gitGraph.syncFailedTitle", { action: actionLabel }),
      description: t("workspace.gitGraph.syncFallbackDescription"),
    };
  }

  async function refreshAfterRepoMutation(): Promise<void> {
    await Promise.all([
      gitGraph.refresh(),
      props.workspace.loadChanges(),
      props.workspace.loadRoots(true),
    ]);
  }

  async function onClickRefresh(): Promise<void> {
    lastConflictFiles.value = [];
    await refreshAfterRepoMutation();
  }

  function abortPendingMutation(): void {
    if (mutationAbortController) {
      mutationAbortController.abort();
      mutationAbortController = null;
    }
    mutatingOp.value = null;
  }

  function abortTagDetail(): void {
    if (tagDetailAbortController) {
      tagDetailAbortController.abort();
      tagDetailAbortController = null;
    }
    tagDetailRequestSeq += 1;
  }

  function closeBranchDialog(): void {
    branchDialog.value = emptyBranchDialog();
  }

  function closeStashDialog(): void {
    stashDialog.value = emptyStashDialog();
  }

  function closeTagDialog(): void {
    tagDialog.value = emptyTagDialog();
  }

  function closeResetDialog(): void {
    resetDialog.value = emptyResetDialog();
  }

  function closeTagDetailDialog(): void {
    abortTagDetail();
    tagDetailDialog.value = emptyTagDetailDialog();
  }

  function mutationDisplayName(action: MutationActionKind): string {
    switch (action) {
      case "checkout":
        return t("workspace.gitGraph.actionCheckout");
      case "create-branch":
        return t("workspace.gitGraph.actionCreateBranch");
      case "rename-branch":
        return t("workspace.gitGraph.actionRenameBranch");
      case "push-branch":
        return t("workspace.gitGraph.actionPushBranch");
      case "delete-branch":
        return t("workspace.gitGraph.actionDeleteBranch");
      case "delete-remote-branch":
        return t("workspace.gitGraph.actionDeleteRemoteBranch");
      case "merge":
        return t("workspace.gitGraph.actionMerge");
      case "rebase":
        return t("workspace.gitGraph.actionRebase");
      case "cherry-pick":
        return t("workspace.gitGraph.actionCherryPick");
      case "revert":
        return t("workspace.gitGraph.actionRevert");
      case "reset":
        return t("workspace.gitGraph.actionReset");
      case "abort":
        return t("workspace.gitGraph.actionAbort");
      case "continue":
        return t("workspace.gitGraph.actionContinue");
      case "stash-push":
        return t("workspace.gitGraph.actionStashPush");
      case "stash-apply":
        return t("workspace.gitGraph.actionStashApply");
      case "stash-pop":
        return t("workspace.gitGraph.actionStashPop");
      case "stash-drop":
        return t("workspace.gitGraph.actionStashDrop");
      case "stash-branch":
        return t("workspace.gitGraph.actionStashBranch");
      case "create-tag":
        return t("workspace.gitGraph.actionCreateTag");
      case "delete-tag":
        return t("workspace.gitGraph.actionDeleteTag");
      case "push-tag":
        return t("workspace.gitGraph.actionPushTag");
    }
  }

  function inProgressOpLabel(op: WorkspaceGitInProgressOp | null): string {
    switch (op) {
      case "merge":
        return t("workspace.gitGraph.conflictOpMerge");
      case "cherry-pick":
        return t("workspace.gitGraph.conflictOpCherryPick");
      case "rebase":
        return t("workspace.gitGraph.conflictOpRebase");
      case "revert":
        return t("workspace.gitGraph.conflictOpRevert");
      default:
        return t("workspace.gitGraph.conflictOpUnknown");
    }
  }

  function mutationErrorDescription(code: string | undefined): string {
    switch (code) {
      case "workspace_git_conflict":
        return t("workspace.gitGraph.syncConflictDescription");
      case "workspace_git_detached_head":
        return t("workspace.gitGraph.syncDetachedHeadDescription");
      case "workspace_git_dirty_worktree":
        return t("workspace.gitGraph.syncDirtyWorktreeDescription");
      case "workspace_git_branch_exists":
        return t("workspace.gitGraph.branchExistsDescription");
      case "workspace_git_branch_unmerged":
        return t("workspace.gitGraph.branchUnmergedDescription");
      case "workspace_git_branch_checked_out":
        return t("workspace.gitGraph.branchCheckedOutDescription");
      case "workspace_git_merge_commit_unsupported":
        return t("workspace.gitGraph.mergeCommitUnsupportedDescription");
      case "workspace_git_no_op_in_progress":
        return t("workspace.gitGraph.noOpInProgressDescription");
      case "workspace_git_stash_not_found":
        return t("workspace.gitGraph.stashNotFoundDescription");
      case "workspace_git_tag_exists":
        return t("workspace.gitGraph.tagExistsDescription");
      case "workspace_git_ref_not_found":
        return t("workspace.gitGraph.refNotFoundDescription");
      case "workspace_git_remote_required":
        return t("workspace.gitGraph.syncRemoteRequiredDescription");
      case "workspace_git_nothing_to_commit":
        return t("workspace.changes.nothingToCommit");
      case "workspace_git_non_fast_forward":
        return t("workspace.gitGraph.pushRejectedDescription");
      default:
        return t("workspace.gitGraph.syncFallbackDescription");
    }
  }

  function openMutationErrorDialog(action: MutationActionKind, error: unknown): void {
    const rawLabel = mutationDisplayName(action);
    const actionLabel = rawLabel ? rawLabel[0]!.toUpperCase() + rawLabel.slice(1) : rawLabel;
    if (error instanceof ApiClientError) {
      actionDialog.value = {
        ...emptyActionDialog(),
        open: true,
        title: t("workspace.gitGraph.syncFailedTitle", { action: actionLabel }),
        description: mutationErrorDescription(error.code),
        gitStderr: error.gitStderr ?? "",
        conflictedFiles: error.conflictedFiles ?? [],
        requestId: error.requestId ?? "",
        expandErrorByDefault: Boolean(error.gitStderr || error.conflictedFiles?.length),
      };
      return;
    }
    actionDialog.value = {
      ...emptyActionDialog(),
      open: true,
      title: t("workspace.gitGraph.syncFailedTitle", { action: actionLabel }),
      description: t("workspace.gitGraph.syncFallbackDescription"),
    };
  }

  async function executeMutation(
    action: MutationActionKind,
    run: (context: {
      roomId: string;
      rootId: string;
      signal: AbortSignal;
    }) => Promise<WorkspaceGitWriteResult>,
    options: {
      showErrorInBranchDialog?: boolean;
      showErrorInStashDialog?: boolean;
      showErrorInTagDialog?: boolean;
      showErrorInResetDialog?: boolean;
      onError?: (error: unknown) => boolean;
    } = {},
  ): Promise<boolean> {
    const originRoomId = gitGraph.roomId.value;
    const originRootId = gitGraph.selectedRootId.value;
    if (!originRoomId || !originRootId || isActionBusy.value) {
      return false;
    }
    abortPendingMutation();
    const controller = new AbortController();
    mutationAbortController = controller;
    mutatingOp.value = action;
    try {
      const result = await run({
        roomId: originRoomId,
        rootId: originRootId,
        signal: controller.signal,
      });
      if (
        controller.signal.aborted ||
        gitGraph.roomId.value !== originRoomId ||
        gitGraph.selectedRootId.value !== originRootId
      ) {
        return false;
      }
      gitGraph.applyWriteResultStatus(result);
      lastConflictFiles.value = [...result.conflictedFiles];
      if (action === "stash-drop" || action === "stash-pop" || action === "stash-branch") {
        void gitGraph.selectStash(null);
      }
      showSyncFeedback(
        result.summary ||
          t("workspace.gitGraph.syncSuccessFallback", { action: mutationDisplayName(action) }),
      );
      await refreshAfterRepoMutation();
      return true;
    } catch (error) {
      if (
        controller.signal.aborted ||
        isWorkspaceRequestCanceledError(error) ||
        gitGraph.roomId.value !== originRoomId ||
        gitGraph.selectedRootId.value !== originRootId
      ) {
        return false;
      }
      if (error instanceof ApiClientError && error.code === "workspace_git_conflict") {
        lastConflictFiles.value = [...(error.conflictedFiles ?? [])];
        await refreshAfterRepoMutation();
      }
      const errMsg =
        error instanceof ApiClientError
          ? mutationErrorDescription(error.code)
          : t("workspace.gitGraph.syncFallbackDescription");
      const errStderr = error instanceof ApiClientError ? (error.gitStderr ?? "") : "";
      const errRequestId = error instanceof ApiClientError ? (error.requestId ?? "") : "";
      if (options.showErrorInBranchDialog && branchDialog.value.open) {
        branchDialog.value = {
          ...branchDialog.value,
          serverError: errMsg,
          serverErrorStderr: errStderr,
          serverErrorRequestId: errRequestId,
        };
        return false;
      }
      if (options.showErrorInStashDialog && stashDialog.value.open) {
        stashDialog.value = {
          ...stashDialog.value,
          serverError: errMsg,
          serverErrorStderr: errStderr,
          serverErrorRequestId: errRequestId,
        };
        return false;
      }
      if (options.showErrorInTagDialog && tagDialog.value.open) {
        tagDialog.value = {
          ...tagDialog.value,
          serverError: errMsg,
          serverErrorStderr: errStderr,
          serverErrorRequestId: errRequestId,
        };
        return false;
      }
      if (options.showErrorInResetDialog && resetDialog.value.open) {
        resetDialog.value = {
          ...resetDialog.value,
          serverError: errMsg,
          serverErrorStderr: errStderr,
          serverErrorRequestId: errRequestId,
        };
        return false;
      }
      if (options.onError?.(error)) {
        return false;
      }
      openMutationErrorDialog(action, error);
      return false;
    } finally {
      if (mutationAbortController === controller) {
        mutationAbortController = null;
        if (mutatingOp.value === action) {
          mutatingOp.value = null;
        }
      }
    }
  }

  function onTableContextMenuCapture(event: MouseEvent): void {
    const rawTarget = event.target;
    const el = rawTarget instanceof Element ? rawTarget : null;

    const stashRowEl = el?.closest<HTMLElement>("[data-stash-index]");
    if (stashRowEl) {
      const rawIndex = Number(stashRowEl.dataset.stashIndex);
      const stash = Number.isInteger(rawIndex)
        ? (gitGraph.stashes.value.find((item) => item.index === rawIndex) ?? null)
        : null;
      if (stash) {
        contextTarget.value = { kind: "stash", stash };
        return;
      }
    }

    const rowEl = el?.closest<HTMLElement>("[data-commit-sha]");
    if (!rowEl) {
      contextTarget.value = null;
      if (!shouldAllowNativeContextMenu(event)) {
        event.preventDefault?.();
      }
      event.stopPropagation();
      return;
    }
    const sha = rowEl.dataset.commitSha;
    if (sha === GIT_GRAPH_UNCOMMITTED_SHA && showUncommittedRow.value) {
      contextTarget.value = { kind: "uncommitted" };
      return;
    }
    const commit = gitGraph.commits.value.find((item) => item.sha === sha);
    if (!commit) {
      contextTarget.value = null;
      if (!shouldAllowNativeContextMenu(event)) {
        event.preventDefault?.();
      }
      event.stopPropagation();
      return;
    }
    const badgeEl = el?.closest<HTMLElement>("[data-ref-full-name]");
    const refFullName = badgeEl?.dataset.refFullName;
    const refItem = refFullName
      ? (commit.refs.find((item) => item.fullName === refFullName) ?? null)
      : null;
    contextTarget.value = { kind: "commit", commit, refItem };
  }

  function confirmIfBusyForMutation(action: MutationActionKind, run: () => Promise<void>): void {
    const busyAgents = activeBusyAgents.value;
    if (busyAgents.length > 0) {
      actionDialog.value = {
        ...emptyActionDialog(),
        open: true,
        title: t("workspace.gitGraph.busyAgentsTitle"),
        description: t("workspace.gitGraph.busyAgentsDescription", {
          action: mutationDisplayName(action),
        }),
        confirmLabel: t("workspace.gitGraph.syncConfirm"),
        confirmTone: "primary",
        busyAgents,
        onConfirm: async () => {
          await run();
        },
      };
      return;
    }
    void run();
  }

  function onContextCheckout(refName: string): void {
    if (isActionBusy.value || !refName.trim()) {
      return;
    }
    confirmIfBusyForMutation("checkout", async () => {
      await executeMutation("checkout", ({ roomId, rootId, signal }) =>
        postWorkspaceGitCheckout(roomId, { rootId, ref: refName, signal }),
      );
    });
  }

  function onContextCheckoutDetached(commit: WorkspaceGitCommit): void {
    if (isActionBusy.value) {
      return;
    }
    actionDialog.value = {
      ...emptyActionDialog(),
      open: true,
      title: t("workspace.gitGraph.checkoutDetachedConfirmTitle"),
      description: t("workspace.gitGraph.checkoutDetachedConfirmDescription", {
        sha: commit.shortSha || commit.sha.slice(0, 8),
        subject: commit.subject || t("workspace.gitGraph.noSubject"),
      }),
      confirmLabel: t("workspace.gitGraph.checkoutDetachedConfirmAction"),
      confirmTone: "primary",
      busyAgents: activeBusyAgents.value,
      onConfirm: async () => {
        await executeMutation("checkout", ({ roomId, rootId, signal }) =>
          postWorkspaceGitCheckout(roomId, { rootId, ref: commit.sha, detach: true, signal }),
        );
      },
    };
  }

  function onContextOpenCreateBranch(commit: WorkspaceGitCommit): void {
    if (isActionBusy.value) {
      return;
    }
    branchDialog.value = {
      ...emptyBranchDialog(),
      open: true,
      mode: "create",
      startPoint: commit.sha,
      startPointLabel: commit.shortSha || commit.sha.slice(0, 8),
    };
  }

  function onContextOpenRenameBranch(branchName: string): void {
    if (isActionBusy.value || !branchName.trim()) {
      return;
    }
    branchDialog.value = {
      ...emptyBranchDialog(),
      open: true,
      mode: "rename",
      startPoint: branchName,
      startPointLabel: branchName,
      initialName: branchName,
    };
  }

  function onContextOpenStashBranch(stash: WorkspaceGitStash): void {
    if (isActionBusy.value) {
      return;
    }
    branchDialog.value = {
      ...emptyBranchDialog(),
      open: true,
      mode: "stash-branch",
      startPoint: stash.selector,
      startPointLabel: stash.selector,
      stashIndex: stash.index,
    };
  }

  async function onSubmitBranchDialog(payload: { name: string; checkout: boolean }): Promise<void> {
    const state = branchDialog.value;
    branchDialog.value = {
      ...state,
      serverError: "",
      serverErrorStderr: "",
      serverErrorRequestId: "",
    };

    if (state.mode === "rename") {
      const ok = await executeMutation(
        "rename-branch",
        ({ roomId, rootId, signal }) =>
          postWorkspaceGitRenameBranch(roomId, {
            rootId,
            oldName: state.initialName,
            newName: payload.name,
            signal,
          }),
        { showErrorInBranchDialog: true },
      );
      if (ok) {
        closeBranchDialog();
      }
      return;
    }

    if (state.mode === "stash-branch" && state.stashIndex !== null) {
      const stashIndex = state.stashIndex;
      const ok = await executeMutation(
        "stash-branch",
        ({ roomId, rootId, signal }) =>
          postWorkspaceGitStashBranch(roomId, {
            rootId,
            index: stashIndex,
            name: payload.name,
            signal,
          }),
        { showErrorInBranchDialog: true },
      );
      if (ok) {
        closeBranchDialog();
      }
      return;
    }

    const ok = await executeMutation(
      "create-branch",
      ({ roomId, rootId, signal }) =>
        postWorkspaceGitCreateBranch(roomId, {
          rootId,
          name: payload.name,
          startPoint: state.startPoint || undefined,
          checkout: payload.checkout,
          signal,
        }),
      { showErrorInBranchDialog: true },
    );
    if (ok) {
      closeBranchDialog();
    }
  }

  const onSubmitCreateBranch = onSubmitBranchDialog;

  function openForceDeleteBranchDialog(
    branchName: string,
    overrides: { description?: string; gitStderr?: string; requestId?: string } = {},
  ): void {
    actionDialog.value = {
      ...emptyActionDialog(),
      open: true,
      title: t("workspace.gitGraph.forceDeleteBranchConfirmTitle"),
      description:
        overrides.description ??
        t("workspace.gitGraph.forceDeleteBranchConfirmDescription", { branch: branchName }),
      confirmLabel: t("workspace.gitGraph.forceDeleteBranchConfirmAction"),
      confirmTone: "destructive",
      busyAgents: activeBusyAgents.value,
      gitStderr: overrides.gitStderr ?? "",
      requestId: overrides.requestId ?? "",
      expandErrorByDefault: Boolean(overrides.gitStderr),
      onConfirm: async () => {
        await executeMutation("delete-branch", ({ roomId, rootId, signal }) =>
          postWorkspaceGitDeleteBranch(roomId, {
            rootId,
            name: branchName,
            force: true,
            signal,
          }),
        );
      },
    };
  }

  function onContextDeleteBranch(branchName: string): void {
    if (isActionBusy.value || !branchName.trim()) {
      return;
    }
    actionDialog.value = {
      ...emptyActionDialog(),
      open: true,
      title: t("workspace.gitGraph.deleteBranchConfirmTitle"),
      description: t("workspace.gitGraph.deleteBranchConfirmDescription", {
        branch: branchName,
      }),
      confirmLabel: t("workspace.gitGraph.deleteBranchConfirmAction"),
      confirmTone: "destructive",
      busyAgents: activeBusyAgents.value,
      onConfirm: async () => {
        await executeMutation(
          "delete-branch",
          ({ roomId, rootId, signal }) =>
            postWorkspaceGitDeleteBranch(roomId, { rootId, name: branchName, signal }),
          {
            onError: (error) => {
              if (
                error instanceof ApiClientError &&
                error.code === "workspace_git_branch_unmerged"
              ) {
                openForceDeleteBranchDialog(branchName, {
                  description: t("workspace.gitGraph.branchUnmergedDescription"),
                  gitStderr: error.gitStderr ?? "",
                  requestId: error.requestId ?? "",
                });
                return true;
              }
              return false;
            },
          },
        );
      },
    };
  }

  function onContextForceDeleteBranch(branchName: string): void {
    if (isActionBusy.value || !branchName.trim()) {
      return;
    }
    openForceDeleteBranchDialog(branchName);
  }

  function onContextPushBranch(branchName: string): void {
    if (isActionBusy.value || !branchName.trim() || gitGraph.remotes.value.length === 0) {
      return;
    }
    const localRef = gitGraph.localBranches.value.find((item) => item.name === branchName);
    const hasUpstream = Boolean(localRef?.upstream);
    const upstreamRemote = localRef?.upstream
      ? gitGraph.remotes.value.find((item) => localRef.upstream?.startsWith(`${item.name}/`))?.name
      : undefined;
    const hasMultipleRemotes = gitGraph.remotes.value.length > 1;
    actionDialog.value = {
      ...emptyActionDialog(),
      open: true,
      title: t("workspace.gitGraph.pushBranchConfirmTitle"),
      description: t("workspace.gitGraph.pushBranchConfirmDescription", { branch: branchName }),
      confirmLabel: t("workspace.gitGraph.pushBranchConfirmAction"),
      confirmTone: "primary",
      busyAgents: activeBusyAgents.value,
      checkboxLabel: t("workspace.gitGraph.pushBranchSetUpstreamOption"),
      checkboxChecked: !hasUpstream,
      showRemoteSelector: hasMultipleRemotes,
      selectedRemote: defaultRemoteName(upstreamRemote),
      onConfirm: async ({ checkboxChecked, selectedRemote }) => {
        const remote = hasMultipleRemotes ? selectedRemote || undefined : undefined;
        await executeMutation(
          "push-branch",
          ({ roomId, rootId, signal }) =>
            postWorkspaceGitPushBranch(roomId, {
              rootId,
              name: branchName,
              ...(remote ? { remote } : {}),
              setUpstream: checkboxChecked,
              signal,
            }),
          {
            onError: (error) => {
              if (
                error instanceof ApiClientError &&
                error.code === "workspace_git_non_fast_forward"
              ) {
                actionDialog.value = {
                  ...emptyActionDialog(),
                  open: true,
                  title: t("workspace.gitGraph.pushRejectedTitle"),
                  description: t("workspace.gitGraph.pushRejectedDescription"),
                  confirmLabel: t("workspace.gitGraph.pushForceWithLeaseConfirm"),
                  confirmTone: "destructive",
                  busyAgents: activeBusyAgents.value,
                  gitStderr: error.gitStderr ?? "",
                  requestId: error.requestId ?? "",
                  expandErrorByDefault: true,
                  onConfirm: async () => {
                    await executeMutation("push-branch", ({ roomId, rootId, signal }) =>
                      postWorkspaceGitPushBranch(roomId, {
                        rootId,
                        name: branchName,
                        ...(remote ? { remote } : {}),
                        setUpstream: checkboxChecked,
                        forceWithLease: true,
                        signal,
                      }),
                    );
                  },
                };
                return true;
              }
              return false;
            },
          },
        );
      },
    };
  }

  function onContextDeleteRemoteBranch(refItem: WorkspaceGitCommitRef): void {
    if (isActionBusy.value) {
      return;
    }
    const parsed = parseRemoteBranchRef(refItem);
    if (!parsed) {
      return;
    }
    actionDialog.value = {
      ...emptyActionDialog(),
      open: true,
      title: t("workspace.gitGraph.deleteRemoteBranchConfirmTitle"),
      description: t("workspace.gitGraph.deleteRemoteBranchConfirmDescription", {
        remote: parsed.remote,
        branch: parsed.branch,
      }),
      confirmLabel: t("workspace.gitGraph.deleteRemoteBranchConfirmAction"),
      confirmTone: "destructive",
      busyAgents: activeBusyAgents.value,
      onConfirm: async () => {
        await executeMutation("delete-remote-branch", ({ roomId, rootId, signal }) =>
          postWorkspaceGitDeleteRemoteBranch(roomId, {
            rootId,
            remote: parsed.remote,
            branch: parsed.branch,
            signal,
          }),
        );
      },
    };
  }

  function onContextMerge(refName: string): void {
    const targetBranch = gitGraph.headBranch.value;
    if (isActionBusy.value || !refName.trim() || !targetBranch || gitGraph.isDetached.value) {
      return;
    }
    actionDialog.value = {
      ...emptyActionDialog(),
      open: true,
      title: t("workspace.gitGraph.mergeConfirmTitle"),
      description: t("workspace.gitGraph.mergeConfirmDescription", {
        ref: refName,
        target: targetBranch,
      }),
      confirmLabel: t("workspace.gitGraph.mergeConfirmAction"),
      confirmTone: "primary",
      busyAgents: activeBusyAgents.value,
      onConfirm: async () => {
        await executeMutation("merge", ({ roomId, rootId, signal }) =>
          postWorkspaceGitMerge(roomId, { rootId, ref: refName, signal }),
        );
      },
    };
  }

  function onContextMergeCommit(commit: WorkspaceGitCommit): void {
    const targetBranch = gitGraph.headBranch.value;
    if (isActionBusy.value || !targetBranch || gitGraph.isDetached.value) {
      return;
    }
    actionDialog.value = {
      ...emptyActionDialog(),
      open: true,
      title: t("workspace.gitGraph.mergeCommitConfirmTitle"),
      description: t("workspace.gitGraph.mergeCommitConfirmDescription", {
        sha: commit.shortSha || commit.sha.slice(0, 8),
        subject: commit.subject || t("workspace.gitGraph.noSubject"),
        target: targetBranch,
      }),
      confirmLabel: t("workspace.gitGraph.mergeConfirmAction"),
      confirmTone: "primary",
      busyAgents: activeBusyAgents.value,
      onConfirm: async () => {
        await executeMutation("merge", ({ roomId, rootId, signal }) =>
          postWorkspaceGitMerge(roomId, { rootId, ref: commit.sha, signal }),
        );
      },
    };
  }

  function onContextRebase(targetRef: string): void {
    const currentBranch = gitGraph.headBranch.value;
    if (isActionBusy.value || !targetRef.trim() || !currentBranch || gitGraph.isDetached.value) {
      return;
    }
    actionDialog.value = {
      ...emptyActionDialog(),
      open: true,
      title: t("workspace.gitGraph.rebaseConfirmTitle"),
      description: t("workspace.gitGraph.rebaseConfirmDescription", {
        current: currentBranch,
        target: targetRef,
      }),
      confirmLabel: t("workspace.gitGraph.rebaseConfirmAction"),
      confirmTone: "primary",
      busyAgents: activeBusyAgents.value,
      onConfirm: async () => {
        await executeMutation("rebase", ({ roomId, rootId, signal }) =>
          postWorkspaceGitRebase(roomId, { rootId, ref: targetRef, signal }),
        );
      },
    };
  }

  function onContextCherryPick(commit: WorkspaceGitCommit): void {
    if (isActionBusy.value || commit.parents.length > 1) {
      return;
    }
    actionDialog.value = {
      ...emptyActionDialog(),
      open: true,
      title: t("workspace.gitGraph.cherryPickConfirmTitle"),
      description: t("workspace.gitGraph.cherryPickConfirmDescription", {
        sha: commit.shortSha || commit.sha.slice(0, 8),
        subject: commit.subject || t("workspace.gitGraph.noSubject"),
      }),
      confirmLabel: t("workspace.gitGraph.cherryPickConfirmAction"),
      confirmTone: "primary",
      busyAgents: activeBusyAgents.value,
      onConfirm: async () => {
        await executeMutation("cherry-pick", ({ roomId, rootId, signal }) =>
          postWorkspaceGitCherryPick(roomId, { rootId, sha: commit.sha, signal }),
        );
      },
    };
  }

  function onContextRevertCommit(commit: WorkspaceGitCommit): void {
    if (isActionBusy.value || commit.parents.length > 1) {
      return;
    }
    actionDialog.value = {
      ...emptyActionDialog(),
      open: true,
      title: t("workspace.gitGraph.revertConfirmTitle"),
      description: t("workspace.gitGraph.revertConfirmDescription", {
        sha: commit.shortSha || commit.sha.slice(0, 8),
        subject: commit.subject || t("workspace.gitGraph.noSubject"),
      }),
      confirmLabel: t("workspace.gitGraph.revertConfirmAction"),
      confirmTone: "primary",
      busyAgents: activeBusyAgents.value,
      onConfirm: async () => {
        await executeMutation("revert", ({ roomId, rootId, signal }) =>
          postWorkspaceGitRevert(roomId, { rootId, sha: commit.sha, signal }),
        );
      },
    };
  }

  function onContextOpenReset(commit: WorkspaceGitCommit): void {
    if (isActionBusy.value) {
      return;
    }
    resetDialog.value = {
      ...emptyResetDialog(),
      open: true,
      targetSha: commit.sha,
      targetShortSha: commit.shortSha || commit.sha.slice(0, 8),
      targetSubject: commit.subject || t("workspace.gitGraph.noSubject"),
    };
  }

  async function onSubmitReset(payload: { mode: WorkspaceGitResetMode }): Promise<void> {
    const targetSha = resetDialog.value.targetSha;
    if (!targetSha) {
      return;
    }
    resetDialog.value = {
      ...resetDialog.value,
      serverError: "",
      serverErrorStderr: "",
      serverErrorRequestId: "",
    };
    const ok = await executeMutation(
      "reset",
      ({ roomId, rootId, signal }) =>
        postWorkspaceGitReset(roomId, { rootId, sha: targetSha, mode: payload.mode, signal }),
      { showErrorInResetDialog: true },
    );
    if (ok) {
      closeResetDialog();
    }
  }

  function onContextOpenStashPush(): void {
    if (isActionBusy.value) {
      return;
    }
    stashDialog.value = {
      ...emptyStashDialog(),
      open: true,
    };
  }

  async function onSubmitStashPush(payload: {
    message: string;
    includeUntracked: boolean;
  }): Promise<void> {
    stashDialog.value = {
      ...stashDialog.value,
      serverError: "",
      serverErrorStderr: "",
      serverErrorRequestId: "",
    };
    const ok = await executeMutation(
      "stash-push",
      ({ roomId, rootId, signal }) =>
        postWorkspaceGitStashPush(roomId, {
          rootId,
          ...(payload.message ? { message: payload.message } : {}),
          includeUntracked: payload.includeUntracked,
          signal,
        }),
      { showErrorInStashDialog: true },
    );
    if (ok) {
      closeStashDialog();
    }
  }

  function onContextStashApply(stash: WorkspaceGitStash): void {
    if (isActionBusy.value) {
      return;
    }
    confirmIfBusyForMutation("stash-apply", async () => {
      await executeMutation("stash-apply", ({ roomId, rootId, signal }) =>
        postWorkspaceGitStashApply(roomId, { rootId, index: stash.index, signal }),
      );
    });
  }

  function onContextStashPop(stash: WorkspaceGitStash): void {
    if (isActionBusy.value) {
      return;
    }
    confirmIfBusyForMutation("stash-pop", async () => {
      await executeMutation("stash-pop", ({ roomId, rootId, signal }) =>
        postWorkspaceGitStashPop(roomId, { rootId, index: stash.index, signal }),
      );
    });
  }

  function onContextStashDrop(stash: WorkspaceGitStash): void {
    if (isActionBusy.value) {
      return;
    }
    actionDialog.value = {
      ...emptyActionDialog(),
      open: true,
      title: t("workspace.gitGraph.stashDropConfirmTitle"),
      description: t("workspace.gitGraph.stashDropConfirmDescription", {
        selector: stash.selector,
        message: stash.message || t("workspace.gitGraph.stashDefaultMessage"),
      }),
      confirmLabel: t("workspace.gitGraph.stashDropConfirmAction"),
      confirmTone: "destructive",
      busyAgents: activeBusyAgents.value,
      onConfirm: async () => {
        await executeMutation("stash-drop", ({ roomId, rootId, signal }) =>
          postWorkspaceGitStashDrop(roomId, { rootId, index: stash.index, signal }),
        );
      },
    };
  }

  function onContextOpenAddTag(commit: WorkspaceGitCommit): void {
    if (isActionBusy.value) {
      return;
    }
    tagDialog.value = {
      ...emptyTagDialog(),
      open: true,
      targetSha: commit.sha,
      targetShortSha: commit.shortSha || commit.sha.slice(0, 8),
    };
  }

  async function onSubmitCreateTag(payload: {
    name: string;
    annotated: boolean;
    message: string;
    push: boolean;
    remote?: string;
  }): Promise<void> {
    const targetSha = tagDialog.value.targetSha;
    tagDialog.value = {
      ...tagDialog.value,
      serverError: "",
      serverErrorStderr: "",
      serverErrorRequestId: "",
    };
    const ok = await executeMutation(
      "create-tag",
      ({ roomId, rootId, signal }) =>
        postWorkspaceGitCreateTag(roomId, {
          rootId,
          name: payload.name,
          ...(targetSha ? { targetSha } : {}),
          annotated: payload.annotated,
          ...(payload.annotated ? { message: payload.message } : {}),
          push: payload.push,
          ...(payload.remote ? { remote: payload.remote } : {}),
          signal,
        }),
      { showErrorInTagDialog: true },
    );
    if (ok) {
      closeTagDialog();
    }
  }

  async function loadTagDetail(tagName: string): Promise<void> {
    const roomId = gitGraph.roomId.value;
    const rootId = gitGraph.selectedRootId.value;
    if (!roomId || !rootId || !tagName.trim()) {
      return;
    }
    abortTagDetail();
    const controller = new AbortController();
    tagDetailAbortController = controller;
    const seq = ++tagDetailRequestSeq;
    tagDetailDialog.value = {
      open: true,
      tagName,
      loading: true,
      error: null,
      detail: null,
    };
    try {
      const detail = await fetchWorkspaceGitTagDetail(roomId, {
        rootId,
        name: tagName,
        signal: controller.signal,
      });
      if (
        seq !== tagDetailRequestSeq ||
        controller.signal.aborted ||
        gitGraph.roomId.value !== roomId ||
        gitGraph.selectedRootId.value !== rootId
      ) {
        return;
      }
      tagDetailDialog.value = {
        ...tagDetailDialog.value,
        loading: false,
        detail,
      };
    } catch (error) {
      if (
        seq !== tagDetailRequestSeq ||
        controller.signal.aborted ||
        isWorkspaceRequestCanceledError(error)
      ) {
        return;
      }
      tagDetailDialog.value = {
        ...tagDetailDialog.value,
        loading: false,
        error,
      };
    } finally {
      if (tagDetailAbortController === controller) {
        tagDetailAbortController = null;
      }
    }
  }

  function onContextViewTagDetails(tagName: string): void {
    void loadTagDetail(tagName);
  }

  function onContextPushTag(tagName: string): void {
    if (isActionBusy.value || !tagName.trim() || gitGraph.remotes.value.length === 0) {
      return;
    }
    const hasMultipleRemotes = gitGraph.remotes.value.length > 1;
    if (hasMultipleRemotes) {
      actionDialog.value = {
        ...emptyActionDialog(),
        open: true,
        title: t("workspace.gitGraph.tagPushConfirmTitle"),
        description: t("workspace.gitGraph.tagPushConfirmDescription", { tag: tagName }),
        confirmLabel: t("workspace.gitGraph.tagPushConfirmAction"),
        confirmTone: "primary",
        busyAgents: activeBusyAgents.value,
        showRemoteSelector: true,
        selectedRemote: defaultRemoteName(),
        onConfirm: async ({ selectedRemote }) => {
          await executeMutation("push-tag", ({ roomId, rootId, signal }) =>
            postWorkspaceGitPushTag(roomId, {
              rootId,
              name: tagName,
              ...(selectedRemote ? { remote: selectedRemote } : {}),
              signal,
            }),
          );
        },
      };
      return;
    }
    confirmIfBusyForMutation("push-tag", async () => {
      await executeMutation("push-tag", ({ roomId, rootId, signal }) =>
        postWorkspaceGitPushTag(roomId, { rootId, name: tagName, signal }),
      );
    });
  }

  function onContextDeleteTag(tagName: string): void {
    if (isActionBusy.value || !tagName.trim()) {
      return;
    }
    const hasRemotes = gitGraph.remotes.value.length > 0;
    const hasMultipleRemotes = gitGraph.remotes.value.length > 1;
    actionDialog.value = {
      ...emptyActionDialog(),
      open: true,
      title: t("workspace.gitGraph.tagDeleteConfirmTitle"),
      description: t("workspace.gitGraph.tagDeleteConfirmDescription", { tag: tagName }),
      confirmLabel: t("workspace.gitGraph.tagDeleteConfirmAction"),
      confirmTone: "destructive",
      busyAgents: activeBusyAgents.value,
      checkboxLabel: hasRemotes ? t("workspace.gitGraph.tagDeleteAlsoRemote") : "",
      checkboxChecked: false,
      showRemoteSelector: hasMultipleRemotes,
      remoteOnlyWhenChecked: true,
      selectedRemote: defaultRemoteName(),
      onConfirm: async ({ checkboxChecked, selectedRemote }) => {
        const deleteRemote = hasRemotes && checkboxChecked;
        const remote = deleteRemote && hasMultipleRemotes ? selectedRemote || undefined : undefined;
        await executeMutation("delete-tag", ({ roomId, rootId, signal }) =>
          postWorkspaceGitDeleteTag(roomId, {
            rootId,
            name: tagName,
            ...(deleteRemote ? { deleteRemote: true } : {}),
            ...(remote ? { remote } : {}),
            signal,
          }),
        );
      },
    };
  }

  function onClickContinue(): void {
    if (
      isActionBusy.value ||
      gitGraph.inProgressOp.value === null ||
      effectiveConflictedFiles.value.length > 0
    ) {
      return;
    }
    confirmIfBusyForMutation("continue", async () => {
      await executeMutation("continue", ({ roomId, rootId, signal }) =>
        postWorkspaceGitContinue(roomId, { rootId, signal }),
      );
    });
  }

  function onClickAbort(): void {
    if (isActionBusy.value || gitGraph.inProgressOp.value === null) {
      return;
    }
    actionDialog.value = {
      ...emptyActionDialog(),
      open: true,
      title: t("workspace.gitGraph.abortConfirmTitle"),
      description: t("workspace.gitGraph.abortConfirmDescription", {
        op: inProgressOpLabel(gitGraph.inProgressOp.value),
      }),
      confirmLabel: t("workspace.gitGraph.abortConfirmAction"),
      confirmTone: "destructive",
      busyAgents: activeBusyAgents.value,
      onConfirm: async () => {
        await executeMutation("abort", ({ roomId, rootId, signal }) =>
          postWorkspaceGitAbort(roomId, { rootId, signal }),
        );
      },
    };
  }

  function onOpenConflictFile(path: string): void {
    const rootId = gitGraph.selectedRootId.value;
    if (!rootId || !path) {
      return;
    }
    props.workspace.openDiff(rootId, path);
  }

  function onOpenConflictExternal(): void {
    const rootId = gitGraph.selectedRootId.value;
    if (!rootId) {
      return;
    }
    emit("open-external", {
      rootId,
      channelId: gitGraph.selectedRoot.value?.channelId ?? null,
      path: "",
    });
  }

  async function executeSync(
    action: SyncActionKind,
    run: () => Promise<WorkspaceGitWriteResult>,
    context: { remote?: string } = {},
  ): Promise<void> {
    const originRoomId = gitGraph.roomId.value;
    const originRootId = gitGraph.selectedRootId.value;
    if (!originRoomId || !originRootId) {
      return;
    }
    try {
      const result = await run();
      if (
        gitGraph.roomId.value !== originRoomId ||
        gitGraph.selectedRootId.value !== originRootId
      ) {
        return;
      }
      lastConflictFiles.value = [...result.conflictedFiles];
      showSyncFeedback(
        result.summary ||
          t("workspace.gitGraph.syncSuccessFallback", { action: actionDisplayName(action) }),
      );
      await refreshAfterRepoMutation();
    } catch (error) {
      if (
        isWorkspaceRequestCanceledError(error) ||
        gitGraph.roomId.value !== originRoomId ||
        gitGraph.selectedRootId.value !== originRootId
      ) {
        return;
      }
      if (error instanceof ApiClientError && error.code === "workspace_git_conflict") {
        lastConflictFiles.value = [...(error.conflictedFiles ?? [])];
        await refreshAfterRepoMutation();
      }
      openSyncErrorDialog(action, error, context);
    }
  }

  function confirmIfBusyThenRun(action: SyncActionKind, run: () => Promise<void>): void {
    const busyAgents = activeBusyAgents.value;
    if (busyAgents.length > 0) {
      actionDialog.value = {
        ...emptyActionDialog(),
        open: true,
        title: t("workspace.gitGraph.busyAgentsTitle"),
        description: t("workspace.gitGraph.busyAgentsDescription", {
          action: actionDisplayName(action),
        }),
        confirmLabel: t("workspace.gitGraph.syncConfirm"),
        confirmTone: "primary",
        busyAgents,
        onConfirm: run,
      };
      return;
    }
    void run();
  }

  function onClickFetch(): void {
    if (isSyncDisabled.value) {
      return;
    }
    if (gitGraph.remotes.value.length > 1) {
      actionDialog.value = {
        ...emptyActionDialog(),
        open: true,
        title: t("workspace.gitGraph.fetchConfirmTitle"),
        description: t("workspace.gitGraph.fetchConfirmDescription"),
        confirmLabel: t("workspace.gitGraph.fetch"),
        confirmTone: "primary",
        busyAgents: activeBusyAgents.value,
        showRemoteSelector: true,
        selectedRemote: defaultRemoteName(),
        onConfirm: ({ selectedRemote }) =>
          executeSync(
            "fetch",
            () =>
              gitGraph.fetchRemote({
                prune: true,
                ...(selectedRemote ? { remote: selectedRemote } : {}),
              }),
            { remote: selectedRemote || undefined },
          ),
      };
      return;
    }
    confirmIfBusyThenRun("fetch", () =>
      executeSync("fetch", () => gitGraph.fetchRemote({ prune: true })),
    );
  }

  function onClickPull(): void {
    if (isSyncDisabled.value) {
      return;
    }
    confirmIfBusyThenRun("pull", () =>
      executeSync("pull", () => gitGraph.pullRemote({ mode: "ff-only" })),
    );
  }

  function onClickPush(): void {
    if (isSyncDisabled.value) {
      return;
    }
    if (
      gitGraph.upstream.value === null &&
      !gitGraph.isDetached.value &&
      gitGraph.headBranch.value
    ) {
      openSetUpstreamDialog(activeBusyAgents.value);
      return;
    }
    if (gitGraph.remotes.value.length > 1) {
      actionDialog.value = {
        ...emptyActionDialog(),
        open: true,
        title: t("workspace.gitGraph.pushConfirmTitle"),
        description: t("workspace.gitGraph.pushConfirmDescription"),
        confirmLabel: t("workspace.gitGraph.push"),
        confirmTone: "primary",
        busyAgents: activeBusyAgents.value,
        showRemoteSelector: true,
        selectedRemote: defaultRemoteName(),
        onConfirm: ({ selectedRemote }) =>
          executeSync(
            "push",
            () =>
              gitGraph.pushRemote({
                ...(selectedRemote ? { remote: selectedRemote } : {}),
              }),
            { remote: selectedRemote || undefined },
          ),
      };
      return;
    }
    confirmIfBusyThenRun("push", () => executeSync("push", () => gitGraph.pushRemote()));
  }

  watch(
    () => [gitGraph.roomId.value, gitGraph.selectedRootId.value] as const,
    () => {
      abortPendingMutation();
      closeActionDialog();
      closeBranchDialog();
      closeStashDialog();
      closeTagDialog();
      closeResetDialog();
      closeTagDetailDialog();
      contextTarget.value = null;
      lastConflictFiles.value = [];
      syncFeedback.value = null;
      pathDraft.value = gitGraph.activePathFilter.value;
      if (syncFeedbackTimer !== null) {
        clearTimeout(syncFeedbackTimer);
        syncFeedbackTimer = null;
      }
    },
  );

  watch(
    () => [gitGraph.selectedRootId.value, gitGraph.selectedCommitSha.value] as const,
    ([, nextSha], [prevRoot]) => {
      if (!nextSha || prevRoot !== gitGraph.selectedRootId.value) {
        parentOutOfViewHint.value = false;
      }
    },
  );

  watch(
    () => gitGraph.activePathFilter.value,
    (next) => {
      if (pathDraft.value !== next) {
        pathDraft.value = next;
      }
    },
  );

  watch(
    () => props.workspace.gitGraphRevision.value,
    () => {
      lastConflictFiles.value = [];
      if (gitGraph.selectedRootId.value && gitGraph.isSelectedRootGitRepo.value) {
        void gitGraph.refresh();
      }
    },
  );

  watch(
    () => gitGraph.inProgressOp.value,
    (next, prev) => {
      if (prev !== null && next === null) {
        lastConflictFiles.value = [];
      }
    },
  );

  watch(
    () => {
      const rootId = gitGraph.selectedRootId.value;
      return rootId ? (props.workspace.changesByRootId.value.get(rootId) ?? null) : null;
    },
    (nextGroup, prevGroup) => {
      if (nextGroup && nextGroup !== prevGroup) {
        lastConflictFiles.value = [];
      }
    },
  );

  watch(
    () => props.workspace.gitGraphNavigationRequest.value,
    (req) => {
      if (!req) {
        return;
      }
      props.workspace.clearGitGraphNavigationRequest(req.seq);
      pathDraft.value = req.path;
      void gitGraph.applyFileHistoryFilter(req.rootId, req.path);
    },
    { immediate: true },
  );

  watch(
    () => [gitGraph.roomId.value, gitGraph.isSelectedRootGitRepo.value] as const,
    ([roomId, isGit]) => {
      if (
        roomId &&
        isGit &&
        props.workspace.rootChanges.value.length === 0 &&
        !props.workspace.changesLoading.value
      ) {
        void props.workspace.loadChanges();
      }
    },
    { immediate: true },
  );

  watch(showUncommittedRow, (visible) => {
    if (!visible && gitGraph.uncommittedSelected.value) {
      gitGraph.selectUncommitted(false);
    }
  });

  onMounted(() => {
    const el = rootSectionRef.value;
    if (el && typeof el.clientWidth === "number" && el.clientWidth > 0) {
      containerWidth.value = el.clientWidth;
    } else if (typeof window !== "undefined" && typeof window.innerWidth === "number") {
      containerWidth.value = window.innerWidth;
    }
    if (el && typeof ResizeObserver === "function") {
      resizeObserver = new ResizeObserver((entries) => {
        const width = entries[0]?.contentRect.width;
        if (typeof width === "number" && width > 0) {
          containerWidth.value = width;
        }
      });
      resizeObserver.observe(el);
    }
  });

  async function copyCommitSha(sha: string): Promise<void> {
    try {
      await copyText(sha);
      copiedSha.value = sha;
      if (copyResetTimer !== null) {
        clearTimeout(copyResetTimer);
      }
      copyResetTimer = setTimeout(() => {
        copyResetTimer = null;
        if (copiedSha.value === sha) {
          copiedSha.value = null;
        }
      }, 1600);
    } catch {
      // Clipboard unavailable in restricted browser context.
    }
  }

  async function copyCommitSubject(subject: string): Promise<void> {
    try {
      await copyText(subject);
      showSyncFeedback(t("workspace.gitGraph.copiedSubject"));
    } catch {
      // Clipboard unavailable in restricted browser context.
    }
  }

  async function copyCommitFullMessage(commit: WorkspaceGitCommit): Promise<void> {
    const roomId = gitGraph.roomId.value;
    const rootId = gitGraph.selectedRootId.value;
    let fullMessage = commit.subject;
    const loadedDetail = gitGraph.commitDetail.value;
    if (loadedDetail && loadedDetail.sha === commit.sha) {
      fullMessage = loadedDetail.body.trim()
        ? `${loadedDetail.subject}\n\n${loadedDetail.body}`
        : loadedDetail.subject;
    } else if (roomId && rootId) {
      try {
        const detail = await fetchWorkspaceGitCommitDetail(roomId, { rootId, sha: commit.sha });
        fullMessage = detail.body.trim() ? `${detail.subject}\n\n${detail.body}` : detail.subject;
      } catch {
        fullMessage = commit.subject;
      }
    }
    try {
      await copyText(fullMessage);
      showSyncFeedback(t("workspace.gitGraph.copiedFullMessage"));
    } catch {
      // Clipboard unavailable in restricted browser context.
    }
  }

  async function copyNamedRef(name: string, kind: "branch" | "tag"): Promise<void> {
    try {
      await copyText(name);
      showSyncFeedback(
        kind === "tag"
          ? t("workspace.gitGraph.copiedTagName")
          : t("workspace.gitGraph.copiedBranchName"),
      );
    } catch {
      // Clipboard unavailable in restricted browser context.
    }
  }

  if (getCurrentScope()) {
    onScopeDispose(() => {
      detachSettingsListeners();
      abortPendingMutation();
      abortTagDetail();
      cleanupActiveDrag();
      resizeObserver?.disconnect();
      resizeObserver = null;
      if (copyResetTimer !== null) {
        clearTimeout(copyResetTimer);
        copyResetTimer = null;
      }
      if (syncFeedbackTimer !== null) {
        clearTimeout(syncFeedbackTimer);
        syncFeedbackTimer = null;
      }
    });
  }

  defineExpose({
    gitGraph,
    actionDialog,
    branchDialog,
    stashDialog,
    tagDialog,
    resetDialog,
    tagDetailDialog,
    contextTarget,
    contextTags,
    contextHeadBranch,
    contextLocalBranches,
    contextRemoteBranches,
    contextIsMergeCommit,
    contextCanMerge,
    displayRows,
    effectiveConflictedFiles,
    showConflictBanner,
    isActionBusy,
    showUncommittedRow,
    filteredUncommittedFiles,
    uncommittedFilesViewMode,
    uncommittedFilterOpen,
    settingsOpen,
    hasCustomViewPreferences,
    filtersExpanded,
    pathDraft,
    onClickFetch,
    onClickPull,
    onClickPush,
    onClickContinue,
    onClickAbort,
    onClickRefresh,
    toggleSettingsOpen,
    closeSettings,
    onSelectCommitOrder,
    onToggleFirstParentPreference,
    onToggleShowStashesPreference,
    onResetViewPreferences,
    onConfirmActionDialog,
    onUpdateActionDialogCheckbox,
    onUpdateActionDialogRemote,
    onTableContextMenuCapture,
    onContextCheckout,
    onContextCheckoutDetached,
    onContextOpenCreateBranch,
    onContextOpenRenameBranch,
    onContextOpenStashBranch,
    onSubmitCreateBranch,
    onSubmitBranchDialog,
    onContextDeleteBranch,
    onContextForceDeleteBranch,
    onContextPushBranch,
    onContextDeleteRemoteBranch,
    onContextMerge,
    onContextMergeCommit,
    onContextRebase,
    onContextCherryPick,
    onContextRevertCommit,
    onContextOpenReset,
    onSubmitReset,
    onContextOpenStashPush,
    onSubmitStashPush,
    onContextStashApply,
    onContextStashPop,
    onContextStashDrop,
    onContextOpenAddTag,
    onSubmitCreateTag,
    onContextViewTagDetails,
    onContextPushTag,
    onContextDeleteTag,
    onContextSelectForCompare,
    onContextCompareWithAnchor,
    onContextSwitchWorktreeChannel,
    onContextViewWorktreeInGraph,
    onContextCreateWorktreeChannel,
    onContextQuoteCommit,
    onOpenConflictFile,
    onOpenConflictExternal,
    onCommitRowClick,
    onToggleCommitRow,
    onUncommittedRowClick,
    onToggleUncommittedRow,
    setUncommittedFilesViewMode,
    onSelectStashRow,
    onToggleStashRow,
    onJumpToHead,
    onTableScroll,
    onGraphKeydown,
    onApplyPathDraft,
    onClearPathFilter,
    onOpenCommitDiff,
    onOpenCommitFile,
    onOpenCompareDiff,
    onOpenUncommittedFileDiff,
    onOpenStashFileDiff,
    onOpenWorkingFile,
    onViewFileHistory,
    copyCommitSubject,
    copyCommitFullMessage,
    copyNamedRef,
  });
</script>

<style scoped>
  .ws-git-graph {
    --ws-git-node-bg: hsl(var(--card));
    --ws-git-lane-0: #2563eb;
    --ws-git-lane-1: #0d9488;
    --ws-git-lane-2: #d97706;
    --ws-git-lane-3: #9333ea;
    --ws-git-lane-4: #e11d48;
    --ws-git-lane-5: #16a34a;
    --ws-git-lane-6: #ea580c;
    --ws-git-lane-7: #0284c7;
    --ws-git-lane-8: #c026d3;
    --ws-git-lane-9: #4f46e5;
    --ws-git-badge-local-bg: hsl(var(--primary) / 0.12);
    --ws-git-badge-local-fg: hsl(var(--primary));
    --ws-git-badge-local-border: hsl(var(--primary) / 0.3);
    --ws-git-badge-remote-bg: hsl(var(--success) / 0.12);
    --ws-git-badge-remote-fg: hsl(var(--success));
    --ws-git-badge-remote-border: hsl(var(--success) / 0.32);
    --ws-git-badge-tag-bg: hsl(var(--warning) / 0.12);
    --ws-git-badge-tag-fg: hsl(var(--warning));
    --ws-git-badge-tag-border: hsl(var(--warning) / 0.32);

    display: flex;
    flex: 1 1 0;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    overflow: hidden;
    background: hsl(var(--card));
    color: hsl(var(--foreground));
  }

  :global(.dark) .ws-git-graph {
    --ws-git-lane-0: #60a5fa;
    --ws-git-lane-1: #2dd4bf;
    --ws-git-lane-2: #fbbf24;
    --ws-git-lane-3: #c084fc;
    --ws-git-lane-4: #fb7185;
    --ws-git-lane-5: #4ade80;
    --ws-git-lane-6: #fb923c;
    --ws-git-lane-7: #38bdf8;
    --ws-git-lane-8: #e879f9;
    --ws-git-lane-9: #818cf8;
  }

  .ws-gg-mono {
    font-family: "Cascadia Mono", "Cascadia Code", Consolas, "Liberation Mono", monospace;
  }

  .ws-gg-toolbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-shrink: 0;
    flex-wrap: wrap;
    min-height: 40px;
    padding: 6px 12px;
    border-bottom: 1px solid hsl(var(--border));
    background: hsl(var(--background) / 0.55);
  }

  .ws-gg-filter-group,
  .ws-gg-actions-group {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    flex-wrap: wrap;
  }

  .ws-gg-actions-group {
    margin-left: auto;
  }

  .ws-gg-select-wrap {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .ws-gg-field-label {
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: 1;
    font-weight: 500;
    white-space: nowrap;
  }

  .ws-gg-select {
    height: 26px;
    max-width: 196px;
    padding: 0 8px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--card));
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    line-height: 1.2;
    font-weight: 500;
  }

  .ws-gg-select-order {
    max-width: 120px;
  }

  .ws-gg-select option,
  .ws-gg-select optgroup {
    background: hsl(var(--card));
    color: hsl(var(--foreground));
  }

  .ws-gg-select:focus-visible,
  .ws-gg-search-input:focus-visible,
  .ws-gg-adv-input:focus-visible,
  .ws-gg-toggle:focus-visible,
  .ws-gg-icon-btn:focus-visible,
  .ws-gg-action-btn:focus-visible,
  .ws-gg-load-more-btn:focus-visible,
  .ws-gg-sha-btn:focus-visible,
  .ws-gg-row:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: -1px;
  }

  .ws-gg-select:disabled,
  .ws-gg-search-input:disabled,
  .ws-gg-toggle:disabled,
  .ws-gg-icon-btn:disabled,
  .ws-gg-load-more-btn:disabled {
    opacity: 0.48;
  }

  .ws-gg-toggle {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 26px;
    padding: 0 8px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--card));
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: 1;
    font-weight: 500;
    white-space: nowrap;
    transition:
      color 120ms ease,
      background-color 120ms ease,
      border-color 120ms ease;
  }

  .ws-gg-toggle:hover:not(:disabled) {
    background: hsl(var(--muted));
    color: hsl(var(--foreground));
  }

  .ws-gg-toggle.is-active {
    border-color: hsl(var(--primary) / 0.35);
    background: hsl(var(--primary) / 0.1);
    color: hsl(var(--primary));
  }

  .ws-gg-toggle-count {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 16px;
    height: 16px;
    padding: 0 4px;
    border-radius: 3px;
    background: hsl(var(--primary) / 0.14);
    color: hsl(var(--primary));
    font-size: var(--font-size-micro);
    line-height: 1;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }

  .ws-gg-search-wrap {
    position: relative;
    display: inline-flex;
    align-items: center;
    min-width: 164px;
    max-width: 224px;
  }

  .ws-gg-search-icon {
    position: absolute;
    left: 8px;
    color: hsl(var(--muted-foreground));
    pointer-events: none;
  }

  .ws-gg-search-input {
    width: 100%;
    height: 26px;
    padding: 0 26px 0 26px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--card));
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    line-height: 1.2;
  }

  .ws-gg-search-input::placeholder,
  .ws-gg-adv-input::placeholder {
    color: hsl(var(--muted-foreground));
  }

  .ws-gg-search-clear {
    position: absolute;
    right: 4px;
    display: grid;
    place-items: center;
    width: 18px;
    height: 18px;
    border: 0;
    border-radius: var(--radius-xs);
    background: transparent;
    color: hsl(var(--muted-foreground));
  }

  .ws-gg-search-clear:hover {
    background: hsl(var(--muted));
    color: hsl(var(--foreground));
  }

  .ws-gg-icon-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 26px;
    height: 26px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--card));
    color: hsl(var(--muted-foreground));
  }

  .ws-gg-icon-btn:hover:not(:disabled) {
    background: hsl(var(--muted));
    color: hsl(var(--foreground));
  }

  .ws-gg-icon-btn.is-active {
    border-color: hsl(var(--primary) / 0.45);
    background: hsl(var(--primary) / 0.12);
    color: hsl(var(--primary));
  }

  .ws-gg-settings-wrap {
    position: relative;
    display: inline-flex;
    align-items: center;
  }

  .ws-gg-settings-btn {
    position: relative;
  }

  .ws-gg-settings-dot {
    position: absolute;
    top: 4px;
    right: 4px;
    width: 5px;
    height: 5px;
    border-radius: 999px;
    background: hsl(var(--primary));
  }

  .ws-gg-settings-popover {
    position: absolute;
    top: calc(100% + 4px);
    right: 0;
    z-index: 40;
    display: flex;
    flex-direction: column;
    width: 280px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--card));
    color: hsl(var(--foreground));
    box-shadow: var(--shadow-lg, 0 10px 28px rgba(0, 0, 0, 0.18));
    overflow: hidden;
  }

  .ws-gg-settings-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 8px 12px;
    border-bottom: 1px solid hsl(var(--border));
    background: hsl(var(--background) / 0.45);
  }

  .ws-gg-settings-title {
    font-size: var(--font-size-caption);
    font-weight: 600;
    color: hsl(var(--foreground));
  }

  .ws-gg-settings-reset {
    height: 20px;
    padding: 0 6px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--card));
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    font-weight: 500;
    cursor: pointer;
  }

  .ws-gg-settings-reset:hover {
    background: hsl(var(--muted));
    color: hsl(var(--foreground));
  }

  .ws-gg-settings-section {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 10px 12px;
    border-bottom: 1px solid hsl(var(--border) / 0.65);
  }

  .ws-gg-settings-section:last-child {
    border-bottom: 0;
  }

  .ws-gg-settings-label {
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    font-weight: 600;
  }

  .ws-gg-settings-segmented {
    display: grid;
    grid-auto-flow: column;
    grid-auto-columns: 1fr;
    gap: 3px;
    padding: 2px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--background) / 0.6);
  }

  .ws-gg-settings-seg-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 4px;
    height: 24px;
    padding: 0 6px;
    border: 0;
    border-radius: calc(var(--radius-xs) - 1px);
    background: transparent;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    font-weight: 500;
    white-space: nowrap;
    cursor: pointer;
  }

  .ws-gg-settings-seg-btn:hover {
    color: hsl(var(--foreground));
  }

  .ws-gg-settings-seg-btn.is-active {
    background: hsl(var(--primary) / 0.14);
    color: hsl(var(--primary));
    font-weight: 600;
  }

  .ws-gg-settings-switch-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    width: 100%;
    padding: 5px 6px;
    margin: 0 -6px;
    border: 0;
    border-radius: var(--radius-xs);
    background: transparent;
    color: hsl(var(--foreground));
    text-align: left;
    cursor: pointer;
  }

  .ws-gg-settings-switch-row:hover {
    background: hsl(var(--foreground) / 0.04);
  }

  .ws-gg-settings-switch-copy {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .ws-gg-settings-switch-title {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: var(--font-size-caption);
    font-weight: 500;
    color: hsl(var(--foreground));
  }

  .ws-gg-settings-switch-hint {
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    line-height: 1.3;
  }

  .ws-gg-settings-switch-track {
    position: relative;
    flex-shrink: 0;
    width: 30px;
    height: 17px;
    border-radius: 999px;
    background: hsl(var(--muted-foreground) / 0.35);
    transition: background-color 140ms ease;
  }

  .ws-gg-settings-switch-track.is-on {
    background: hsl(var(--primary));
  }

  .ws-gg-settings-switch-thumb {
    position: absolute;
    top: 2px;
    left: 2px;
    width: 13px;
    height: 13px;
    border-radius: 999px;
    background: hsl(var(--card));
    box-shadow: 0 1px 2px rgba(0, 0, 0, 0.25);
    transition: transform 140ms ease;
  }

  .ws-gg-settings-switch-track.is-on .ws-gg-settings-switch-thumb {
    transform: translateX(13px);
  }

  .ws-gg-settings-seg-btn:focus-visible,
  .ws-gg-settings-switch-row:focus-visible,
  .ws-gg-settings-reset:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: -1px;
  }

  .ws-gg-advanced-filters {
    display: flex;
    align-items: center;
    gap: 12px;
    flex-shrink: 0;
    flex-wrap: wrap;
    padding: 6px 12px;
    border-bottom: 1px solid hsl(var(--border));
    background: hsl(var(--background) / 0.35);
  }

  .ws-gg-adv-field {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-width: 200px;
  }

  .ws-gg-adv-field-path {
    flex: 1 1 280px;
  }

  .ws-gg-adv-input-wrap {
    position: relative;
    display: inline-flex;
    align-items: center;
    flex: 1 1 0;
    min-width: 140px;
  }

  .ws-gg-adv-input {
    width: 100%;
    height: 24px;
    padding: 0 24px 0 8px;
    border: 1px solid hsl(var(--input));
    border-radius: var(--radius-xs);
    background: hsl(var(--card));
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
  }

  .ws-gg-adv-apply-btn {
    height: 24px;
    padding: 0 8px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--card));
    color: hsl(var(--foreground));
    font-size: var(--font-size-micro);
    font-weight: 500;
    white-space: nowrap;
  }

  .ws-gg-adv-apply-btn:hover {
    background: hsl(var(--muted));
  }

  .ws-gg-file-history-banner {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-shrink: 0;
    padding: 5px 12px;
    border-bottom: 1px solid hsl(var(--primary) / 0.25);
    background: hsl(var(--primary) / 0.08);
    color: hsl(var(--primary));
    font-size: var(--font-size-caption);
  }

  .ws-gg-fh-label {
    flex-shrink: 0;
    font-weight: 600;
  }

  .ws-gg-fh-path {
    flex: 1 1 0;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: hsl(var(--foreground));
    font-family: "Cascadia Mono", "Cascadia Code", Consolas, "Liberation Mono", monospace;
    font-size: var(--font-size-caption);
  }

  .ws-gg-fh-clear-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
    height: 22px;
    padding: 0 8px;
    border: 1px solid hsl(var(--primary) / 0.35);
    border-radius: var(--radius-xs);
    background: hsl(var(--card));
    color: hsl(var(--primary));
    font-size: var(--font-size-micro);
    font-weight: 500;
  }

  .ws-gg-fh-clear-btn:hover {
    background: hsl(var(--primary) / 0.14);
  }

  .ws-gg-body {
    display: flex;
    flex: 1 1 0;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    overflow: hidden;
  }

  .ws-gg-main-pane {
    display: flex;
    flex: 1 1 0;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    overflow: hidden;
  }

  .ws-gg-inline-panel-head {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    font-weight: 600;
  }

  .ws-gg-inline-panel-title {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .ws-gg-compare-inline-endpoints {
    display: flex;
    flex-direction: column;
    gap: 6px;
    font-size: var(--font-size-caption);
  }

  .ws-gg-inline-stats-caption {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    font-variant-numeric: tabular-nums;
  }

  .ws-gg-stash-inline-meta {
    display: flex;
    flex-direction: column;
    gap: 3px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
  }

  .ws-gg-stash-inline-actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    margin-top: auto;
    padding-top: 6px;
  }

  .ws-gg-side-panel {
    display: flex;
    flex: 1 1 0;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    background: hsl(var(--background) / 0.55);
    color: hsl(var(--foreground));
    overflow: hidden;
  }

  .ws-gg-side-panel-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-shrink: 0;
    min-height: 34px;
    padding: 4px 12px;
    border-bottom: 1px solid hsl(var(--border));
    background: hsl(var(--card));
  }

  .ws-gg-side-panel-title-wrap {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    overflow: hidden;
  }

  .ws-gg-side-panel-title {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-caption);
    font-weight: 600;
  }

  .ws-gg-side-panel-actions {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
  }

  .ws-gg-panel-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 22px;
    padding: 0 7px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--card));
    color: hsl(var(--foreground));
    font-size: var(--font-size-micro);
    font-weight: 500;
    white-space: nowrap;
  }

  .ws-gg-panel-btn:hover:not(:disabled) {
    background: hsl(var(--muted));
  }

  .ws-gg-panel-btn:disabled {
    opacity: 0.48;
  }

  .ws-gg-panel-icon-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 24px;
    height: 24px;
    border: 1px solid transparent;
    border-radius: var(--radius-xs);
    background: transparent;
    color: hsl(var(--muted-foreground));
  }

  .ws-gg-panel-icon-btn:hover {
    border-color: hsl(var(--border));
    background: hsl(var(--muted));
    color: hsl(var(--foreground));
  }

  .ws-gg-panel-state {
    display: flex;
    flex: 1 1 0;
    align-items: center;
    justify-content: center;
    gap: 8px;
    padding: 16px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
  }

  .ws-gg-panel-state.is-error {
    color: hsl(var(--destructive));
  }

  .ws-gg-compare-summary {
    display: flex;
    flex-direction: column;
    gap: 4px;
    flex-shrink: 0;
    padding: 7px 12px;
    border-bottom: 1px solid hsl(var(--border) / 0.7);
    background: hsl(var(--card) / 0.6);
    font-size: var(--font-size-caption);
  }

  .ws-gg-compare-endpoint {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .ws-gg-compare-subject {
    flex: 1 1 0;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: hsl(var(--muted-foreground));
  }

  .ws-gg-state {
    display: flex;
    flex: 1 1 0;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 8px;
    padding: 32px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-body);
    text-align: center;
  }

  .ws-gg-state.is-error {
    color: hsl(var(--destructive));
  }

  .ws-gg-state-title {
    margin: 0;
    color: hsl(var(--foreground));
    font-size: var(--font-size-body);
    font-weight: 600;
  }

  .ws-gg-state.is-error .ws-gg-state-title {
    color: hsl(var(--destructive));
  }

  .ws-gg-state-hint {
    margin: 0;
    max-width: 380px;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }

  .ws-gg-action-btn,
  .ws-gg-load-more-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 26px;
    padding: 0 10px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--card));
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    line-height: 1;
    font-weight: 500;
  }

  .ws-gg-action-btn:hover,
  .ws-gg-load-more-btn:hover:not(:disabled) {
    background: hsl(var(--muted));
  }

  .ws-gg-inline-error {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
    padding: 6px 12px;
    border-bottom: 1px solid hsl(var(--destructive) / 0.28);
    background: hsl(var(--destructive) / 0.08);
    color: hsl(var(--destructive));
    font-size: var(--font-size-caption);
  }

  .ws-gg-inline-retry {
    margin-left: auto;
    padding: 2px 8px;
    border: 1px solid hsl(var(--destructive) / 0.35);
    border-radius: var(--radius-xs);
    background: transparent;
    color: hsl(var(--destructive));
    font-size: var(--font-size-caption);
    font-weight: 500;
  }

  .ws-gg-table-scroll {
    flex: 1 1 0;
    min-width: 0;
    min-height: 0;
    overflow: auto;
  }

  .ws-gg-table {
    width: 100%;
    min-width: 560px;
    border-collapse: collapse;
    border-spacing: 0;
    table-layout: fixed;
    font-size: var(--font-size-caption);
    line-height: 1.3;
  }

  .ws-gg-th {
    position: sticky;
    top: 0;
    z-index: 2;
    height: 28px;
    padding: 0 8px;
    border-bottom: 1px solid hsl(var(--border));
    background: hsl(var(--background));
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: 1;
    font-weight: 500;
    text-align: left;
    white-space: nowrap;
  }

  .ws-gg-th-graph {
    padding: 0 4px;
    text-align: center;
  }

  .ws-gg-th-desc {
    min-width: 200px;
  }

  .ws-gg-th-date {
    width: 132px;
  }

  .ws-gg-th-author {
    width: 124px;
  }

  .ws-gg-th-commit {
    width: 116px;
  }

  .ws-gg-row {
    height: 28px;
    cursor: pointer;
    transition: background-color 80ms ease;
  }

  .ws-gg-row:hover {
    background: hsl(var(--foreground) / 0.04);
  }

  .ws-gg-row.is-selected {
    background: var(--selection-background);
    --ws-git-node-bg: var(--selection-background);
  }

  .ws-gg-row.is-compare-base {
    background: hsl(var(--warning) / 0.11);
    --ws-git-node-bg: hsl(var(--warning) / 0.11);
  }

  .ws-gg-row.is-compare-head {
    background: hsl(var(--primary) / 0.12);
    --ws-git-node-bg: hsl(var(--primary) / 0.12);
  }

  .ws-gg-row.is-compare-anchor {
    background: hsl(var(--primary) / 0.07);
    box-shadow: inset 2px 0 0 hsl(var(--primary));
  }

  .ws-gg-uncommitted-title {
    font-style: italic;
    font-weight: 600;
    color: hsl(var(--foreground));
  }

  .ws-gg-row.is-expanded .ws-gg-cell:not(.ws-gg-cell-graph) {
    box-shadow: none;
  }

  .ws-gg-uc-inline-body {
    display: flex;
    flex: 1 1 0;
    min-width: 0;
    min-height: 0;
    overflow: hidden;
  }

  .ws-gg-uc-inline-body.is-narrow {
    flex-wrap: wrap;
  }

  .ws-gg-uc-inline-summary {
    display: flex;
    flex: 0 0 42%;
    flex-direction: column;
    gap: 8px;
    min-width: 180px;
    max-width: 440px;
    padding: 10px 14px;
    border-right: 1px solid hsl(var(--border) / 0.65);
    overflow: auto;
  }

  .ws-gg-uc-inline-body.is-narrow .ws-gg-uc-inline-summary {
    flex: 1 0 calc(100% - 30px);
    max-width: none;
    border-right: 0;
    border-bottom: 1px solid hsl(var(--border) / 0.65);
  }

  .ws-gg-uc-inline-summary-text {
    margin: 0;
    color: hsl(var(--foreground) / 0.92);
    font-size: var(--font-size-caption);
    line-height: 1.5;
  }

  .ws-gg-uc-inline-meta {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
  }

  .ws-gg-uc-inline-totals {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    margin-left: 2px;
    font-size: var(--font-size-micro);
    font-variant-numeric: tabular-nums;
    font-weight: 500;
  }

  .ws-gg-uc-stat-add {
    color: hsl(var(--success));
  }

  .ws-gg-uc-stat-del {
    color: hsl(var(--destructive));
  }

  .ws-gg-uc-inline-footer {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 8px;
    margin-top: auto;
    padding-top: 6px;
  }

  .ws-gg-uc-inline-hint {
    margin: 0;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    line-height: 1.4;
  }

  .ws-gg-uc-inline-stash-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 24px;
    padding: 0 9px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--card));
    color: hsl(var(--foreground));
    font-size: var(--font-size-micro);
    font-weight: 500;
    cursor: pointer;
  }

  .ws-gg-uc-inline-stash-btn:hover:not(:disabled) {
    background: hsl(var(--muted));
  }

  .ws-gg-uc-inline-stash-btn:disabled {
    opacity: 0.55;
    cursor: not-allowed;
  }

  .ws-gg-uc-inline-files {
    display: flex;
    flex: 1 1 0;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    overflow: hidden;
  }

  .ws-gg-uc-inline-rail {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 2px;
    flex-shrink: 0;
    width: 30px;
    padding: 5px 3px;
    border-left: 1px solid hsl(var(--border) / 0.65);
    background: hsl(var(--card) / 0.55);
  }

  .ws-gg-uc-rail-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 22px;
    height: 22px;
    border: 1px solid transparent;
    border-radius: var(--radius-xs);
    background: transparent;
    color: hsl(var(--muted-foreground));
    cursor: pointer;
  }

  .ws-gg-uc-rail-btn:hover {
    border-color: hsl(var(--border));
    background: hsl(var(--muted));
    color: hsl(var(--foreground));
  }

  .ws-gg-uc-rail-btn.is-active {
    border-color: hsl(var(--primary) / 0.35);
    background: hsl(var(--primary) / 0.14);
    color: hsl(var(--primary));
  }

  .ws-gg-uc-rail-btn:focus-visible,
  .ws-gg-uc-inline-stash-btn:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: -1px;
  }

  .ws-gg-uc-rail-sep {
    width: 14px;
    height: 1px;
    margin: 2px 0;
    background: hsl(var(--border) / 0.7);
  }

  .ws-gg-uc-badge {
    flex-shrink: 0;
    padding: 0 5px;
    border-radius: var(--radius-xs);
    font-size: var(--font-size-micro);
    line-height: 1.45;
    font-weight: 500;
    font-variant-numeric: tabular-nums;
  }

  .ws-gg-uc-badge.is-staged {
    background: hsl(var(--success) / 0.14);
    color: hsl(var(--success));
  }

  .ws-gg-uc-badge.is-unstaged {
    background: hsl(var(--warning) / 0.14);
    color: hsl(var(--warning));
  }

  .ws-gg-uc-badge.is-conflicted {
    background: hsl(var(--destructive) / 0.14);
    color: hsl(var(--destructive));
  }

  .ws-gg-compare-pill {
    display: inline-flex;
    align-items: center;
    flex-shrink: 0;
    height: 17px;
    padding: 0 5px;
    border-radius: var(--radius-xs);
    font-size: var(--font-size-micro);
    line-height: 1;
    font-weight: 600;
  }

  .ws-gg-compare-pill.is-base {
    background: hsl(var(--warning) / 0.2);
    color: hsl(var(--warning));
  }

  .ws-gg-compare-pill.is-head {
    background: hsl(var(--primary) / 0.18);
    color: hsl(var(--primary));
  }

  .ws-gg-compare-pill.is-anchor {
    border: 1px dashed hsl(var(--primary) / 0.6);
    background: hsl(var(--primary) / 0.08);
    color: hsl(var(--primary));
  }

  .ws-gg-compare-hint {
    color: hsl(var(--primary));
  }

  .ws-gg-sha-placeholder {
    padding: 0 5px;
    color: hsl(var(--muted-foreground));
    font-family: "Cascadia Mono", "Cascadia Code", Consolas, "Liberation Mono", monospace;
  }

  .ws-gg-cell {
    height: 28px;
    padding: 0 8px;
    vertical-align: middle;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .ws-gg-cell:not(.ws-gg-cell-graph) {
    box-shadow: inset 0 -1px 0 hsl(var(--border) / 0.35);
  }

  .ws-gg-cell-graph {
    padding: 0 4px;
    line-height: 0;
    overflow: visible;
  }

  .ws-gg-desc-inner {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    overflow: hidden;
  }

  .ws-gg-ref-badge {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    flex-shrink: 0;
    max-width: 168px;
    height: 18px;
    padding: 0 6px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    font-size: var(--font-size-micro);
    line-height: 1;
    font-weight: 500;
    white-space: nowrap;
    overflow: hidden;
  }

  .ws-gg-ref-badge.has-worktree {
    max-width: 268px;
  }

  .ws-gg-ref-name {
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .ws-gg-worktree-badge {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    flex-shrink: 0;
    max-width: 96px;
    height: 14px;
    padding: 0 4px;
    border-radius: 3px;
    background: hsl(var(--background) / 0.78);
    color: hsl(var(--foreground));
    font-size: var(--font-size-micro);
    line-height: 1;
    font-weight: 500;
    overflow: hidden;
  }

  .ws-gg-worktree-badge > span {
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .ws-gg-ref-badge.is-local {
    border-color: var(--ws-git-badge-local-border);
    background: var(--ws-git-badge-local-bg);
    color: var(--ws-git-badge-local-fg);
  }

  .ws-gg-ref-badge.is-remote {
    border-color: var(--ws-git-badge-remote-border);
    background: var(--ws-git-badge-remote-bg);
    color: var(--ws-git-badge-remote-fg);
  }

  .ws-gg-ref-badge.is-tag {
    border-color: var(--ws-git-badge-tag-border);
    background: var(--ws-git-badge-tag-bg);
    color: var(--ws-git-badge-tag-fg);
  }

  .ws-gg-ref-badge.is-stash {
    border-color: hsl(var(--primary) / 0.38);
    border-style: dashed;
    background: hsl(var(--primary) / 0.08);
    color: hsl(var(--primary));
  }

  .ws-gg-stash-summary {
    display: flex;
    flex-direction: column;
    gap: 6px;
    flex-shrink: 0;
    padding: 8px 12px;
    border-bottom: 1px solid hsl(var(--border));
    background: hsl(var(--background) / 0.45);
  }

  .ws-gg-stash-summary-message {
    margin: 0;
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 500;
  }

  .ws-gg-stash-summary-meta {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 10px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    line-height: 1.3;
  }

  .ws-gg-stash-meta-item {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }

  .ws-gg-stash-meta-label {
    font-weight: 500;
  }

  .ws-gg-stash-parent-link {
    padding: 0 4px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--card));
    color: hsl(var(--primary));
    font-size: var(--font-size-micro);
    cursor: pointer;
  }

  .ws-gg-stash-parent-link:hover {
    background: hsl(var(--muted));
  }

  .ws-gg-panel-btn.is-danger {
    border-color: hsl(var(--destructive) / 0.45);
    color: hsl(var(--destructive));
  }

  .ws-gg-panel-btn.is-danger:hover:not(:disabled) {
    background: hsl(var(--destructive) / 0.1);
  }

  :global(.ws-gg-tag-detail-dialog) {
    width: min(480px, calc(100vw - 32px));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
  }

  .ws-gg-tag-detail-body {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 0 20px 20px;
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }

  .ws-gg-tag-detail-grid {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    gap: 6px 12px;
    margin: 0;
  }

  .ws-gg-tag-detail-grid dt {
    color: hsl(var(--muted-foreground));
    font-weight: 500;
    white-space: nowrap;
  }

  .ws-gg-tag-detail-grid dd {
    margin: 0;
    min-width: 0;
    overflow-wrap: anywhere;
  }

  .ws-gg-tag-detail-msg-wrap {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .ws-gg-tag-detail-msg-label {
    color: hsl(var(--muted-foreground));
    font-weight: 500;
  }

  .ws-gg-tag-detail-msg {
    margin: 0;
    max-height: 220px;
    padding: 8px 10px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--background) / 0.7);
    overflow: auto;
    font-family: inherit;
    font-size: var(--font-size-caption);
    line-height: 1.5;
    white-space: pre-wrap;
    word-break: break-word;
  }

  .ws-gg-tag-detail-hint {
    margin: 0;
    color: hsl(var(--muted-foreground));
  }

  .ws-gg-tag-detail-footer {
    display: flex;
    justify-content: flex-end;
    padding-top: 4px;
  }

  .ws-gg-ref-badge.is-head {
    border-color: hsl(var(--primary));
    background: hsl(var(--primary));
    color: hsl(var(--primary-foreground));
  }

  .ws-gg-subject {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    color: hsl(var(--foreground));
    font-weight: 400;
  }

  .ws-gg-subject.is-empty {
    color: hsl(var(--muted-foreground));
    font-style: italic;
  }

  .ws-gg-cell-date,
  .ws-gg-cell-author {
    color: hsl(var(--muted-foreground));
    font-weight: 400;
  }

  .ws-gg-cell-date {
    font-variant-numeric: tabular-nums;
  }

  .ws-gg-cell-commit {
    text-overflow: clip;
  }

  .ws-gg-sha-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 22px;
    padding: 0 5px;
    border: 1px solid transparent;
    border-radius: var(--radius-xs);
    background: transparent;
    color: hsl(var(--muted-foreground));
    font-family: "Cascadia Mono", "Cascadia Code", Consolas, "Liberation Mono", monospace;
    font-size: var(--font-size-caption);
    line-height: 1;
    font-weight: 400;
  }

  .ws-gg-sha-btn:hover {
    border-color: hsl(var(--border));
    background: hsl(var(--muted));
    color: hsl(var(--foreground));
  }

  .ws-gg-sha-btn.is-copied {
    border-color: hsl(var(--success) / 0.4);
    background: hsl(var(--success) / 0.12);
    color: hsl(var(--success));
  }

  .ws-gg-copy-icon {
    opacity: 0;
    transition: opacity 100ms ease;
  }

  .ws-gg-row:hover .ws-gg-copy-icon,
  .ws-gg-sha-btn:focus-visible .ws-gg-copy-icon {
    opacity: 0.85;
  }

  .ws-gg-footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-shrink: 0;
    min-height: 32px;
    padding: 4px 12px;
    border-top: 1px solid hsl(var(--border));
    background: hsl(var(--background) / 0.45);
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    line-height: 1.2;
    font-variant-numeric: tabular-nums;
  }

  .ws-gg-footer-left,
  .ws-gg-footer-right {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .ws-gg-footer-sep {
    opacity: 0.55;
  }

  .ws-gg-detached-tag {
    color: hsl(var(--warning));
    font-weight: 500;
  }

  .ws-gg-spin {
    animation: ws-gg-spin 800ms linear infinite;
  }

  .ws-gg-sync-group {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
  }

  .ws-gg-sync-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 26px;
    padding: 0 8px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--card));
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    line-height: 1;
    font-weight: 500;
    white-space: nowrap;
  }

  .ws-gg-sync-btn:hover:not(:disabled) {
    background: hsl(var(--muted));
  }

  .ws-gg-sync-btn:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: -1px;
  }

  .ws-gg-sync-btn:disabled {
    opacity: 0.48;
  }

  .ws-gg-sync-badge {
    display: inline-flex;
    align-items: center;
    height: 16px;
    padding: 0 4px;
    border-radius: 3px;
    font-size: var(--font-size-micro);
    line-height: 1;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }

  .ws-gg-sync-badge.is-behind {
    background: hsl(var(--warning) / 0.14);
    color: hsl(var(--warning));
  }

  .ws-gg-sync-badge.is-ahead {
    background: hsl(var(--primary) / 0.14);
    color: hsl(var(--primary));
  }

  .ws-gg-toolbar-divider {
    flex-shrink: 0;
    width: 1px;
    height: 18px;
    background: hsl(var(--border));
  }

  .ws-gg-sync-feedback {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
    padding: 5px 12px;
    border-top: 1px solid hsl(var(--success) / 0.3);
    background: hsl(var(--success) / 0.08);
    color: hsl(var(--success));
    font-size: var(--font-size-caption);
    line-height: 1.3;
  }

  :global(.ws-gg-context-menu) {
    min-width: 210px;
    max-width: min(320px, calc(100vw - 24px));
    max-height: var(--reka-context-menu-content-available-height);
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }

  :global(.ws-gg-context-menu .room-menu-action) {
    min-height: 28px;
    padding: 4px 10px;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }

  :global(.ws-gg-context-menu .room-menu-action svg) {
    flex-shrink: 0;
    width: 14px;
    height: 14px;
  }

  :global(.ws-gg-context-menu .ws-gg-menu-label) {
    padding: 4px 10px 2px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    line-height: 1.2;
    font-weight: 500;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  :global(.ws-gg-context-menu .ws-gg-menu-separator) {
    height: 1px;
    margin: 4px 6px;
    background: hsl(var(--border));
  }

  @keyframes ws-gg-spin {
    to {
      transform: rotate(360deg);
    }
  }
</style>
