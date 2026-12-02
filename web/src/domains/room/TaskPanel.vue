<template>
  <aside class="message-details" :aria-label="t('tasks.panel')">
    <header class="room-panel-heading message-details-heading">
      <h2 class="room-panel-title">{{ t("tasks.panel") }}</h2>
      <div class="detail-panel-actions">
        <button type="button" class="detail-action-link" @click="emit('close')">
          {{ t("sidebar.details") }}
        </button>
        <button
          type="button"
          class="icon-button detail-drawer-close"
          :aria-label="t('details.collapse')"
          @click="emit('collapse')"
        >
          <AppIcon name="close" />
        </button>
      </div>
    </header>
    <div class="tasks-body">
      <div class="task-actions">
        <AppButton :disabled="saving" @click="openDialog({ kind: 'create' })">{{
          t("tasks.create")
        }}</AppButton>
        <button
          type="button"
          class="detail-action-link"
          :disabled="!closedCount || saving"
          @click="openDialog({ kind: 'clear' })"
        >
          {{ t("tasks.clear") }}
        </button>
      </div>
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
      <label class="task-filter-member"
        >{{ t("tasks.assignee") }}
        <select v-model="assigneeFilter">
          <option value="all">{{ t("tasks.all") }}</option>
          <option value="none">{{ t("tasks.unassigned") }}</option>
          <option v-for="id in assigneeIds" :key="id" :value="id">{{ memberName(id) }}</option>
        </select>
      </label>
      <div v-if="loadError" role="alert" class="field-error">
        {{ translateMessage(loadError) }}
        <button class="detail-action-link" @click="refresh">{{ t("common.retry") }}</button>
      </div>
      <p v-if="writeError && !dialog" class="field-error" role="alert">
        {{ translateMessage(writeError) }}
      </p>
      <p v-if="loading && !tasks.length" role="status">{{ t("common.loading") }}</p>
      <p v-else-if="!loadError && !rows.length" class="task-meta">
        {{ tasks.length ? t("tasks.noMatches") : t("tasks.empty") }}
      </p>
      <ol class="task-tree">
        <li
          v-for="{ task, depth } in rows"
          :key="task.id"
          :style="{ marginInlineStart: `${Math.min(depth, 6) * 0.5}rem` }"
        >
          <div class="task-label">
            <span class="task-meta">T#{{ task.seq }}</span> {{ task.title }}
          </div>
          <div class="task-actions">
            <select
              class="task-state"
              :data-state="task.status"
              :value="task.status"
              :aria-label="t('tasks.changeStatus', { seq: task.seq })"
              :disabled="saving"
              @change="changeStatus(task, $event)"
            >
              <option v-for="state in taskStatuses" :key="state" :value="state">
                {{ t(`tasks.states.${state}`) }}
              </option>
            </select>
            <span class="task-meta">{{ memberName(task.assigneeMemberId) }}</span>
          </div>
          <div v-if="task.dependsOnTaskIds.length" class="task-tags">
            <span v-for="id in task.dependsOnTaskIds" :key="id" class="task-tag">{{
              t("tasks.dependsOn", { seq: byId.get(id)?.seq })
            }}</span>
            <span
              v-if="task.dependsOnTaskIds.some((id) => byId.get(id)?.status !== 'done')"
              class="task-pending"
              >{{ t("tasks.pendingDependencies") }}</span
            >
          </div>
          <div class="task-actions">
            <button
              type="button"
              class="detail-action-link"
              :disabled="saving"
              @click="openDialog({ kind: 'edit', task })"
            >
              {{ t("common.edit") }}
            </button>
            <button
              type="button"
              class="detail-action-link detail-delete-link"
              :disabled="saving"
              @click="openDialog({ kind: 'delete', task })"
            >
              {{ t("common.delete") }}
            </button>
          </div>
        </li>
      </ol>
    </div>
    <TaskEditDialog
      v-if="dialog?.kind === 'edit' || dialog?.kind === 'create'"
      :task="dialog.kind === 'edit' ? dialog.task : undefined"
      :tasks="tasks"
      :members="members"
      :saving="saving"
      :error="writeError"
      @close="closeDialog"
      @create="(request) => save((channel) => createTask(channel, request))"
      @update="(id, request) => save((channel) => updateTask(channel, id, request))"
    />
    <AppDialog
      v-if="dialog?.kind === 'clear' || dialog?.kind === 'delete'"
      :open="true"
      :busy="saving"
      :title="
        dialog.kind === 'delete'
          ? t('tasks.deleteTitle', { seq: dialog.task.seq })
          : t('tasks.clear')
      "
      initial-focus="#task-confirm-cancel"
      @close="closeDialog"
    >
      <div class="setup-form-content">
        <p>
          {{
            dialog.kind === "delete"
              ? t("tasks.deletePrompt", { title: dialog.task.title })
              : t("tasks.clearPrompt", { count: closedCount })
          }}
        </p>
        <p v-if="writeError" class="field-error" role="alert">{{ translateMessage(writeError) }}</p>
      </div>
      <footer class="dialog-actions">
        <AppButton
          id="task-confirm-cancel"
          variant="secondary"
          :disabled="saving"
          @click="closeDialog"
          >{{ t("common.cancel") }}</AppButton
        >
        <AppButton variant="warning" :loading="saving" @click="confirmRemoval">{{
          dialog.kind === "delete" ? t("common.delete") : t("tasks.clear")
        }}</AppButton>
      </footer>
    </AppDialog>
  </aside>
</template>

