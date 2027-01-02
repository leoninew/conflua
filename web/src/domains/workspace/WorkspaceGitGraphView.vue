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

        <WorkspaceGitBranchFilter
          :local-branches="gitGraph.localBranches.value"
          :remote-branches="gitGraph.remoteBranches.value"
          :tags="gitGraph.tags.value"
          :selected-branches="gitGraph.selectedBranches.value"
          :disabled="!gitGraph.isSelectedRootGitRepo.value || gitGraph.refs.value.length === 0"
          @toggle-branch="gitGraph.toggleBranch"
          @set-branches="gitGraph.setBranches"
          @clear="gitGraph.clearBranches"
        />

        <button
          type="button"
          class="ws-gg-toggle"
          :class="{ 'is-active': gitGraph.includeRemotes.value }"
          :aria-pressed="gitGraph.includeRemotes.value"
          :disabled="!gitGraph.isSelectedRootGitRepo.value"
          data-testid="ws-gg-include-remotes"
          @click="gitGraph.setIncludeRemotes(!gitGraph.includeRemotes.value)"
        >
          <Globe :size="12" aria-hidden="true" />
          <span>{{ t("workspace.gitGraph.showRemotes") }}</span>
        </button>

        <label class="ws-gg-select-wrap" :title="t('workspace.gitGraph.orderLabel')">
          <select
            class="ws-gg-select ws-gg-select-order"
            :value="gitGraph.commitOrder.value"
            :disabled="!gitGraph.isSelectedRootGitRepo.value"
            :aria-label="t('workspace.gitGraph.orderLabel')"
            data-testid="ws-gg-order-select"
            @change="onOrderChange"
          >
            <option value="topo">{{ t("workspace.gitGraph.orderTopo") }}</option>
            <option value="date">{{ t("workspace.gitGraph.orderDate") }}</option>
            <option value="author-date">{{ t("workspace.gitGraph.orderAuthorDate") }}</option>
          </select>
        </label>

        <button
          type="button"
          class="ws-gg-toggle"
          :class="{ 'is-active': gitGraph.firstParent.value }"
          :aria-pressed="gitGraph.firstParent.value"
          :disabled="!gitGraph.isSelectedRootGitRepo.value"
          :title="t('workspace.gitGraph.firstParentTooltip')"
          data-testid="ws-gg-first-parent"
          @click="gitGraph.toggleFirstParent()"
        >
          <GitCommitHorizontal :size="12" aria-hidden="true" />
          <span>{{ t("workspace.gitGraph.firstParent") }}</span>
        </button>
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
      v-else-if="gitGraph.commits.value.length === 0 && !showUncommittedRow && isFilteringActive"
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
      v-else-if="gitGraph.commits.value.length === 0 && !showUncommittedRow"
      class="ws-gg-state"
      data-testid="ws-gg-empty-repo"
    >
      <GitCommitHorizontal :size="22" aria-hidden="true" />
      <p class="ws-gg-state-title">{{ t("workspace.gitGraph.emptyRepoTitle") }}</p>
      <p class="ws-gg-state-hint">{{ t("workspace.gitGraph.emptyRepoHint") }}</p>
    </div>

    <div v-else class="ws-gg-body" :class="`is-layout-${effectiveDetailLayout}`">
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
                      'is-compare-head': Boolean(gitGraph.compareTarget.value?.headIsWorking),
                    }"
                    :aria-selected="
                      gitGraph.uncommittedSelected.value ||
                      Boolean(gitGraph.compareTarget.value?.headIsWorking)
                    "
                    :data-commit-sha="GIT_GRAPH_UNCOMMITTED_SHA"
                    data-testid="ws-gg-uncommitted-row"
                    tabindex="0"
                    @click="onUncommittedRowClick($event)"
                    @keydown.enter.self.prevent="gitGraph.selectUncommitted(true)"
                    @keydown.space.self.prevent="gitGraph.selectUncommitted(true)"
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

                  <tr
                    v-for="(commit, index) in gitGraph.commits.value"
                    :key="commit.sha"
                    class="ws-gg-row"
                    :class="commitRowClass(commit.sha)"
                    :aria-selected="isRowSelectedOrCompared(commit.sha)"
                    :data-commit-sha="commit.sha"
                    data-testid="ws-gg-row"
                    tabindex="0"
                    @click="onCommitRowClick($event, commit.sha)"
                    @keydown.enter.self.prevent="onSelectCommitRow(commit.sha)"
                    @keydown.space.self.prevent="onSelectCommitRow(commit.sha)"
                  >
                    <td
                      class="ws-gg-cell ws-gg-cell-graph"
                      :style="{ width: `${graphColumnWidth}px`, minWidth: `${graphColumnWidth}px` }"
                    >
                      <WorkspaceGitGraphSvgCell
                        v-if="rowLayout(commit.sha, index)"
                        :row="rowLayout(commit.sha, index)!"
                        :max-lanes="graphMaxLanes"
                      />
                    </td>
                    <td class="ws-gg-cell ws-gg-cell-desc">
                      <div class="ws-gg-desc-inner">
                        <span
                          v-if="gitGraph.compareTarget.value?.baseSha === commit.sha"
                          class="ws-gg-compare-pill is-base"
                          data-testid="ws-gg-compare-base-badge"
                        >
                          {{ t("workspace.gitGraph.compareBaseBadge") }}
                        </span>
                        <span
                          v-else-if="
                            !gitGraph.compareTarget.value?.headIsWorking &&
                            gitGraph.compareTarget.value?.headSha === commit.sha
                          "
                          class="ws-gg-compare-pill is-head"
                          data-testid="ws-gg-compare-head-badge"
                        >
                          {{ t("workspace.gitGraph.compareHeadBadge") }}
                        </span>
                        <span
                          v-else-if="
                            !gitGraph.compareTarget.value &&
                            gitGraph.compareAnchorSha.value === commit.sha
                          "
                          class="ws-gg-compare-pill is-anchor"
                          data-testid="ws-gg-compare-anchor-badge"
                        >
                          {{ t("workspace.gitGraph.compareAnchorBadge") }}
                        </span>

                        <span
                          v-if="commit.isHead && gitGraph.isDetached.value"
                          class="ws-gg-ref-badge is-head"
                          data-testid="ws-gg-ref-badge"
                        >
                          {{ t("workspace.gitGraph.headBadge") }}
                        </span>
                        <span
                          v-for="refItem in commit.refs"
                          :key="refItem.fullName"
                          class="ws-gg-ref-badge"
                          :class="refBadgeClass(refItem)"
                          :title="refItem.fullName"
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
                          <span>{{ refItem.name }}</span>
                        </span>
                        <span
                          class="ws-gg-subject"
                          :class="{ 'is-empty': !commit.subject }"
                          :title="commit.subject || t('workspace.gitGraph.noSubject')"
                        >
                          {{ commit.subject || t("workspace.gitGraph.noSubject") }}
                        </span>
                      </div>
                    </td>
                    <td
                      class="ws-gg-cell ws-gg-cell-date"
                      :title="formatFullCommitDate(commit.committedAt)"
                    >
                      {{ formatShortCommitDate(commit.committedAt) }}
                    </td>
                    <td
                      class="ws-gg-cell ws-gg-cell-author"
                      :title="formatAuthorTitle(commit.authorName, commit.authorEmail)"
                    >
                      {{ commit.authorName }}
                    </td>
                    <td class="ws-gg-cell ws-gg-cell-commit">
                      <button
                        type="button"
                        class="ws-gg-sha-btn"
                        :class="{ 'is-copied': copiedSha === commit.sha }"
                        :title="
                          copiedSha === commit.sha
                            ? t('workspace.gitGraph.copiedSha', { sha: commit.shortSha })
                            : t('workspace.gitGraph.copySha', { sha: commit.sha })
                        "
                        :aria-label="
                          copiedSha === commit.sha
                            ? t('workspace.gitGraph.copiedSha', { sha: commit.shortSha })
                            : t('workspace.gitGraph.copySha', { sha: commit.sha })
                        "
                        data-testid="ws-gg-copy-sha"
                        @click.stop="copyCommitSha(commit.sha)"
                      >
                        <span class="ws-gg-sha-text">{{ commit.shortSha }}</span>
                        <Check v-if="copiedSha === commit.sha" :size="11" aria-hidden="true" />
                        <Copy v-else class="ws-gg-copy-icon" :size="11" aria-hidden="true" />
                      </button>
                    </td>
                  </tr>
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
              <template v-for="branch in contextLocalBranches" :key="branch.fullName">
                <ContextMenuLabel class="ws-gg-menu-label">
                  {{ t("workspace.gitGraph.menuGroupBranch", { branch: branch.name }) }}
                </ContextMenuLabel>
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
                <ContextMenuSeparator class="ws-gg-menu-separator" />
              </template>

              <template v-for="branch in contextRemoteBranches" :key="branch.fullName">
                <ContextMenuLabel class="ws-gg-menu-label">
                  {{ t("workspace.gitGraph.menuGroupBranch", { branch: branch.name }) }}
                </ContextMenuLabel>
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
              <ContextMenuSeparator class="ws-gg-menu-separator" />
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

      <template v-if="hasActiveDetailPane">
        <div
          class="ws-gg-detail-resizer"
          :class="`is-${effectiveDetailLayout}`"
          role="separator"
          :aria-orientation="effectiveDetailLayout === 'right' ? 'vertical' : 'horizontal'"
          :aria-label="t('workspace.gitGraph.detailResizerAria')"
          data-testid="ws-gg-detail-resizer"
          @mousedown.prevent="onDetailResizerMouseDown"
        />

        <div class="ws-gg-detail-pane" :style="detailPaneStyle">
          <WorkspaceGitCommitDetail
            v-if="gitGraph.selectedCommitSha.value"
            :detail="gitGraph.commitDetail.value"
            :loading="gitGraph.commitDetailLoading.value"
            :error="gitGraph.commitDetailError.value"
            :selected-sha="gitGraph.selectedCommitSha.value"
            :selected-commit-summary="gitGraph.selectedCommit.value"
            :selected-parent-index="gitGraph.selectedParentIndex.value"
            :parent-out-of-view-hint="parentOutOfViewHint"
            :layout="effectiveDetailLayout"
            @close="onCloseDetail"
            @retry="onRetryDetail"
            @toggle-layout="toggleDetailLayout"
            @select-parent="onSelectParent"
            @select-parent-index="gitGraph.selectCommitParentIndex"
            @open-commit-diff="onOpenCommitDiff"
            @open-commit-file="onOpenCommitFile"
            @open-working-file="onOpenWorkingFile"
            @view-file-history="onViewFileHistory"
          />

          <aside
            v-else-if="gitGraph.compareTarget.value"
            class="ws-gg-side-panel"
            data-testid="ws-gg-compare-panel"
          >
            <header class="ws-gg-side-panel-header">
              <div class="ws-gg-side-panel-title-wrap">
                <ArrowLeftRight :size="13" aria-hidden="true" />
                <span class="ws-gg-side-panel-title ws-gg-mono">
                  {{ compareHeaderTitle }}
                </span>
              </div>
              <div class="ws-gg-side-panel-actions">
                <button
                  v-if="!gitGraph.compareTarget.value.headIsWorking"
                  type="button"
                  class="ws-gg-panel-btn"
                  :disabled="gitGraph.compareLoading.value"
                  :title="t('workspace.gitGraph.compareSwapDirection')"
                  :aria-label="t('workspace.gitGraph.compareSwapDirection')"
                  data-testid="ws-gg-compare-swap"
                  @click="gitGraph.swapCompareDirection()"
                >
                  <ArrowLeftRight :size="12" aria-hidden="true" />
                  <span>{{ t("workspace.gitGraph.compareSwapDirection") }}</span>
                </button>
                <button
                  type="button"
                  class="ws-gg-panel-icon-btn"
                  :title="
                    effectiveDetailLayout === 'right'
                      ? t('workspace.gitGraph.detailLayoutSwitchBottom')
                      : t('workspace.gitGraph.detailLayoutSwitchRight')
                  "
                  :aria-label="
                    effectiveDetailLayout === 'right'
                      ? t('workspace.gitGraph.detailLayoutSwitchBottom')
                      : t('workspace.gitGraph.detailLayoutSwitchRight')
                  "
                  data-testid="ws-gg-detail-layout-toggle"
                  @click="toggleDetailLayout"
                >
                  <Rows2 v-if="effectiveDetailLayout === 'right'" :size="13" aria-hidden="true" />
                  <Columns2 v-else :size="13" aria-hidden="true" />
                </button>
                <button
                  type="button"
                  class="ws-gg-panel-icon-btn"
                  :title="t('workspace.gitGraph.compareClose')"
                  :aria-label="t('workspace.gitGraph.compareClose')"
                  data-testid="ws-gg-compare-close"
                  @click="gitGraph.clearCompare()"
                >
                  <X :size="14" aria-hidden="true" />
                </button>
              </div>
            </header>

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
              <div class="ws-gg-compare-summary">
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

              <WorkspaceGitChangedFiles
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
              />
            </template>
          </aside>

          <aside
            v-else-if="gitGraph.uncommittedSelected.value"
            class="ws-gg-side-panel"
            data-testid="ws-gg-uncommitted-panel"
          >
            <header class="ws-gg-side-panel-header">
              <div class="ws-gg-side-panel-title-wrap">
                <FileDiff :size="13" aria-hidden="true" />
                <span class="ws-gg-side-panel-title">
                  {{
                    t("workspace.gitGraph.uncommittedChanges", {
                      count: filteredUncommittedFiles.length,
                    })
                  }}
                </span>
              </div>
              <div class="ws-gg-side-panel-actions">
                <button
                  type="button"
                  class="ws-gg-panel-icon-btn"
                  :title="
                    effectiveDetailLayout === 'right'
                      ? t('workspace.gitGraph.detailLayoutSwitchBottom')
                      : t('workspace.gitGraph.detailLayoutSwitchRight')
                  "
                  :aria-label="
                    effectiveDetailLayout === 'right'
                      ? t('workspace.gitGraph.detailLayoutSwitchBottom')
                      : t('workspace.gitGraph.detailLayoutSwitchRight')
                  "
                  data-testid="ws-gg-detail-layout-toggle"
                  @click="toggleDetailLayout"
                >
                  <Rows2 v-if="effectiveDetailLayout === 'right'" :size="13" aria-hidden="true" />
                  <Columns2 v-else :size="13" aria-hidden="true" />
                </button>
                <button
                  type="button"
                  class="ws-gg-panel-icon-btn"
                  :title="t('workspace.gitGraph.detailClose')"
                  :aria-label="t('workspace.gitGraph.detailClose')"
                  data-testid="ws-gg-uncommitted-close"
                  @click="gitGraph.selectUncommitted(false)"
                >
                  <X :size="14" aria-hidden="true" />
                </button>
              </div>
            </header>

            <p class="ws-gg-uncommitted-hint">
              {{ t("workspace.gitGraph.uncommittedDetailHint") }}
            </p>

            <WorkspaceGitChangedFiles
              :files="filteredUncommittedFiles"
              :total-files="filteredUncommittedFiles.length"
              :truncated="Boolean(currentRootChanges?.truncated)"
              mode="uncommitted"
              :can-view-snapshot="false"
              @select-file="onOpenUncommittedFileDiff"
              @view-working-file="onOpenWorkingFile"
              @view-file-history="onViewFileHistory"
            />
          </aside>
        </div>
      </template>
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
      @close="closeActionDialog"
      @confirm="onConfirmActionDialog"
    />

    <WorkspaceGitBranchDialog
      :open="branchDialog.open"
      :start-point="branchDialog.startPoint"
      :start-point-label="branchDialog.startPointLabel"
      :busy="isActionBusy"
      :busy-agents="activeBusyAgents"
      :server-error="branchDialog.serverError"
      :server-error-stderr="branchDialog.serverErrorStderr"
      :server-error-request-id="branchDialog.serverErrorRequestId"
      @close="closeBranchDialog"
      @submit="onSubmitCreateBranch"
    />
  </section>
