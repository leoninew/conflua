<template>
  <section class="task-workspace" :aria-label="t('tasks.panel')">
    <div class="task-filter-bar">
      <div
        ref="taskFilters"
        class="task-filters"
        :class="{
          'has-overflow-start': filtersOverflowStart,
          'has-overflow-end': filtersOverflowEnd,
        }"
        @scroll="syncFilterScrollFade"
      >
        <button
          v-for="option in filters"
          :key="option.value"
          type="button"
          :aria-pressed="statusFilter === option.value"
          @click="statusFilter = option.value"
        >
          {{ option.label }}
        </button>
      </div>
      <div class="task-view-switch" role="group" :aria-label="t('tasks.viewMode')">
        <button
          type="button"
          :aria-label="t('tasks.viewList')"
          :title="t('tasks.viewList')"
          :aria-pressed="viewMode === 'list'"
          @click="panelPreferences.setTaskView('list')"
        >
          <AppIcon name="list" />
          <span>{{ t("tasks.viewList") }}</span>
        </button>
        <button
          type="button"
          :aria-label="t('tasks.viewDag')"
          :title="t('tasks.viewDag')"
          :aria-pressed="viewMode === 'dag'"
          @click="panelPreferences.setTaskView('dag')"
        >
          <AppIcon name="network" />
          <span>{{ t("tasks.viewDag") }}</span>
        </button>
      </div>
    </div>
    <div v-if="viewMode === 'list'" ref="taskList" class="task-list">
      <div v-if="loadError" role="alert" class="field-error">
        {{ translateMessage(loadError) }}
        <button type="button" class="text-link text-link-caption" @click="emit('refresh')">
          {{ t("common.retry") }}
        </button>
      </div>
      <p v-if="writeError" class="field-error" role="alert">{{ translateMessage(writeError) }}</p>
      <p v-if="loading && !tasks.length" role="status">{{ t("common.loading") }}</p>
      <p v-else-if="!loadError && !rows.length" class="task-meta">
        {{ tasks.length ? t("tasks.noMatches") : t("tasks.empty") }}
      </p>
      <table v-if="rows.length" class="task-tree" role="table" :aria-label="t('tasks.panel')">
        <colgroup>
          <col class="task-title-col" />
          <col class="task-assignee-col" />
          <col class="task-status-col" />
          <col class="task-started-at-col" />
          <col class="task-elapsed-col" />
          <col class="task-dependencies-col" />
          <col v-if="!readonly" class="task-actions-col" />
        </colgroup>
        <thead role="rowgroup">
          <tr role="row">
            <th scope="col" role="columnheader">{{ t("tasks.title") }}</th>
            <th scope="col" role="columnheader">{{ t("tasks.assignee") }}</th>
            <th scope="col" role="columnheader">{{ t("tasks.status") }}</th>
            <th scope="col" role="columnheader">{{ t("tasks.startedAt") }}</th>
            <th scope="col" role="columnheader">{{ t("tasks.elapsed") }}</th>
            <th scope="col" role="columnheader">{{ t("tasks.dependencyColumn") }}</th>
            <th v-if="!readonly" scope="col" role="columnheader">{{ t("tasks.actions") }}</th>
          </tr>
        </thead>
        <tbody role="rowgroup">
          <tr
            v-for="row in rows"
            :key="row.task.id"
            class="task-row"
            role="row"
            :class="{ 'is-active': row.task.id === selectedTaskId }"
            @click="emit('select', row.task.id)"
            @contextmenu="handleRowContextMenu(row.task, $event)"
            @keydown="handleRowContextMenuKeydown(row.task, $event)"
          >
            <td class="task-title-cell" role="cell">
              <div
                class="task-name-cell"
                :style="{ paddingInlineStart: `min(${Math.min(row.depth, 5) * 20}px, 30%)` }"
              >
                <button
                  v-if="row.hasChildren"
                  type="button"
                  class="icon-button task-chevron"
                  :aria-label="t('tasks.toggleChildren')"
                  :aria-expanded="!collapsedIds.has(row.task.id)"
                  @click.stop="toggleChildren(row.task.id)"
                >
                  <AppIcon name="chevron" />
                </button>
                <span
                  v-else-if="!mobile"
                  class="task-chevron task-chevron-spacer"
                  aria-hidden="true"
                />
                <button
                  type="button"
                  class="task-row-label"
                  :data-task-id="row.task.id"
                  :aria-current="row.task.id === selectedTaskId ? 'true' : undefined"
                  :title="row.task.title"
                  @click.stop="emit('select', row.task.id)"
                >
                  <span class="task-seq">T{{ row.task.seq }}</span>
                  <span class="task-title">{{ row.task.title }}</span>
                </button>
                <span
                  v-if="row.parentTagLabel"
                  class="status-badge task-tag"
                  :title="row.parentTagLabel"
                >
                  {{ row.parentTagLabel }}
                </span>
              </div>
            </td>
            <td class="task-owner-cell" role="cell">
              <span class="task-owner" :title="row.assigneeTitle">{{ row.assigneeLabel }}</span>
            </td>
            <td role="cell">
              <span
                v-if="readonly"
                class="status-badge task-status-badge"
                :data-tone="row.statusTone"
                >{{ row.statusLabel }}</span
              >
              <DropdownMenuRoot
                v-else
                :open="statusMenuTaskId === row.task.id"
                @update:open="(open) => setStatusMenuOpen(row.task.id, open)"
              >
                <DropdownMenuTrigger as-child :disabled="saving">
                  <button
                    type="button"
                    class="status-badge task-status-badge"
                    :data-tone="row.statusTone"
                    :aria-label="`${t('tasks.changeStatus', { seq: row.task.seq })} · ${row.statusLabel}`"
                    :title="t('tasks.changeStatus', { seq: row.task.seq })"
                    @click.stop
                  >
                    {{ row.statusLabel }}
                  </button>
                </DropdownMenuTrigger>
                <DropdownMenuPortal>
                  <DropdownMenuContent class="app-select-content task-status-menu" :side-offset="4">
                    <DropdownMenuRadioGroup
                      :model-value="row.task.status"
                      @update:model-value="(status) => changeStatus(row.task, status)"
                    >
                      <DropdownMenuRadioItem
                        v-for="status in taskStatuses"
                        :key="status"
                        :value="status"
                        class="app-select-item"
                      >
                        {{ t(`tasks.states.${status}`) }}
                      </DropdownMenuRadioItem>
                    </DropdownMenuRadioGroup>
                  </DropdownMenuContent>
                </DropdownMenuPortal>
              </DropdownMenuRoot>
            </td>
            <td
              v-if="!mobile || row.hasStartedAt"
              class="task-meta task-started-at"
              :class="{ 'task-cell-empty': !row.hasStartedAt }"
              role="cell"
            >
              <time
                v-if="row.hasStartedAt && row.task.startedAt"
                :datetime="row.task.startedAt"
                :title="row.startedAtTitle"
                >{{ row.startedAt }}</time
              >
              <template v-else>—</template>
            </td>
            <td
              v-if="!mobile || row.hasElapsed"
              class="task-meta task-elapsed"
              :class="{ 'task-cell-empty': !row.hasElapsed }"
              role="cell"
            >
              {{ row.elapsed }}
            </td>
            <td
              v-if="!mobile || row.dependencies.length > 0"
              class="task-dependencies-cell"
              :class="{ 'task-cell-empty': row.dependencies.length === 0 }"
              role="cell"
            >
              <div v-if="row.dependencies.length" class="task-dependencies">
                <button
                  v-for="dep in row.dependencies"
                  :key="dep.id"
                  type="button"
                  class="status-badge task-tag"
                  :data-tone="dep.tone"
                  :title="dep.title"
                  :aria-label="dep.title"
                  :disabled="dep.disabled"
                  @click.stop="selectDependency(dep.id)"
                >
                  {{ dep.label }}
                </button>
              </div>
              <span v-else class="task-meta">—</span>
            </td>
            <td v-if="!readonly" class="task-actions-cell" role="cell">
              <div class="task-row-actions">
                <DropdownMenuRoot
                  :modal="false"
                  :open="openMenuTaskId === row.task.id"
                  @update:open="(open) => setActionMenuOpen(row.task.id, open)"
                >
                  <DropdownMenuTrigger as-child>
                    <button
                      type="button"
                      class="icon-button task-menu-button"
                      :disabled="saving"
                      :aria-label="t('tasks.manage', { seq: row.task.seq })"
                      :title="t('tasks.manage', { seq: row.task.seq })"
                      @click.stop
                    >
                      <AppIcon name="more" />
                    </button>
                  </DropdownMenuTrigger>
                  <DropdownMenuPortal>
                    <DropdownMenuContent
                      class="room-switcher-menu"
                      :aria-label="t('tasks.manage', { seq: row.task.seq })"
                      side="bottom"
                      align="end"
                      :side-offset="4"
                      :collision-padding="12"
                    >
                      <template
                        v-for="(entry, entryIndex) in dropdownActionsFor(row.task)"
                        :key="entry.kind === 'separator' ? `sep-${entryIndex}` : entry.key"
                      >
                        <DropdownMenuSeparator
                          v-if="entry.kind === 'separator'"
                          class="context-menu-separator"
                        />
                        <DropdownMenuItem
                          v-else
                          class="room-menu-action"
                          :class="{ 'room-menu-danger': entry.tone === 'destructive' }"
                          :disabled="entry.disabled"
                          @select="handleTaskDropdownAction(row.task, entry.key)"
                        >
                          <AppIcon :name="entry.icon" />{{ entry.label }}
                        </DropdownMenuItem>
                      </template>
                    </DropdownMenuContent>
                  </DropdownMenuPortal>
                </DropdownMenuRoot>
              </div>
            </td>
          </tr>
        </tbody>
      </table>
    </div>
    <div v-else class="task-dag-container">
      <div v-if="loadError || writeError" class="task-dag-alerts">
        <div v-if="loadError" role="alert" class="field-error">
          {{ translateMessage(loadError) }}
          <button type="button" class="text-link text-link-caption" @click="emit('refresh')">
            {{ t("common.retry") }}
          </button>
        </div>
        <p v-if="writeError" class="field-error" role="alert">{{ translateMessage(writeError) }}</p>
      </div>
      <div v-if="loading && !tasks.length" class="task-dag-empty" role="status">
        {{ t("common.loading") }}
      </div>
      <div v-else-if="!loadError && !tasks.length" class="task-dag-empty task-meta">
        {{ t("tasks.empty") }}
      </div>
      <TaskDagView
        v-else-if="tasks.length"
        :readonly="readonly"
        :saving="saving"
        :tasks="tasks"
        :selected-task-id="selectedTaskId"
        :members="members"
        :status-filter="statusFilter"
        @select="emit('select', $event)"
        @create="emit('create')"
        @add-subtask="emit('addSubtask', $event)"
        @edit="emit('edit', $event)"
        @delete="emit('delete', $event)"
        @update-status="(taskId, status) => emit('updateStatus', taskId, status)"
        @open-source-message="emit('openSourceMessage', $event)"
      />
    </div>
  </section>
