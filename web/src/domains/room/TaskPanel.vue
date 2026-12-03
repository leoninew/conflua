<template>
  <section class="task-workspace" :aria-label="t('tasks.panel')">
    <div class="task-filter-bar">
      <div class="task-filters">
        <button
          v-for="option in filters"
          :key="option.value"
          type="button"
          :aria-pressed="statusFilter === option.value"
          @click="statusFilter = option.value"
        >
          {{ option.label }} · {{ option.count }}
        </button>
      </div>
    </div>
    <div class="task-list">
      <div v-if="loadError" role="alert" class="field-error">
        {{ translateMessage(loadError) }}
        <button type="button" class="detail-action-link" @click="emit('refresh')">
          {{ t("common.retry") }}
        </button>
      </div>
      <p v-if="writeError" class="field-error" role="alert">{{ translateMessage(writeError) }}</p>
      <p v-if="loading && !tasks.length" role="status">{{ t("common.loading") }}</p>
      <p v-else-if="!loadError && !rows.length" class="task-meta">
        {{ tasks.length ? t("tasks.noMatches") : t("tasks.empty") }}
      </p>
      <ol class="task-tree">
        <li
          v-for="{ task, depth, hiddenParentId, hasChildren } in rows"
          :key="task.id"
          class="task-row"
          :class="{ 'is-active': task.id === selectedTaskId }"
          :style="{ marginInlineStart: `${Math.min(depth, 5) * 20}px` }"
          @click="emit('select', task.id)"
        >
          <button
            v-if="hasChildren"
            type="button"
            class="icon-button task-chevron"
            :aria-label="t('tasks.toggleChildren')"
            :aria-expanded="!collapsedIds.has(task.id)"
            @click.stop="toggleChildren(task.id)"
          >
            <AppIcon name="chevron" />
          </button>
          <span v-else class="task-chevron" aria-hidden="true" />
          <button
            type="button"
            class="task-row-label"
            :aria-current="task.id === selectedTaskId ? 'true' : undefined"
            :title="task.title"
            @click.stop="emit('select', task.id)"
          >
            <span class="task-seq">T{{ task.seq }}</span>
            <span class="task-title">{{ task.title }}</span>
          </button>
          <div class="task-row-meta">
            <span v-if="hiddenParentId" class="task-tag" :title="parentLabel(hiddenParentId)">
              {{ parentLabel(hiddenParentId) }}
            </span>
            <span
              v-for="id in task.dependsOnTaskIds"
              :key="id"
              class="task-tag task-dependency"
              :class="byId.get(id)?.status === 'done' ? 'task-done' : 'task-warning'"
              :title="dependencyTitle(id)"
            >
              ← T{{ byId.get(id)?.seq ?? id }}
            </span>
            <span
              v-if="task.assigneeMemberId"
              class="task-owner"
              :title="memberName(task.assigneeMemberId)"
            >
              {{ memberName(task.assigneeMemberId) }}
            </span>
          </div>
          <div class="task-status-col">
            <DropdownMenuRoot>
              <DropdownMenuTrigger as-child :disabled="saving">
                <button
                  type="button"
                  class="task-status-badge"
                  :data-status="task.status"
                  :aria-label="`${t('tasks.changeStatus', { seq: task.seq })} · ${t(`tasks.states.${task.status}`)}`"
                  :title="t('tasks.changeStatus', { seq: task.seq })"
                  @click.stop
                >
                  {{ t(`tasks.states.${task.status}`) }}
                </button>
              </DropdownMenuTrigger>
              <DropdownMenuPortal>
                <DropdownMenuContent class="app-select-content task-status-menu" :side-offset="4">
                  <DropdownMenuRadioGroup
                    :model-value="task.status"
                    @update:model-value="(status) => changeStatus(task, status)"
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
          </div>
          <div class="task-row-actions">
            <button
              v-for="action in rowActions"
              :key="action.icon"
              type="button"
              class="icon-button"
              :disabled="saving"
              :aria-label="t(action.label)"
              :title="t(action.label)"
              @click.stop="action.run(task)"
            >
              <AppIcon :name="action.icon" />
            </button>
          </div>
        </li>
      </ol>
    </div>
  </section>
</template>

