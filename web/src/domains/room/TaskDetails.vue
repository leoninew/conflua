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
        <AppTooltip :text="t('sidebar.collapseRight')" :shortcut="collapseShortcutKeys">
          <button
            type="button"
            class="icon-button detail-panel-close"
            :aria-label="t('sidebar.collapseRight')"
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
          class="detail-action-link task-create-action"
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
  import { truncateMemberName, useMemberDisplayName } from "@/domains/room/memberDisplayName";
  import { taskStatusTone } from "@/domains/room/taskStatusTone";
  import { translateMessage, type MessageDescriptor } from "@/i18n";
  import { isAndroidShell } from "@/services/capacitorShell";
  import { formatAriaKeyshortcuts, formatShortcutKeys } from "@/services/keyboardShortcuts";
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
    gap: 8px;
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
    font-weight: 400;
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