</template>

<script setup lang="ts">
  import {
    AlertCircle,
    ArrowDown,
    ArrowLeftRight,
    ArrowRight,
    ArrowUp,
    Check,
    Columns2,
    Copy,
    Download,
    FileDiff,
    FileText,
    FileWarning,
    GitBranch,
    GitBranchPlus,
    GitCommitHorizontal,
    GitMerge,
    Globe,
    History,
    LoaderCircle,
    LocateFixed,
    RefreshCw,
    Rows2,
    Search,
    SlidersHorizontal,
    Tag,
    Trash2,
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

  import { ApiClientError } from "@/services/api";
  import { shouldAllowNativeContextMenu } from "@/services/desktopContextMenuGuard";
  import {
    postWorkspaceGitAbort,
    postWorkspaceGitCherryPick,
    postWorkspaceGitCheckout,
    postWorkspaceGitCreateBranch,
    postWorkspaceGitDeleteBranch,
    postWorkspaceGitMerge,
  } from "@/services/workspaceFilesApi";
  import type {
    WorkspaceBusyAgent,
    WorkspaceChangedFile,
    WorkspaceGitCommit,
    WorkspaceGitCommitFile,
    WorkspaceGitCommitRef,
    WorkspaceGitInProgressOp,
    WorkspaceGitLogOrder,
    WorkspaceGitWriteResult,
    WorkspaceRoot,
  } from "@/services/workspaceFilesApi";
  import { copyText } from "@/utils/clipboard";
  import { formatCompactDateTime, formatDateTime } from "@/utils/time";
  import type { GitChangedFileLike } from "./gitFileTree";
  import {
    GIT_GRAPH_DEFAULT_GEOMETRY,
    GIT_GRAPH_UNCOMMITTED_SHA,
    buildUncommittedGraphRowLayout,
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
  import WorkspaceGitBranchDialog from "./WorkspaceGitBranchDialog.vue";
  import WorkspaceGitBranchFilter from "./WorkspaceGitBranchFilter.vue";
  import WorkspaceGitChangedFiles from "./WorkspaceGitChangedFiles.vue";
  import WorkspaceGitCommitDetail from "./WorkspaceGitCommitDetail.vue";
  import WorkspaceGitConflictBanner from "./WorkspaceGitConflictBanner.vue";
  import WorkspaceGitGraphSvgCell from "./WorkspaceGitGraphSvgCell.vue";
  import { useWorkspaceText } from "./workspaceI18n";
  import { normalizeRelativePath } from "./workspacePaths";

  const DETAIL_LAYOUT_STORAGE_KEY = "conflua.gitGraph.detailLayout";
  const DETAIL_HEIGHT_STORAGE_KEY = "conflua.gitGraph.detailHeight";
  const DETAIL_WIDTH_STORAGE_KEY = "conflua.gitGraph.detailWidth";
  const MIN_DETAIL_HEIGHT = 160;
  const MAX_DETAIL_HEIGHT = 560;
  const DEFAULT_DETAIL_HEIGHT = 260;
  const MIN_DETAIL_WIDTH = 280;
  const MAX_DETAIL_WIDTH = 760;
  const DEFAULT_DETAIL_WIDTH = 420;
  const NARROW_LAYOUT_BREAKPOINT = 860;
  const AUTO_LOAD_SCROLL_THRESHOLD = 120;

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

  function readStoredLayout(): "bottom" | "right" {
    return readStorageString(DETAIL_LAYOUT_STORAGE_KEY) === "right" ? "right" : "bottom";
  }

  function readStoredDimension(key: string, fallback: number, min: number, max: number): number {
    const raw = readStorageString(key);
    if (!raw) {
      return fallback;
    }
    const parsed = Number(raw);
    if (!Number.isFinite(parsed)) {
      return fallback;
    }
    return clampNumber(parsed, min, max);
  }

  const props = withDefaults(
    defineProps<{
      workspace: WorkspaceMultiRootStore;
      showExternalIdeButton?: boolean;
      externalIdeLabel?: string;
    }>(),
    {
      showExternalIdeButton: false,
      externalIdeLabel: "",
    },
  );

  const emit = defineEmits<{
    (e: "open-external", payload: WorkspaceExternalOpenPayload): void;
  }>();

  const t = useWorkspaceText();

  const gitGraph = useWorkspaceGitGraph({
    roomId: () => props.workspace.roomId.value,
    roots: () => props.workspace.roots.value,
    activeChannelId: () => props.workspace.activeChannelId.value,
  });

  const rootSectionRef = ref<HTMLElement | null>(null);
  const copiedSha = ref<string | null>(null);
  const tableScrollRef = ref<HTMLElement | null>(null);
  const parentOutOfViewHint = ref(false);
  const syncFeedback = ref<string | null>(null);
  const mutatingOp = ref<string | null>(null);
  const lastConflictFiles = ref<string[]>([]);
  const filtersExpanded = ref(false);
  const pathDraft = ref("");
  const detailLayout = ref<"bottom" | "right">(readStoredLayout());
  const detailHeight = ref(
    readStoredDimension(
      DETAIL_HEIGHT_STORAGE_KEY,
      DEFAULT_DETAIL_HEIGHT,
      MIN_DETAIL_HEIGHT,
      MAX_DETAIL_HEIGHT,
    ),
  );
  const detailWidth = ref(
    readStoredDimension(
      DETAIL_WIDTH_STORAGE_KEY,
      DEFAULT_DETAIL_WIDTH,
      MIN_DETAIL_WIDTH,
      MAX_DETAIL_WIDTH,
    ),
  );
  const containerWidth = ref(1200);

  let copyResetTimer: ReturnType<typeof setTimeout> | null = null;
  let syncFeedbackTimer: ReturnType<typeof setTimeout> | null = null;
  let mutationAbortController: AbortController | null = null;
  let resizeObserver: ResizeObserver | null = null;
  let activeDragCleanup: (() => void) | null = null;

  type SyncActionKind = "fetch" | "pull" | "push";
  type MutationActionKind =
    "checkout" | "create-branch" | "delete-branch" | "merge" | "cherry-pick" | "abort";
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
    onConfirm: (() => Promise<void>) | null;
  };
  type BranchDialogState = {
    open: boolean;
    startPoint: string;
    startPointLabel: string;
    serverError: string;
    serverErrorStderr: string;
    serverErrorRequestId: string;
  };
  type GraphContextTarget = {
    commit: WorkspaceGitCommit;
    refItem: WorkspaceGitCommitRef | null;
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
      onConfirm: null,
    };
  }

  function emptyBranchDialog(): BranchDialogState {
    return {
      open: false,
      startPoint: "",
      startPointLabel: "",
      serverError: "",
      serverErrorStderr: "",
      serverErrorRequestId: "",
    };
  }

  const actionDialog = ref<ActionDialogState>(emptyActionDialog());
  const branchDialog = ref<BranchDialogState>(emptyBranchDialog());
  const contextTarget = ref<GraphContextTarget | null>(null);

  const isActionBusy = computed(() => gitGraph.isSyncing.value || mutatingOp.value !== null);

  const isSyncDisabled = computed(
    () =>
      !gitGraph.selectedRootId.value || !gitGraph.isSelectedRootGitRepo.value || isActionBusy.value,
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

  const effectiveDetailLayout = computed<"bottom" | "right">(() =>
    containerWidth.value < NARROW_LAYOUT_BREAKPOINT ? "bottom" : detailLayout.value,
  );

  const hasActiveDetailPane = computed(() =>
    Boolean(
      gitGraph.selectedCommitSha.value ||
      gitGraph.compareTarget.value ||
      gitGraph.uncommittedSelected.value,
    ),
  );

  const detailPaneStyle = computed(() => {
    if (effectiveDetailLayout.value === "right") {
      return { width: `${detailWidth.value}px`, flexBasis: `${detailWidth.value}px` };
    }
    return { height: `${detailHeight.value}px`, flexBasis: `${detailHeight.value}px` };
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

  const contextLocalBranches = computed<WorkspaceGitCommitRef[]>(() => {
    const target = contextTarget.value;
    if (!target) {
      return [];
    }
    if (target.refItem) {
      if (target.refItem.kind === "local" && !target.refItem.isHead) {
        return [target.refItem];
      }
      if (target.refItem.kind === "remote") {
        return [];
      }
    }
    return target.commit.refs.filter((item) => item.kind === "local" && !item.isHead);
  });

  const contextRemoteBranches = computed<WorkspaceGitCommitRef[]>(() => {
    const target = contextTarget.value;
    if (!target) {
      return [];
    }
    if (target.refItem) {
      if (target.refItem.kind === "remote") {
        return [target.refItem];
      }
      if (target.refItem.kind === "local" && !target.refItem.isHead) {
        return [];
      }
    }
    return target.commit.refs.filter((item) => item.kind === "remote");
  });

  const contextIsMergeCommit = computed(
    () => (contextTarget.value?.commit.parents.length ?? 0) > 1,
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
  const graphMaxLanes = computed(() => Math.max(gitGraph.maxLanes.value, 1));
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
    return {
      "is-selected": sha === gitGraph.selectedCommitSha.value,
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

  function refBadgeClass(item: WorkspaceGitCommitRef): Record<string, boolean> {
    return {
      "is-local": item.kind === "local",
      "is-remote": item.kind === "remote",
      "is-tag": item.kind === "tag",
      "is-head": item.isHead,
    };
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

  function onOrderChange(event: Event): void {
    const value = (event.target as HTMLSelectElement | null)?.value as
      WorkspaceGitLogOrder | undefined;
    if (value === "topo" || value === "date" || value === "author-date") {
      void gitGraph.setCommitOrder(value);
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

  function onCommitRowClick(event: MouseEvent, sha: string): void {
    if (event.ctrlKey || event.metaKey) {
      parentOutOfViewHint.value = false;
      void gitGraph.toggleCompareCommit(sha);
      return;
    }
    onSelectCommitRow(sha);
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
    gitGraph.selectUncommitted(true);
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
      if (gitGraph.isComparing.value || gitGraph.compareAnchorSha.value) {
        event.preventDefault();
        gitGraph.clearCompare();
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
    const orderedKeys: string[] = [
      ...(showUncommittedRow.value ? [GIT_GRAPH_UNCOMMITTED_SHA] : []),
      ...gitGraph.commits.value.map((commit) => commit.sha),
    ];
    if (orderedKeys.length === 0) {
      return;
    }
    event.preventDefault();
    const currentKey = gitGraph.uncommittedSelected.value
      ? GIT_GRAPH_UNCOMMITTED_SHA
      : gitGraph.selectedCommitSha.value;
    const currentIndex = currentKey ? orderedKeys.indexOf(currentKey) : -1;
    const delta = event.key === "ArrowDown" ? 1 : -1;
    const nextIndex =
      currentIndex < 0
        ? delta > 0
          ? 0
          : orderedKeys.length - 1
        : Math.max(0, Math.min(orderedKeys.length - 1, currentIndex + delta));
    const nextKey = orderedKeys[nextIndex];
    if (!nextKey || nextKey === currentKey) {
      return;
    }
    if (nextKey === GIT_GRAPH_UNCOMMITTED_SHA) {
      gitGraph.selectUncommitted(true);
    } else {
      onSelectCommitRow(nextKey);
    }
    void nextTick(() => {
      scrollCommitRowIntoView(nextKey);
    });
  }

  function toggleDetailLayout(): void {
    const next = detailLayout.value === "right" ? "bottom" : "right";
    detailLayout.value = next;
    writeStorageString(DETAIL_LAYOUT_STORAGE_KEY, next);
  }

  function cleanupActiveDrag(): void {
    if (activeDragCleanup) {
      activeDragCleanup();
      activeDragCleanup = null;
    }
  }

  function onDetailResizerMouseDown(event: MouseEvent): void {
    if (typeof window === "undefined") {
      return;
    }
    cleanupActiveDrag();
    const layout = effectiveDetailLayout.value;
    const startX = event.clientX;
    const startY = event.clientY;
    const startSize = layout === "right" ? detailWidth.value : detailHeight.value;

    const onMove = (moveEvent: MouseEvent) => {
      if (layout === "right") {
        const delta = startX - moveEvent.clientX;
        detailWidth.value = clampNumber(startSize + delta, MIN_DETAIL_WIDTH, MAX_DETAIL_WIDTH);
      } else {
        const delta = startY - moveEvent.clientY;
        detailHeight.value = clampNumber(startSize + delta, MIN_DETAIL_HEIGHT, MAX_DETAIL_HEIGHT);
      }
    };

    const onUp = () => {
      if (layout === "right") {
        writeStorageString(DETAIL_WIDTH_STORAGE_KEY, String(detailWidth.value));
      } else {
        writeStorageString(DETAIL_HEIGHT_STORAGE_KEY, String(detailHeight.value));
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

  function closeActionDialog(): void {
    actionDialog.value = emptyActionDialog();
  }

  async function onConfirmActionDialog(): Promise<void> {
    const callback = actionDialog.value.onConfirm;
    closeActionDialog();
    if (callback) {
      await callback();
    }
  }

  function openSetUpstreamDialog(
    busyAgents: WorkspaceBusyAgent[],
    gitStderr = "",
    requestId = "",
  ): void {
    const branch = gitGraph.headBranch.value;
    actionDialog.value = {
      open: true,
      title: t("workspace.gitGraph.pushSetUpstreamTitle"),
      description: branch
        ? t("workspace.gitGraph.pushSetUpstreamDescription", { branch })
        : t("workspace.gitGraph.pushSetUpstreamNoBranchDescription"),
      confirmLabel: t("workspace.gitGraph.pushSetUpstreamConfirm"),
      confirmTone: "primary",
      busyAgents,
      gitStderr,
      conflictedFiles: [],
      requestId,
      expandErrorByDefault: Boolean(gitStderr),
      onConfirm: () => executeSync("push", () => gitGraph.pushRemote({ setUpstream: true })),
    };
  }

  function openSyncErrorDialog(action: SyncActionKind, error: unknown): void {
    const actionLabel = actionDisplayName(action);
    if (error instanceof ApiClientError) {
      if (action === "pull" && error.code === "workspace_git_non_fast_forward") {
        actionDialog.value = {
          open: true,
          title: t("workspace.gitGraph.pullDivergedTitle"),
          description: t("workspace.gitGraph.pullDivergedDescription"),
          confirmLabel: t("workspace.gitGraph.pullMergeConfirm"),
          confirmTone: "primary",
          busyAgents: [],
          gitStderr: error.gitStderr ?? "",
          conflictedFiles: error.conflictedFiles ?? [],
          requestId: error.requestId ?? "",
          expandErrorByDefault: Boolean(error.gitStderr),
          onConfirm: () => executeSync("pull", () => gitGraph.pullRemote({ mode: "merge" })),
        };
        return;
      }
      if (action === "push" && error.code === "workspace_git_no_upstream") {
        openSetUpstreamDialog(activeBusyAgents.value, error.gitStderr ?? "", error.requestId ?? "");
        return;
      }
      if (action === "push" && error.code === "workspace_git_non_fast_forward") {
        actionDialog.value = {
          open: true,
          title: t("workspace.gitGraph.pushRejectedTitle"),
          description: t("workspace.gitGraph.pushRejectedDescription"),
          confirmLabel: "",
          confirmTone: "primary",
          busyAgents: [],
          gitStderr: error.gitStderr ?? "",
          conflictedFiles: error.conflictedFiles ?? [],
          requestId: error.requestId ?? "",
          expandErrorByDefault: true,
          onConfirm: null,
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
        open: true,
        title: t("workspace.gitGraph.syncFailedTitle", { action: actionLabel }),
        description,
        confirmLabel: "",
        confirmTone: "primary",
        busyAgents: [],
        gitStderr: error.gitStderr ?? "",
        conflictedFiles: error.conflictedFiles ?? [],
        requestId: error.requestId ?? "",
        expandErrorByDefault: Boolean(error.gitStderr || error.conflictedFiles?.length),
        onConfirm: null,
      };
      return;
    }

    actionDialog.value = {
      open: true,
      title: t("workspace.gitGraph.syncFailedTitle", { action: actionLabel }),
      description: t("workspace.gitGraph.syncFallbackDescription"),
      confirmLabel: "",
      confirmTone: "primary",
      busyAgents: [],
      gitStderr: "",
      conflictedFiles: [],
      requestId: "",
      expandErrorByDefault: false,
      onConfirm: null,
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

  function closeBranchDialog(): void {
    branchDialog.value = emptyBranchDialog();
  }

  function mutationDisplayName(action: MutationActionKind): string {
    switch (action) {
      case "checkout":
        return t("workspace.gitGraph.actionCheckout");
      case "create-branch":
        return t("workspace.gitGraph.actionCreateBranch");
      case "delete-branch":
        return t("workspace.gitGraph.actionDeleteBranch");
      case "merge":
        return t("workspace.gitGraph.actionMerge");
      case "cherry-pick":
        return t("workspace.gitGraph.actionCherryPick");
      case "abort":
        return t("workspace.gitGraph.actionAbort");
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
      default:
        return t("workspace.gitGraph.syncFallbackDescription");
    }
  }

  function openMutationErrorDialog(action: MutationActionKind, error: unknown): void {
    const actionLabel = mutationDisplayName(action);
    if (error instanceof ApiClientError) {
      actionDialog.value = {
        open: true,
        title: t("workspace.gitGraph.syncFailedTitle", { action: actionLabel }),
        description: mutationErrorDescription(error.code),
        confirmLabel: "",
        confirmTone: "primary",
        busyAgents: [],
        gitStderr: error.gitStderr ?? "",
        conflictedFiles: error.conflictedFiles ?? [],
        requestId: error.requestId ?? "",
        expandErrorByDefault: Boolean(error.gitStderr || error.conflictedFiles?.length),
        onConfirm: null,
      };
      return;
    }
    actionDialog.value = {
      open: true,
      title: t("workspace.gitGraph.syncFailedTitle", { action: actionLabel }),
      description: t("workspace.gitGraph.syncFallbackDescription"),
      confirmLabel: "",
      confirmTone: "primary",
      busyAgents: [],
      gitStderr: "",
      conflictedFiles: [],
      requestId: "",
      expandErrorByDefault: false,
      onConfirm: null,
    };
  }

  async function executeMutation(
    action: MutationActionKind,
    run: (context: {
      roomId: string;
      rootId: string;
      signal: AbortSignal;
    }) => Promise<WorkspaceGitWriteResult>,
    options: { showErrorInBranchDialog?: boolean } = {},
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
      if (options.showErrorInBranchDialog && branchDialog.value.open) {
        if (error instanceof ApiClientError) {
          branchDialog.value = {
            ...branchDialog.value,
            serverError: mutationErrorDescription(error.code),
            serverErrorStderr: error.gitStderr ?? "",
            serverErrorRequestId: error.requestId ?? "",
          };
        } else {
          branchDialog.value = {
            ...branchDialog.value,
            serverError: t("workspace.gitGraph.syncFallbackDescription"),
            serverErrorStderr: "",
            serverErrorRequestId: "",
          };
        }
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
    contextTarget.value = { commit, refItem };
  }

  function onContextCheckout(refName: string): void {
    if (isActionBusy.value || !refName.trim()) {
      return;
    }
    const runCheckout = () =>
      executeMutation("checkout", ({ roomId, rootId, signal }) =>
        postWorkspaceGitCheckout(roomId, { rootId, ref: refName, signal }),
      );
    const busyAgents = activeBusyAgents.value;
    if (busyAgents.length > 0) {
      actionDialog.value = {
        open: true,
        title: t("workspace.gitGraph.busyAgentsTitle"),
        description: t("workspace.gitGraph.busyAgentsDescription", {
          action: t("workspace.gitGraph.actionCheckout"),
        }),
        confirmLabel: t("workspace.gitGraph.syncConfirm"),
        confirmTone: "primary",
        busyAgents,
        gitStderr: "",
        conflictedFiles: [],
        requestId: "",
        expandErrorByDefault: false,
        onConfirm: async () => {
          await runCheckout();
        },
      };
      return;
    }
    void runCheckout();
  }

  function onContextOpenCreateBranch(commit: WorkspaceGitCommit): void {
    if (isActionBusy.value) {
      return;
    }
    branchDialog.value = {
      open: true,
      startPoint: commit.sha,
      startPointLabel: commit.shortSha || commit.sha.slice(0, 8),
      serverError: "",
      serverErrorStderr: "",
      serverErrorRequestId: "",
    };
  }

  async function onSubmitCreateBranch(payload: { name: string; checkout: boolean }): Promise<void> {
    const startPoint = branchDialog.value.startPoint;
    branchDialog.value = {
      ...branchDialog.value,
      serverError: "",
      serverErrorStderr: "",
      serverErrorRequestId: "",
    };
    const ok = await executeMutation(
      "create-branch",
      ({ roomId, rootId, signal }) =>
        postWorkspaceGitCreateBranch(roomId, {
          rootId,
          name: payload.name,
          startPoint: startPoint || undefined,
          checkout: payload.checkout,
          signal,
        }),
      { showErrorInBranchDialog: true },
    );
    if (ok) {
      closeBranchDialog();
    }
  }

  function onContextDeleteBranch(branchName: string): void {
    if (isActionBusy.value || !branchName.trim()) {
      return;
    }
    actionDialog.value = {
      open: true,
      title: t("workspace.gitGraph.deleteBranchConfirmTitle"),
      description: t("workspace.gitGraph.deleteBranchConfirmDescription", {
        branch: branchName,
      }),
      confirmLabel: t("workspace.gitGraph.deleteBranchConfirmAction"),
      confirmTone: "destructive",
      busyAgents: activeBusyAgents.value,
      gitStderr: "",
      conflictedFiles: [],
      requestId: "",
      expandErrorByDefault: false,
      onConfirm: async () => {
        await executeMutation("delete-branch", ({ roomId, rootId, signal }) =>
          postWorkspaceGitDeleteBranch(roomId, { rootId, name: branchName, signal }),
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
      open: true,
      title: t("workspace.gitGraph.mergeConfirmTitle"),
      description: t("workspace.gitGraph.mergeConfirmDescription", {
        ref: refName,
        target: targetBranch,
      }),
      confirmLabel: t("workspace.gitGraph.mergeConfirmAction"),
      confirmTone: "primary",
      busyAgents: activeBusyAgents.value,
      gitStderr: "",
      conflictedFiles: [],
      requestId: "",
      expandErrorByDefault: false,
      onConfirm: async () => {
        await executeMutation("merge", ({ roomId, rootId, signal }) =>
          postWorkspaceGitMerge(roomId, { rootId, ref: refName, signal }),
        );
      },
    };
  }

  function onContextCherryPick(commit: WorkspaceGitCommit): void {
    if (isActionBusy.value || commit.parents.length > 1) {
      return;
    }
    actionDialog.value = {
      open: true,
      title: t("workspace.gitGraph.cherryPickConfirmTitle"),
      description: t("workspace.gitGraph.cherryPickConfirmDescription", {
        sha: commit.shortSha || commit.sha.slice(0, 8),
        subject: commit.subject || t("workspace.gitGraph.noSubject"),
      }),
      confirmLabel: t("workspace.gitGraph.cherryPickConfirmAction"),
      confirmTone: "primary",
      busyAgents: activeBusyAgents.value,
      gitStderr: "",
      conflictedFiles: [],
      requestId: "",
      expandErrorByDefault: false,
      onConfirm: async () => {
        await executeMutation("cherry-pick", ({ roomId, rootId, signal }) =>
          postWorkspaceGitCherryPick(roomId, { rootId, sha: commit.sha, signal }),
        );
      },
    };
  }

  function onClickAbort(): void {
    if (isActionBusy.value || gitGraph.inProgressOp.value === null) {
      return;
    }
    actionDialog.value = {
      open: true,
      title: t("workspace.gitGraph.abortConfirmTitle"),
      description: t("workspace.gitGraph.abortConfirmDescription", {
        op: inProgressOpLabel(gitGraph.inProgressOp.value),
      }),
      confirmLabel: t("workspace.gitGraph.abortConfirmAction"),
      confirmTone: "destructive",
      busyAgents: activeBusyAgents.value,
      gitStderr: "",
      conflictedFiles: [],
      requestId: "",
      expandErrorByDefault: false,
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
      openSyncErrorDialog(action, error);
    }
  }

  function confirmIfBusyThenRun(action: SyncActionKind, run: () => Promise<void>): void {
    const busyAgents = activeBusyAgents.value;
    if (busyAgents.length > 0) {
      actionDialog.value = {
        open: true,
        title: t("workspace.gitGraph.busyAgentsTitle"),
        description: t("workspace.gitGraph.busyAgentsDescription", {
          action: actionDisplayName(action),
        }),
        confirmLabel: t("workspace.gitGraph.syncConfirm"),
        confirmTone: "primary",
        busyAgents,
        gitStderr: "",
        conflictedFiles: [],
        requestId: "",
        expandErrorByDefault: false,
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
    confirmIfBusyThenRun("push", () => executeSync("push", () => gitGraph.pushRemote()));
  }

  watch(
    () => [gitGraph.roomId.value, gitGraph.selectedRootId.value] as const,
    () => {
      abortPendingMutation();
      closeActionDialog();
      closeBranchDialog();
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

  if (getCurrentScope()) {
    onScopeDispose(() => {
      abortPendingMutation();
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
    contextTarget,
    contextLocalBranches,
    contextRemoteBranches,
    contextIsMergeCommit,
    contextCanMerge,
    effectiveConflictedFiles,
    showConflictBanner,
    isActionBusy,
    showUncommittedRow,
    filteredUncommittedFiles,
    detailLayout,
    effectiveDetailLayout,
    detailHeight,
    detailWidth,
    filtersExpanded,
    pathDraft,
    onClickFetch,
    onClickPull,
    onClickPush,
    onClickAbort,
    onClickRefresh,
    onConfirmActionDialog,
    onTableContextMenuCapture,
    onContextCheckout,
    onContextOpenCreateBranch,
    onSubmitCreateBranch,
    onContextDeleteBranch,
    onContextMerge,
    onContextCherryPick,
    onContextSelectForCompare,
    onContextCompareWithAnchor,
    onOpenConflictFile,
    onOpenConflictExternal,
    onCommitRowClick,
    onUncommittedRowClick,
    onJumpToHead,
    onTableScroll,
    onGraphKeydown,
    onApplyPathDraft,
    onClearPathFilter,
    onOpenCommitDiff,
    onOpenCommitFile,
    onOpenCompareDiff,
    onOpenUncommittedFileDiff,
    onOpenWorkingFile,
    onViewFileHistory,
    toggleDetailLayout,
    copyCommitSubject,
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
    min-width: 0;
    min-height: 0;
    overflow: hidden;
  }

  .ws-gg-body.is-layout-bottom {
    flex-direction: column;
  }

  .ws-gg-body.is-layout-right {
    flex-direction: row;
  }

  .ws-gg-main-pane {
    display: flex;
    flex: 1 1 0;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    overflow: hidden;
  }

  .ws-gg-detail-resizer {
    position: relative;
    flex-shrink: 0;
    background: hsl(var(--border));
    transition: background-color 120ms ease;
    user-select: none;
  }

  .ws-gg-detail-resizer.is-bottom {
    height: 4px;
    cursor: row-resize;
  }

  .ws-gg-detail-resizer.is-right {
    width: 4px;
    cursor: col-resize;
  }

  .ws-gg-detail-resizer:hover {
    background: hsl(var(--primary) / 0.65);
  }

  .ws-gg-detail-pane {
    display: flex;
    flex: 0 0 auto;
    min-width: 0;
    min-height: 0;
    overflow: hidden;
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

  .ws-gg-uncommitted-hint {
    margin: 0;
    padding: 6px 12px;
    border-bottom: 1px solid hsl(var(--border) / 0.7);
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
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
    text-overflow: ellipsis;
  }

  .ws-gg-ref-badge > span {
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
