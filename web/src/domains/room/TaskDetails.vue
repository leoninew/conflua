<template>
  <aside class="message-details" :aria-label="t('tasks.details')">
    <header class="room-panel-heading message-details-heading">
      <h2 class="room-panel-title">{{ t("tasks.details") }}</h2>
      <div class="detail-panel-actions">
        <DropdownMenuRoot v-if="task && !readonly" :modal="false">
          <DropdownMenuTrigger as-child>
            <button
              type="button"
              class="icon-button detail-more-button"
              :disabled="saving"
              :aria-label="t('tasks.manage', { seq: task.seq })"
              :title="t('tasks.manage', { seq: task.seq })"
            >
              <AppIcon name="more" />
            </button>
          </DropdownMenuTrigger>
          <DropdownMenuPortal>
            <DropdownMenuContent
              class="room-switcher-menu"
              :aria-label="t('tasks.manage', { seq: task.seq })"
              side="bottom"
              align="end"
              :side-offset="4"
              :collision-padding="12"
            >
              <DropdownMenuItem
                class="room-menu-action"
                :disabled="saving"
                @select="emit('addSubtask', task.id)"
              >
                <AppIcon name="plus" />{{ t("tasks.newSubtask") }}
              </DropdownMenuItem>
              <DropdownMenuItem
                class="room-menu-action"
                :disabled="saving"
                @select="emit('edit', task)"
              >
                <AppIcon name="edit" />{{ t("common.edit") }}
              </DropdownMenuItem>
              <DropdownMenuItem
                class="room-menu-action room-menu-danger"
                :disabled="saving"
                @select="emit('delete', task)"
              >
                <AppIcon name="trash" />{{ t("common.delete") }}
              </DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenuPortal>
        </DropdownMenuRoot>
        <AppTooltip :text="closeButtonLabel" :shortcut="collapseShortcutKeys">
          <button
            type="button"
            class="icon-button detail-panel-close"
            :aria-label="closeButtonLabel"
            :aria-keyshortcuts="collapseAriaKeyshortcuts"
            @click="emit('collapse')"
          >
            <AppIcon name="close" />
          </button>
        </AppTooltip>
      </div>
    </header>
    <div class="message-details-content">
      <div v-if="!task" class="task-details-empty">
        <p class="detail-empty">
          {{ tasks.length ? t("tasks.selectHint") : t("tasks.empty") }}
        </p>
        <button
          v-if="!readonly"
          type="button"
          class="text-link text-link-caption task-create-action"
          :disabled="saving"
          @click="emit('create')"
        >
          {{ t("tasks.create") }}
        </button>
      </div>
      <template v-else>
        <section class="message-detail-section task-detail-header">
          <div class="task-detail-title-row">
            <span class="task-detail-seq">T{{ task.seq }}</span>
            <h3 class="task-detail-title">{{ task.title }}</h3>
          </div>
          <p v-if="writeError" class="field-error" role="alert">
            {{ translateMessage(writeError) }}
          </p>
        </section>

        <section class="message-detail-section">
          <dl class="detail-message-meta">
            <dt>{{ t("tasks.status") }}</dt>
            <dd class="task-detail-status">
              <span class="status-badge" :data-tone="taskStatusTone(task.status)">
                {{ t(`tasks.states.${task.status}`) }}
              </span>
            </dd>
            <dt>{{ t("tasks.assignee") }}</dt>
            <dd :class="{ 'detail-meta-muted': !task.assigneeMemberId }">
              {{
                task.assigneeMemberId ? memberName(task.assigneeMemberId) : t("tasks.unassigned")
              }}
            </dd>
            <template v-if="task.sourceMessageSeq !== null">
              <dt>{{ t("tasks.source") }}</dt>
              <dd>
                <button
                  type="button"
                  class="text-link text-link-caption"
                  :title="t('tasks.jumpToMessage', { seq: task.sourceMessageSeq })"
                  :aria-label="t('tasks.jumpToMessage', { seq: task.sourceMessageSeq })"
                  @click="emit('openSourceMessage', task.sourceMessageSeq)"
                >
                  #{{ task.sourceMessageSeq }}
                </button>
              </dd>
            </template>
            <dt>{{ t("tasks.creator") }}</dt>
            <dd :class="{ 'detail-meta-muted': !task.createdByMemberId }">
              {{ task.createdByMemberId ? memberName(task.createdByMemberId) : "-" }}
            </dd>
            <dt>{{ t("tasks.updatedAt") }}</dt>
            <dd>
              <time :datetime="task.updatedAt">{{ formatDateTime(task.updatedAt) }}</time>
            </dd>
          </dl>
        </section>

        <section v-if="dependencyItems.length" class="message-detail-section">
          <h3>{{ t("tasks.dependencies") }}</h3>
          <ul class="task-detail-dependencies" :aria-label="t('tasks.dependencies')">
            <li v-for="dep in dependencyItems" :key="dep.id" class="task-detail-dependency-item">
              <button
                type="button"
                class="task-detail-dependency-button"
                :disabled="!dep.task"
                :aria-label="dep.ariaLabel"
                :title="dep.ariaLabel"
                @click="selectDependency(dep.id)"
              >
                <span class="task-detail-dependency-seq">{{ dep.seqLabel }}</span>
                <span v-if="dep.title" class="task-detail-dependency-title">{{ dep.title }}</span>
                <span
                  v-if="dep.status"
                  class="status-badge task-detail-dependency-status"
                  :data-tone="taskStatusTone(dep.status)"
                >
                  {{ t(`tasks.states.${dep.status}`) }}
                </span>
              </button>
            </li>
          </ul>
        </section>

        <section v-if="task.note" class="message-detail-section">
          <h3>{{ t("tasks.note") }}</h3>
          <p class="task-detail-text" :class="{ 'task-detail-blocker': task.status === 'blocked' }">
            {{ task.note }}
          </p>
        </section>

        <section v-if="task.description" class="message-detail-section">
          <h3>{{ t("tasks.description") }}</h3>
          <p class="task-detail-text">{{ task.description }}</p>
        </section>
      </template>
    </div>
  </aside>