<script setup lang="ts">
  import { computed, onBeforeUnmount, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";

  import AppButton from "@/components/AppButton.vue";
  import AppDialog from "@/components/AppDialog.vue";
  import AppIcon from "@/components/AppIcon.vue";
  import TaskEditDialog from "@/domains/room/TaskEditDialog.vue";
  import { taskRows } from "@/domains/room/taskTree";
  import { translateMessage } from "@/i18n";
  import type { Member } from "@/services/roomApi";
  import {
    clearTasks,
    createTask,
    deleteTask,
    taskStatuses,
    updateTask,
    type Task,
    type TaskStatus,
  } from "@/services/taskApi";
  import { useChannelTasks } from "@/stores/tasks";
  import { useToastsStore } from "@/stores/toasts";

  type TaskDialog = { kind: "edit" | "delete"; task: Task } | { kind: "create" | "clear" };
  const props = defineProps<{ channelId: string; members: Member[]; revision: number }>();
  const emit = defineEmits<{ close: []; collapse: [] }>();
  const { t } = useI18n();
  const toasts = useToastsStore();
  const { tasks, loading, saving, loadError, writeError, refresh, mutate, dispose } =
    useChannelTasks(props.channelId);
  const dialog = ref<TaskDialog>();
  const statusFilter = ref<TaskStatus | "all">("all");
  const assigneeFilter = ref("all");
  const byId = computed(() => new Map(tasks.value.map((task) => [task.id, task])));
  const memberNames = computed(
    () => new Map(props.members.map((member) => [member.id, member.name])),
  );
  const assigneeIds = computed(() => [
    ...new Set([
      ...props.members.filter((member) => !member.deletedAt).map((member) => member.id),
      ...tasks.value.flatMap((task) => (task.assigneeMemberId ? [task.assigneeMemberId] : [])),
    ]),
  ]);
  const closedCount = computed(
    () =>
      tasks.value.filter((task) => task.status === "done" || task.status === "cancelled").length,
  );
  const ownerMatches = (task: Task) =>
    assigneeFilter.value === "all" || (task.assigneeMemberId ?? "none") === assigneeFilter.value;
  const filters = computed(() => {
    const owned = tasks.value.filter(ownerMatches);
    return [
      { value: "all" as const, label: t("tasks.all"), count: owned.length },
      ...taskStatuses.map((value) => ({
        value,
        label: t(`tasks.states.${value}`),
        count: owned.filter((task) => task.status === value).length,
      })),
    ];
  });
  const rows = computed(() =>
    taskRows(tasks.value).filter(
      ({ task }) =>
        ownerMatches(task) && (statusFilter.value === "all" || task.status === statusFilter.value),
    ),
  );

  function memberName(id: string | null): string {
    return id ? (memberNames.value.get(id) ?? id) : t("tasks.unassigned");
  }
  function openDialog(next: TaskDialog): void {
    writeError.value = undefined;
    dialog.value = next;
  }
  function closeDialog(): void {
    if (!saving.value) {
      dialog.value = undefined;
      writeError.value = undefined;
    }
  }
  async function save(operation: (channel: string) => Promise<unknown>): Promise<void> {
    if (await mutate(operation)) {
      closeDialog();
    }
  }
  function changeStatus(task: Task, event: Event): void {
    const select = event.target as HTMLSelectElement;
    const status = select.value as TaskStatus;
    select.value = task.status;
    void mutate((channel) => updateTask(channel, task.id, { status }));
  }
  async function confirmRemoval(): Promise<void> {
    const target = dialog.value;
    if (target?.kind === "delete") {
      await save((channel) => deleteTask(channel, target.task.id));
    }
    if (target?.kind === "clear") {
      let count = 0;
      if (
        await mutate(async (channel) => {
          count = await clearTasks(channel);
        })
      ) {
        closeDialog();
        toasts.success({ key: "tasks.cleared", params: { count } });
      }
    }
  }
  watch(() => props.revision, refresh, { immediate: true });
  watch(byId, (index) => {
    const target = dialog.value;
    if (target && "task" in target && !index.has(target.task.id)) {
      closeDialog();
    }
  });
  onBeforeUnmount(dispose);
</script>

<style scoped>
  .tasks-body {
    display: grid;
    align-content: start;
    gap: 12px;
    overflow: auto;
    padding: 12px;
  }
  .task-actions,
  .task-filters,
  .task-tags,
  .task-filter-member {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
  }
  .task-filters button,
  .task-tag,
  .task-state,
  .task-filter-member select {
    border-radius: 4px;
    padding: 2px 6px;
    background: hsl(var(--muted));
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
  }
  .task-filters [aria-pressed="true"],
  .task-state[data-state="in_progress"] {
    background: var(--selection-background);
    color: hsl(var(--primary));
  }
  .task-state[data-state="done"] {
    color: hsl(var(--success));
  }
  .task-state[data-state="blocked"],
  .task-pending {
    color: hsl(var(--warning));
  }
  .task-filter-member select {
    max-width: 100%;
  }
  .task-tree {
    display: grid;
    gap: 8px;
  }
  .task-tree li {
    display: grid;
    gap: 4px;
    padding: 6px 0 6px 8px;
    border-inline-start: 2px solid hsl(var(--border));
    overflow-wrap: anywhere;
  }
  .task-label {
    font-weight: 600;
  }
  .task-meta,
  .task-tags,
  .task-filter-member {
    font-size: var(--font-size-caption);
    color: hsl(var(--muted-foreground));
  }
</style>