<script setup lang="ts">
  import {
    DropdownMenuContent,
    DropdownMenuPortal,
    DropdownMenuRadioGroup,
    DropdownMenuRadioItem,
    DropdownMenuRoot,
    DropdownMenuTrigger,
  } from "reka-ui";
  import { computed, ref } from "vue";
  import { useI18n } from "vue-i18n";

  import AppIcon from "@/components/AppIcon.vue";
  import { taskRows } from "@/domains/room/taskTree";
  import { translateMessage, type MessageDescriptor } from "@/i18n";
  import type { Member } from "@/services/roomApi";
  import { taskStatuses, type Task, type TaskStatus } from "@/services/taskApi";

  const props = defineProps<{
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
    addSubtask: [parentId: string];
    edit: [task: Task];
    delete: [task: Task];
    updateStatus: [taskId: string, status: TaskStatus];
  }>();
  const { t } = useI18n();
  const statusFilter = ref<TaskStatus | "all">("all");
  const collapsedIds = ref(new Set<string>());
  const byId = computed(() => new Map(props.tasks.map((task) => [task.id, task])));
  const memberNames = computed(
    () => new Map(props.members.map((member) => [member.id, member.name])),
  );
  const filters = computed(() => [
    { value: "all" as const, label: t("tasks.all"), count: props.tasks.length },
    ...taskStatuses.map((value) => ({
      value,
      label: t(`tasks.states.${value}`),
      count: props.tasks.filter((task) => task.status === value).length,
    })),
  ]);
  const rows = computed(() =>
    taskRows(
      props.tasks,
      (task) => statusFilter.value === "all" || task.status === statusFilter.value,
      collapsedIds.value,
    ),
  );
  const rowActions = [
    { icon: "plus", label: "tasks.addSubtask", run: (task: Task) => emit("addSubtask", task.id) },
    { icon: "edit", label: "common.edit", run: (task: Task) => emit("edit", task) },
    { icon: "trash", label: "common.delete", run: (task: Task) => emit("delete", task) },
  ] as const;

  function memberName(id: string): string {
    return memberNames.value.get(id) ?? id;
  }

  function toggleChildren(id: string): void {
    if (!collapsedIds.value.delete(id)) {
      collapsedIds.value.add(id);
    }
  }

  function changeStatus(task: Task, status: unknown): void {
    const next = taskStatuses.find((choice) => choice === status);
    if (next && next !== task.status) {
      emit("updateStatus", task.id, next);
    }
  }

  function parentLabel(id: string): string {
    return t("tasks.belongsTo", { seq: byId.value.get(id)?.seq ?? id });
  }

  function dependencyTitle(id: string): string {
    const task = byId.value.get(id);
    if (!task) {
      return t("tasks.dependsOn", { seq: id });
    }
    return t("tasks.dependencyDetail", {
      seq: task.seq,
      title: task.title,
      status: t(`tasks.states.${task.status}`),
    });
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
    border-radius: 999px;
    color: hsl(var(--muted-foreground));
    white-space: nowrap;
  }
  .task-filters button:hover,
  .task-filters [aria-pressed="true"] {
    background: var(--selection-background);
    color: hsl(var(--primary));
  }
  .task-filter-bar,
  .task-meta,
  .task-seq,
  .task-row-meta {
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  .task-list {
    flex: 1 1 0;
    min-height: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
    padding: 4px 8px;
  }
  .task-list > p,
  .task-list > [role="alert"] {
    padding: 6px 8px;
  }
  .task-row {
    display: flex;
    align-items: center;
    gap: 6px;
    min-height: 42px;
    padding: 0 6px;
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
  }
  .task-chevron[aria-expanded="true"] svg {
    transform: rotate(90deg);
  }
  .task-row .icon-button svg {
    width: 14px;
    height: 14px;
  }
  .task-status-col {
    display: flex;
    flex: none;
    align-items: center;
    justify-content: center;
    min-width: 60px;
  }
  .task-status-badge {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 2px 4px;
    border-radius: 4px;
    background: transparent;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 500;
    white-space: nowrap;
    cursor: pointer;
    transition: opacity 150ms;
  }
  .task-status-badge:hover:not(:disabled) {
    opacity: 0.78;
  }
  .task-status-badge:disabled {
    opacity: 0.6;
    cursor: default;
  }
  .task-status-badge[data-status="in_progress"] {
    color: hsl(var(--primary));
  }
  .task-status-badge[data-status="blocked"],
  .task-warning {
    color: hsl(var(--warning));
  }
  .task-status-badge[data-status="done"],
  .task-done {
    color: hsl(var(--success));
  }
  .task-status-badge[data-status="cancelled"] {
    color: hsl(var(--muted-foreground) / 0.75);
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
  .task-row-meta {
    display: flex;
    align-items: center;
    gap: 4px;
    min-width: 0;
    max-width: 43%;
    color: hsl(var(--muted-foreground));
  }
  .task-tag {
    padding: 1px 5px;
    border-radius: 4px;
    background: hsl(var(--muted));
  }
  .task-tag.task-warning {
    background: hsl(var(--warning) / 0.09);
  }
  .task-tag.task-done {
    background: hsl(var(--success) / 0.09);
  }
  .task-owner {
    max-width: 8ch;
  }
  .task-row-actions {
    display: flex;
    flex: none;
    align-items: center;
  }
  .task-row button:focus-visible,
  .task-filters button:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: -2px;
  }
  @media (hover: hover) and (pointer: fine) {
    .task-row-actions {
      opacity: 0;
      transition: opacity 120ms ease;
    }
    .task-row:hover .task-row-actions,
    .task-row:focus-within .task-row-actions {
      opacity: 1;
    }
  }
  @container task-workspace (max-width: 420px) {
    .task-row {
      gap: 4px;
    }
    .task-row-meta {
      max-width: 25%;
    }
    .task-status-col {
      min-width: auto;
    }
    .task-row :is(.task-chevron, .icon-button) {
      width: 20px;
    }
  }
</style>