</template>

<script setup lang="ts">
  import {
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuPortal,
    DropdownMenuRoot,
    DropdownMenuTrigger,
  } from "reka-ui";
  import { computed, onBeforeUnmount, onMounted, ref } from "vue";
  import { useI18n } from "vue-i18n";

  import AppIcon from "@/components/AppIcon.vue";
  import AppTooltip from "@/components/AppTooltip.vue";
  import { useMemberDisplayName } from "@/domains/room/memberDisplayName";
  import { taskStatusTone } from "@/domains/room/taskStatusTone";
  import { translateMessage, type MessageDescriptor } from "@/i18n";
  import { isAndroidShell } from "@/services/capacitorShell";
  import { formatAriaKeyshortcuts, formatShortcutKeys } from "@/services/keyboardShortcuts";
  import type { Member } from "@/services/roomApi";
  import type { Task } from "@/services/taskApi";
  import { formatDateTime } from "@/utils/time";

  const props = defineProps<{
    readonly?: boolean;
    drawer?: boolean;
    task?: Task;
    tasks: Task[];
    members: Member[];
    saving: boolean;
    writeError?: MessageDescriptor;
    nameMaxLength?: number;
  }>();

  const emit = defineEmits<{
    collapse: [];
    openSourceMessage: [seq: number];
    selectTask: [taskId: string];
    addSubtask: [parentId: string];
    edit: [task: Task];
    delete: [task: Task];
    create: [];
  }>();

  const { t } = useI18n();
  const displayMemberName = useMemberDisplayName();
  const mobileQuery =
    typeof window !== "undefined" && typeof window.matchMedia === "function"
      ? window.matchMedia("(max-width: 720px)")
      : undefined;
  const mobile = ref(mobileQuery?.matches ?? false);
  const closeButtonLabel = computed(() =>
    props.drawer || mobile.value ? t("common.close") : t("sidebar.collapseRight"),
  );
  const desktopShortcutsEnabled = computed(() => !mobile.value && !isAndroidShell());
  const collapseShortcutKeys = computed(() =>
    desktopShortcutsEnabled.value ? formatShortcutKeys("toggle-right-panel") : [],
  );
  const collapseAriaKeyshortcuts = computed(() =>
    desktopShortcutsEnabled.value ? formatAriaKeyshortcuts("toggle-right-panel") : undefined,
  );

  function syncViewport(): void {
    mobile.value = mobileQuery?.matches ?? false;
  }

  onMounted(() => {
    syncViewport();
    mobileQuery?.addEventListener?.("change", syncViewport);
  });

  onBeforeUnmount(() => {
    mobileQuery?.removeEventListener?.("change", syncViewport);
  });

  const tasksById = computed(() => new Map(props.tasks.map((item) => [item.id, item])));
  const dependencyItems = computed(() =>
    (props.task?.dependsOnTaskIds ?? []).map((id) => {
      const dependency = tasksById.value.get(id);
      return {
        id,
        task: dependency,
        seqLabel: dependency ? `T${dependency.seq}` : `T${id}`,
        title: dependency?.title,
        status: dependency?.status,
        ariaLabel: dependency
          ? t("tasks.dependencyDetail", {
              seq: dependency.seq,
              title: dependency.title,
              status: t(`tasks.states.${dependency.status}`),
            })
          : t("tasks.dependsOn", { seq: id }),
      };
    }),
  );

  function selectDependency(taskId: string): void {
    if (tasksById.value.has(taskId)) {
      emit("selectTask", taskId);
    }
  }

  function memberName(memberId: string): string {
    return displayMemberName(
      props.members.find((member) => member.id === memberId),
      memberId,
    );
  }