</template>

<script setup lang="ts">
  import {
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuPortal,
    DropdownMenuRadioGroup,
    DropdownMenuRadioItem,
    DropdownMenuRoot,
    DropdownMenuSeparator,
    DropdownMenuTrigger,
  } from "reka-ui";
  import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";

  import AppIcon from "@/components/AppIcon.vue";
  import { useMemberDisplayName } from "@/domains/room/memberDisplayName";
  import {
    buildTaskContextMenuItems,
    buildTaskDropdownActions,
    copyTaskId,
    hasTaskSourceMessage,
    type TaskActionKey,
    type TaskMenuEntry,
  } from "@/domains/room/taskActions";
  import TaskDagView from "@/domains/room/TaskDagView.vue";
  import { formatTaskElapsed } from "@/domains/room/taskElapsed";
  import { taskStatusTone } from "@/domains/room/taskStatusTone";
  import { resolveCollapsedTaskIds, taskRows } from "@/domains/room/taskTree";
  import { translateMessage, type MessageDescriptor } from "@/i18n";
  import {
    onContextMenuOpen,
    openContextMenuFromEvent,
    openContextMenuFromKeyboard,
  } from "@/services/contextMenu";
  import type { Member } from "@/services/roomApi";
  import { taskStatuses, type Task, type TaskStatus } from "@/services/taskApi";
  import { usePanelPreferencesStore } from "@/stores/panelPreferences";
  import { useToastsStore } from "@/stores/toasts";
  import { formatCompactDateTime, formatDateTime } from "@/utils/time";

  const props = defineProps<{
    channelId?: string;
    readonly?: boolean;
    tasks: Task[];
    selectedTaskId?: string;
    members: Member[];
    loading: boolean;
    saving: boolean;
    loadError?: MessageDescriptor;
    writeError?: MessageDescriptor;
  }>();
  const emit = defineEmits<{
    select: [taskId: string];
    refresh: [];
    create: [];
    addSubtask: [parentId: string];
    edit: [task: Task];
    delete: [task: Task];
    updateStatus: [taskId: string, status: TaskStatus];
    openSourceMessage: [seq: number];
  }>();
  const { locale, t } = useI18n();
  const displayMemberName = useMemberDisplayName();
  const panelPreferences = usePanelPreferencesStore();
  const toasts = useToastsStore();
  const viewMode = computed(() => panelPreferences.taskView);
  const statusFilter = ref<TaskStatus | "all">("all");
  const openMenuTaskId = ref<string | null>(null);
  const statusMenuTaskId = ref<string | null>(null);
  const unsubscribeContextMenuOpen = onContextMenuOpen(() => {
    openMenuTaskId.value = null;
    statusMenuTaskId.value = null;
  });
  const taskFilters = ref<HTMLElement>();
  const filtersOverflowStart = ref(false);
  const filtersOverflowEnd = ref(false);
  let filterResizeObserver: ResizeObserver | undefined;
  const taskList = ref<HTMLElement>();
  const mobileQuery =
    typeof window !== "undefined" && typeof window.matchMedia === "function"
      ? window.matchMedia("(max-width: 720px)")
      : undefined;
  const mobile = ref(mobileQuery?.matches ?? false);
  const collapsedOverrides = ref(new Map<string, boolean>());
  const collapsedIds = computed(() =>
    resolveCollapsedTaskIds(props.tasks, mobile.value, collapsedOverrides.value),
  );
  function syncFilterScrollFade(): void {
    const el = taskFilters.value;
    if (!el) {
      return;
    }
    const maxScroll = Math.max(0, el.scrollWidth - el.clientWidth);
    filtersOverflowStart.value = maxScroll > 2 && el.scrollLeft > 2;
    filtersOverflowEnd.value = maxScroll > 2 && el.scrollLeft < maxScroll - 2;
  }
  function syncViewport(): void {
    if (mobileQuery) {
      mobile.value = mobileQuery.matches;
    }
    void nextTick(syncFilterScrollFade);
  }
  mobileQuery?.addEventListener("change", syncViewport);
  onMounted(() => {
    syncFilterScrollFade();
    if (typeof ResizeObserver !== "undefined" && taskFilters.value) {
      filterResizeObserver = new ResizeObserver(syncFilterScrollFade);
      filterResizeObserver.observe(taskFilters.value);
    }
  });
  watch(locale, () => {
    void nextTick(syncFilterScrollFade);
  });
  watch(
    () => props.channelId,
    (nextChannelId, prevChannelId) => {
      if (nextChannelId === prevChannelId) {
        return;
      }
      statusFilter.value = "all";
      collapsedOverrides.value = new Map();
      void nextTick(syncFilterScrollFade);
    },
  );
  onBeforeUnmount(() => {
    unsubscribeContextMenuOpen();
    mobileQuery?.removeEventListener("change", syncViewport);
    filterResizeObserver?.disconnect();
    filterResizeObserver = undefined;
  });
  const byId = computed(() => new Map(props.tasks.map((task) => [task.id, task])));
  const memberNames = computed(
    () => new Map(props.members.map((member) => [member.id, displayMemberName(member, member.id)])),
  );
  const filters = computed(() => [
    { value: "all" as const, label: t("tasks.all") },
    ...taskStatuses.map((value) => ({
      value,
      label: t(`tasks.states.${value}`),
    })),
  ]);
  const rows = computed(() => {
    const taskMap = byId.value;
    const names = memberNames.value;
    const currentLocale = locale.value;
    return taskRows(
      props.tasks,
      (task) => statusFilter.value === "all" || task.status === statusFilter.value,
      collapsedIds.value,
    ).map((row) => {
      const { task, hiddenParentId } = row;
      const assigneeTitle = task.assigneeMemberId
        ? (names.get(task.assigneeMemberId) ?? task.assigneeMemberId)
        : undefined;
      const startedAtRaw = task.startedAt;
      const hasStartedAt =
        typeof startedAtRaw === "string" &&
        startedAtRaw.trim().length > 0 &&
        Number.isFinite(Date.parse(startedAtRaw));
      const startedAt = hasStartedAt ? formatCompactDateTime(startedAtRaw) : "—";
      const startedAtTitle = hasStartedAt ? formatDateTime(startedAtRaw) : undefined;
      const elapsed = formatTaskElapsed(task, currentLocale);
      const dependencies = task.dependsOnTaskIds.map((id) => {
        const dep = taskMap.get(id);
        return {
          id,
          label: `T${dep?.seq ?? id}`,
          title: dep
            ? t("tasks.dependencyDetail", {
                seq: dep.seq,
                title: dep.title,
                status: t(`tasks.states.${dep.status}`),
              })
            : t("tasks.dependsOn", { seq: id }),
          tone: dep?.status === "done" ? "success" : "warning",
          disabled: !dep,
        };
      });
      return {
        ...row,
        assigneeTitle,
        assigneeLabel: assigneeTitle ?? t("tasks.unassigned"),
        statusTone: taskStatusTone(task.status),
        statusLabel: t(`tasks.states.${task.status}`),
        startedAt,
        startedAtTitle,
        hasStartedAt,
        elapsed,
        hasElapsed: elapsed !== "—",
        parentTagLabel: hiddenParentId
          ? t("tasks.belongsTo", { seq: taskMap.get(hiddenParentId)?.seq ?? hiddenParentId })
          : undefined,
        dependencies,
      };
    });
  });

  function toggleChildren(id: string): void {
    collapsedOverrides.value.set(id, !collapsedIds.value.has(id));
  }

  async function selectDependency(id: string): Promise<void> {
    const target = byId.value.get(id);
    if (!target) {
      return;
    }
    if (statusFilter.value !== "all" && statusFilter.value !== target.status) {
      statusFilter.value = "all";
    }
    const seen = new Set<string>([id]);
    let parentId = target.parentTaskId;
    while (parentId && !seen.has(parentId)) {
      seen.add(parentId);
      collapsedOverrides.value.set(parentId, false);
      parentId = byId.value.get(parentId)?.parentTaskId ?? null;
    }
    emit("select", id);
    await nextTick();
    const list = taskList.value;
    const label = Array.from(
      list?.querySelectorAll<HTMLButtonElement>(".task-row-label") ?? [],
    ).find((button) => button.dataset.taskId === id);
    if (!list || !label || !list.isConnected) {
      return;
    }
    const row = label.closest("tr");
    if (row) {
      const rowRect = row.getBoundingClientRect();
      const listRect = list.getBoundingClientRect();
      if (rowRect.top < listRect.top) {
        list.scrollTop += rowRect.top - listRect.top;
      } else if (rowRect.bottom > listRect.bottom) {
        list.scrollTop += rowRect.bottom - listRect.bottom;
      }
    }
    const labelRect = label.getBoundingClientRect();
    const listRect = list.getBoundingClientRect();
    if (labelRect.left < listRect.left) {
      list.scrollLeft += labelRect.left - listRect.left;
    } else if (labelRect.right > listRect.right) {
      list.scrollLeft += Math.min(labelRect.left - listRect.left, labelRect.right - listRect.right);
    }
    label.focus({ preventScroll: true });
  }

  function changeStatus(task: Task, status: unknown): void {
    const next = taskStatuses.find((choice) => choice === status);
    if (next && next !== task.status) {
      emit("updateStatus", task.id, next);
    }
  }

  function setStatusMenuOpen(taskId: string, open: boolean): void {
    if (open) {
      statusMenuTaskId.value = taskId;
    } else if (statusMenuTaskId.value === taskId) {
      statusMenuTaskId.value = null;
    }
  }

  function setActionMenuOpen(taskId: string, open: boolean): void {
    if (open) {
      openMenuTaskId.value = taskId;
    } else if (openMenuTaskId.value === taskId) {
      openMenuTaskId.value = null;
    }
  }

  function dropdownActionsFor(task: Task): TaskMenuEntry[] {
    return buildTaskDropdownActions({
      task,
      readonly: Boolean(props.readonly),
      saving: props.saving,
      translate: t,
    });
  }

  function handleTaskDropdownAction(task: Task, key: TaskActionKey): void {
    switch (key) {
      case "viewDetails":
        emit("select", task.id);
        break;
      case "addSubtask":
        emit("addSubtask", task.id);
        break;
      case "edit":
        emit("edit", task);
        break;
      case "openSourceMessage":
        if (hasTaskSourceMessage(task)) {
          emit("openSourceMessage", task.sourceMessageSeq!);
        }
        break;
      case "copyId":
        void copyTaskId(task, (seq) => {
          toasts.success({ key: "tasks.idCopied", params: { seq } });
        });
        break;
      case "delete":
        emit("delete", task);
        break;
    }
  }

  function buildRowContextMenuOptions(task: Task) {
    return {
      ariaLabel: t("tasks.manage", { seq: task.seq }),
      items: buildTaskContextMenuItems({
        task,
        readonly: Boolean(props.readonly),
        saving: props.saving,
        translate: t,
        onViewDetails: () => emit("select", task.id),
        onUpdateStatus: (status) => emit("updateStatus", task.id, status),
        onAddSubtask: () => emit("addSubtask", task.id),
        onEdit: () => emit("edit", task),
        onOpenSourceMessage: (seq) => emit("openSourceMessage", seq),
        onCopyId: () =>
          copyTaskId(task, (seq) => {
            toasts.success({ key: "tasks.idCopied", params: { seq } });
          }),
        onDelete: () => emit("delete", task),
      }),
    };
  }

  function handleRowContextMenu(task: Task, event: MouseEvent): void {
    // Do not select the row on right-click; only "View details" changes the selected task.
    openContextMenuFromEvent(event, buildRowContextMenuOptions(task));
  }

  function handleRowContextMenuKeydown(task: Task, event: KeyboardEvent): void {
    openContextMenuFromKeyboard(event, buildRowContextMenuOptions(task));
  }
