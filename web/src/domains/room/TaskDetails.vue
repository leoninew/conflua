<template>
  <aside class="message-details" :aria-label="t('tasks.details')">
    <header class="room-panel-heading message-details-heading">
      <div class="detail-heading-title">
        <h2 class="room-panel-title">{{ t("tasks.details") }}</h2>
        <div v-if="task && !readonly" class="detail-heading-actions">
          <button
            type="button"
            class="detail-action-link"
            :disabled="saving"
            @click="emit('edit', task)"
          >
            {{ t("common.edit") }}
          </button>
          <button
            type="button"
            class="detail-action-link detail-delete-link"
            :disabled="saving"
            @click="emit('delete', task)"
          >
            {{ t("common.delete") }}
          </button>
        </div>
      </div>
      <div class="detail-panel-actions">
        <button
          type="button"
          class="icon-button"
          :aria-label="t('details.collapse')"
          :title="t('details.collapse')"
          @click="emit('collapse')"
        >
          <AppIcon name="close" />
        </button>
      </div>
    </header>
    <div class="message-details-content">
      <div v-if="!task" class="task-details-empty">
        <p class="detail-empty">
          {{ tasks.length ? t("tasks.selectHint") : t("tasks.empty") }}
        </p>
        <AppButton
          v-if="!readonly"
          class="task-create-action"
          :disabled="saving"
          @click="emit('create')"
        >
          {{ t("tasks.create") }}
        </AppButton>
      </div>
      <template v-else>
        <section class="message-detail-section task-detail-header">
          <div class="task-detail-title-row">
            <span class="task-detail-seq">T{{ task.seq }}</span>
            <h3 class="task-detail-title" :title="task.title">{{ displayTitle }}</h3>
          </div>
          <p v-if="writeError" class="field-error" role="alert">
            {{ translateMessage(writeError) }}
          </p>
        </section>

        <section class="message-detail-section">
          <dl class="detail-message-meta">
            <dt>{{ t("tasks.status") }}</dt>
            <dd class="task-detail-status">
              <span class="task-status-badge" :data-state="task.status">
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
                  class="detail-action-link"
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
  import { computed } from "vue";
  import { useI18n } from "vue-i18n";

  import AppButton from "@/components/AppButton.vue";
  import AppIcon from "@/components/AppIcon.vue";
  import { truncateMemberName, useMemberDisplayName } from "@/domains/room/memberDisplayName";
  import { translateMessage, type MessageDescriptor } from "@/i18n";
  import type { Member } from "@/services/roomApi";
  import type { Task } from "@/services/taskApi";
  import { formatDateTime } from "@/utils/time";

  const props = defineProps<{
    readonly?: boolean;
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
    edit: [task: Task];
    delete: [task: Task];
    create: [];
  }>();

  const { t } = useI18n();
  const displayMemberName = useMemberDisplayName();

  const displayTitle = computed(() =>
    props.task ? truncateMemberName(props.task.title, props.nameMaxLength) : "",
  );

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
    gap: 12px;
  }
  .task-detail-header {
    display: grid;
    gap: 10px;
  }
  .task-detail-title-row {
    display: flex;
    align-items: center;
    flex-wrap: nowrap;
    gap: 8px;
    min-width: 0;
  }
  .task-detail-seq {
    display: inline-flex;
    flex-shrink: 0;
    align-items: center;
    padding: 2px 7px;
    border-radius: 4px;
    background: hsl(var(--muted));
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 600;
    white-space: nowrap;
  }
  .task-detail-title {
    flex: 1;
    min-width: 0;
    margin: 0;
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 400;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .task-detail-status {
    display: inline-flex;
    align-items: center;
  }
  .task-status-badge {
    display: inline-flex;
    align-items: center;
    padding: 0;
    background: transparent;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 500;
    white-space: nowrap;
  }
  .task-status-badge[data-state="in_progress"] {
    color: hsl(var(--primary));
  }
  .task-status-badge[data-state="blocked"] {
    color: hsl(var(--warning));
  }
  .task-status-badge[data-state="done"] {
    color: hsl(var(--success));
  }
  .task-status-badge[data-state="cancelled"] {
    color: hsl(var(--muted-foreground) / 0.75);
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