</script>

<style scoped>
  .task-details-empty {
    display: grid;
    justify-items: start;
    gap: 8px;
  }
  .task-detail-header {
    display: grid;
    gap: 10px;
  }
  .task-detail-title-row {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    min-width: 0;
  }
  .task-detail-seq {
    display: inline-flex;
    flex-shrink: 0;
    align-items: center;
    margin-top: 1px;
    padding: 2px 7px;
    border-radius: 4px;
    background: hsl(var(--muted));
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 400;
    white-space: nowrap;
  }
  .task-detail-title {
    flex: 1;
    min-width: 0;
    margin: 0;
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 500;
    white-space: normal;
    overflow-wrap: anywhere;
  }
  .task-detail-status {
    display: inline-flex;
    align-items: center;
  }
  .task-detail-dependencies {
    display: grid;
    gap: 6px;
    margin: 8px 0 0;
    padding: 0;
    list-style: none;
  }
  .task-detail-dependency-item {
    min-width: 0;
  }
  .task-detail-dependency-button {
    display: flex;
    align-items: center;
    gap: 6px;
    width: 100%;
    min-width: 0;
    padding: 6px 8px;
    border: 1px solid hsl(var(--border) / 0.75);
    border-radius: var(--radius-xs);
    background: hsl(var(--muted) / 0.35);
    color: hsl(var(--foreground));
    text-align: start;
    cursor: pointer;
    transition:
      background-color 140ms ease,
      border-color 140ms ease;
  }
  .task-detail-dependency-button:hover:not(:disabled) {
    border-color: hsl(var(--primary) / 0.45);
    background: hsl(var(--muted) / 0.7);
  }
  .task-detail-dependency-button:disabled {
    opacity: 0.6;
    cursor: default;
  }
  .task-detail-dependency-seq {
    flex-shrink: 0;
    color: hsl(var(--muted-foreground));
    font-family: ui-monospace, monospace;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    white-space: nowrap;
  }
  .task-detail-dependency-title {
    flex: 1 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  .task-detail-dependency-status {
    flex-shrink: 0;
  }
  .task-detail-text {
    margin: 8px 0 0;
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    color: hsl(var(--foreground));
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .task-detail-blocker {
    border-inline-start: 3px solid hsl(var(--warning));
    border-radius: 0 6px 6px 0;
    padding: 8px 10px;
    background: hsl(var(--warning) / 0.1);
  }
  @media (max-width: 720px) {
    .task-create-action {
      display: none;
    }
  }
</style>