</script>

<style scoped>
  .task-workspace {
    display: flex;
    flex: 1 1 0;
    flex-direction: column;
    min-height: 0;
    container: task-workspace / inline-size;
  }
  .task-filter-bar {
    display: flex;
    flex: none;
    align-items: center;
    gap: 8px;
    min-height: 36px;
    padding: 3px 12px;
    border-bottom: 1px solid hsl(var(--border));
  }
  .task-filters {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 4px;
    min-width: 0;
    overflow-x: auto;
    scrollbar-width: thin;
  }
  .task-filters button {
    flex: none;
    padding: 2px 7px;
    border-radius: var(--radius-xs);
    color: hsl(var(--muted-foreground));
    white-space: nowrap;
  }
  .task-filters button:hover,
  .task-filters [aria-pressed="true"] {
    background: var(--selection-background);
    color: hsl(var(--primary));
  }
  .task-view-switch {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: 2px;
    padding: 2px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--muted) / 0.6);
  }
  .task-view-switch button {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 8px;
    border-radius: 4px;
    color: hsl(var(--muted-foreground));
    white-space: nowrap;
    transition:
      background-color 140ms ease,
      color 140ms ease;
  }
  .task-view-switch button svg {
    width: 13px;
    height: 13px;
  }
  .task-view-switch button:hover {
    color: hsl(var(--foreground));
  }
  .task-view-switch button[aria-pressed="true"] {
    background: hsl(var(--card));
    color: hsl(var(--primary));
    box-shadow: var(--shadow-sm);
  }
  .task-dag-container {
    display: flex;
    flex: 1 1 0;
    flex-direction: column;
    min-height: 0;
    min-width: 0;
  }
  .task-dag-alerts {
    flex: none;
    padding: 6px 12px;
    border-bottom: 1px solid hsl(var(--border));
  }
  .task-dag-empty {
    padding: 12px 16px;
  }
  .task-filter-bar,
  .task-meta,
  .task-seq,
  .task-owner,
  .task-tag,
  .task-tree th {
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  .task-list {
    flex: 1 1 0;
    min-height: 0;
    overflow: auto;
    overscroll-behavior: contain;
    padding: 4px 8px;
  }
  .task-list > p,
  .task-list > [role="alert"] {
    padding: 6px 8px;
  }
  .task-tree {
    width: 100%;
    min-width: 45.5rem;
    table-layout: fixed;
    border-collapse: collapse;
  }
  .task-title-col {
    width: auto;
  }
  .task-assignee-col {
    width: 6.5rem;
  }
  .task-status-col {
    width: 6.25rem;
  }
  .task-started-at-col {
    width: 7.5rem;
  }
  .task-elapsed-col {
    width: 5rem;
  }
  .task-dependencies-col {
    width: 6.25rem;
  }
  .task-actions-col {
    width: 4.25rem;
  }
  .task-tree th,
  .task-tree td {
    padding: 4px 6px;
    text-align: start;
    vertical-align: middle;
  }
  .task-tree th {
    font-weight: 500;
    color: hsl(var(--muted-foreground));
    border-bottom: 1px solid hsl(var(--border));
    white-space: nowrap;
  }
  .task-title-cell {
    overflow: hidden;
  }
  .task-started-at,
  .task-elapsed {
    color: hsl(var(--muted-foreground));
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .task-name-cell {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }
  .task-row {
    height: 42px;
    border-inline-start: 1px solid hsl(var(--border));
    border-bottom: 1px solid hsl(var(--border) / 0.45);
    border-radius: 4px;
    cursor: pointer;
    transition: background 150ms;
  }
  .task-row:hover:not(.is-active) {
    background: hsl(var(--foreground) / 0.04);
  }
  .task-row.is-active {
    border-inline-start-color: transparent;
    border-radius: 0;
    background: var(--selection-background);
    box-shadow: inset 2px 0 0 hsl(var(--primary));
    color: hsl(var(--primary));
  }
  .task-row.is-active .task-seq,
  .task-row.is-active .task-title,
  .task-row.is-active .task-owner,
  .task-row.is-active .task-chevron {
    color: hsl(var(--primary));
  }
  .task-chevron,
  .task-row .icon-button {
    flex: none;
    width: 24px;
    height: 28px;
    transition: color 120ms ease;
  }
  .task-row .icon-button:is(:hover, :focus-visible, [data-state="open"]):not(:disabled) {
    background: transparent;
    color: hsl(var(--foreground));
  }
  .task-row.is-active .icon-button {
    color: hsl(var(--primary) / 0.72);
  }
  .task-row.is-active .icon-button:is(:hover, :focus-visible, [data-state="open"]):not(:disabled) {
    background: transparent;
    color: hsl(var(--primary));
  }
  .task-chevron[aria-expanded="true"] svg {
    transform: rotate(90deg);
  }
  .task-row .icon-button svg {
    width: 14px;
    height: 14px;
  }
  .task-status-badge {
    cursor: pointer;
    transition: opacity 150ms;
  }
  button.task-status-badge:hover:not(:disabled) {
    opacity: 0.78;
  }
  .task-status-badge:disabled {
    opacity: 0.6;
    cursor: default;
  }
  .task-status-menu {
    padding: 4px;
  }
  .task-status-menu [data-state="checked"] {
    color: hsl(var(--primary));
  }
  .task-row-label {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 6px;
    min-width: 0;
    text-align: start;
  }
  .task-seq {
    color: hsl(var(--muted-foreground));
    font-family: ui-monospace, monospace;
    white-space: nowrap;
  }
  .task-title,
  .task-tag,
  .task-owner {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .task-title {
    min-width: 0;
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
  }
  .task-dependencies {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px;
    min-width: 0;
    color: hsl(var(--muted-foreground));
  }
  .task-tag {
    display: inline-block;
    padding: 1px 5px;
  }
  button.task-tag:hover:not(:disabled) {
    text-decoration: underline;
  }
  .task-owner {
    display: block;
    color: hsl(var(--muted-foreground));
  }
  .task-row-actions {
    display: flex;
    flex: none;
    align-items: center;
  }
  .task-row button:focus-visible,
  .task-filters button:focus-visible,
  .task-view-switch button:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: -2px;
  }
  @media (width > 720px) and (hover: hover) and (pointer: fine) {
    .task-row-actions {
      opacity: 0;
      transition: opacity 120ms ease;
    }
    .task-row:hover .task-row-actions,
    .task-row:focus-within .task-row-actions,
    .task-row.is-active .task-row-actions {
      opacity: 1;
    }
  }
  @container task-workspace (max-width: 420px) {
    .task-row :is(.task-chevron, .icon-button) {
      width: 20px;
    }
  }
  @media (max-width: 720px) {
    .task-filter-bar {
      gap: 6px;
      padding: 4px 8px;
    }
    .task-filters {
      padding-inline-end: 20px;
      scroll-padding-inline: 16px;
      scrollbar-width: none;
      -webkit-overflow-scrolling: touch;
    }
    .task-filters.has-overflow-end:not(.has-overflow-start) {
      -webkit-mask-image: linear-gradient(
        to right,
        #000 0,
        #000 calc(100% - 24px),
        transparent 100%
      );
      mask-image: linear-gradient(to right, #000 0, #000 calc(100% - 24px), transparent 100%);
    }
    .task-filters.has-overflow-start.has-overflow-end {
      -webkit-mask-image: linear-gradient(
        to right,
        transparent 0,
        #000 16px,
        #000 calc(100% - 24px),
        transparent 100%
      );
      mask-image: linear-gradient(
        to right,
        transparent 0,
        #000 16px,
        #000 calc(100% - 24px),
        transparent 100%
      );
    }
    .task-filters.has-overflow-start:not(.has-overflow-end) {
      -webkit-mask-image: linear-gradient(to right, transparent 0, #000 16px, #000 100%);
      mask-image: linear-gradient(to right, transparent 0, #000 16px, #000 100%);
    }
    .task-filters::-webkit-scrollbar {
      display: none;
    }
    .task-filters button {
      min-height: 32px;
      padding: 4px 8px;
    }
    .task-view-switch button {
      justify-content: center;
      width: 32px;
      height: 32px;
      padding: 0;
    }
    .task-view-switch button svg {
      width: 15px;
      height: 15px;
    }
    .task-view-switch button span {
      display: none;
    }
    .task-tree,
    .task-tree tbody {
      display: block;
      min-width: 0;
    }
    .task-tree colgroup {
      display: none;
    }
    .task-tree thead {
      position: absolute;
      width: 1px;
      height: 1px;
      overflow: hidden;
      clip-path: inset(50%);
    }
    .task-row {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      column-gap: 8px;
      height: auto;
      padding: 4px 6px;
    }
    .task-tree td {
      min-width: 0;
      max-width: 100%;
      padding: 0;
    }
    .task-title-cell {
      flex: 0 0 100%;
    }
    .task-chevron-spacer,
    .task-cell-empty {
      display: none;
    }
    .task-name-cell .task-tag,
    .task-tree .task-owner-cell {
      max-width: 30%;
    }
    .task-dependencies-cell {
      flex: 1 1 48px;
    }
    .task-actions-cell {
      margin-inline-start: auto;
    }
    .task-dependencies .task-tag {
      max-width: 100%;
    }
    .task-row .task-chevron,
    .task-row .icon-button {
      width: 36px;
    }
    .task-row button {
      min-width: 36px;
      min-height: 36px;
    }
  }
</style>
