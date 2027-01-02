<template>
  <TaskEditDialog
    v-if="tasks.taskDialog.value?.kind === 'edit' || tasks.taskDialog.value?.kind === 'create'"
    :task="tasks.taskDialog.value.kind === 'edit' ? tasks.taskDialog.value.task : undefined"
    :initial-parent-task-id="
      tasks.taskDialog.value.kind === 'create' ? tasks.taskDialog.value.parentTaskId : undefined
    "
    :tasks="tasks.tasks.value"
    :members="orderedMembers"
    :saving="tasks.taskSaving.value"
    :error="tasks.taskWriteError.value"
    @close="tasks.closeTaskDialog"
    @create="tasks.submitCreateTask"
    @update="tasks.submitUpdateTask"
  />
  <AppDialog
    v-if="tasks.taskDialog.value?.kind === 'delete'"
    :open="true"
    :busy="tasks.taskSaving.value"
    :title="t('tasks.deleteTitle', { seq: tasks.taskDialog.value.task.seq })"
    initial-focus="#task-confirm-cancel"
    @close="tasks.closeTaskDialog"
  >
    <div class="setup-form">
      <div class="setup-form-content">
        <p>{{ t("tasks.deletePrompt", { title: tasks.taskDialog.value.task.title }) }}</p>
        <p v-if="tasks.taskWriteError.value" class="field-error" role="alert">
          {{ translateMessage(tasks.taskWriteError.value) }}
        </p>
      </div>
      <footer class="dialog-actions">
        <AppButton
          id="task-confirm-cancel"
          variant="secondary"
          :disabled="tasks.taskSaving.value"
          @click="tasks.closeTaskDialog"
        >
          {{ t("common.cancel") }}
        </AppButton>
        <AppButton
          variant="warning"
          :loading="tasks.taskSaving.value"
          @click="tasks.confirmTaskRemoval"
        >
          {{ t("common.delete") }}
        </AppButton>
      </footer>
    </div>
  </AppDialog>
  <AppDialog
    v-if="messageDelete.target.value"
    :open="true"
    :busy="messageDelete.deleting.value"
    :title="t('details.deleteMessageTitle', { seq: messageDelete.target.value.seq })"
    initial-focus="#message-confirm-cancel"
    @close="messageDelete.close"
  >
    <div class="setup-form">
      <div class="setup-form-content">
        <p>{{ t("details.deleteMessagePrompt") }}</p>
        <p v-if="messageDelete.error.value" class="field-error" role="alert">
          {{ translateMessage(messageDelete.error.value) }}
        </p>
      </div>
      <footer class="dialog-actions">
        <AppButton
          id="message-confirm-cancel"
          variant="secondary"
          :disabled="messageDelete.deleting.value"
          @click="messageDelete.close"
        >
          {{ t("common.cancel") }}
        </AppButton>
        <AppButton
          variant="warning"
          :loading="messageDelete.deleting.value"
          :loading-label="t('forms.deleting')"
          @click="messageDelete.confirm"
        >
          {{ t("common.delete") }}
        </AppButton>
      </footer>
    </div>
  </AppDialog>
  <ChannelCreateDialog
    :open="mutations.channelCreateOpen.value"
    :room-id="currentRoomId"
    :source-channel-id="currentChannelId"
    :prefill="mutations.channelCreatePrefill.value"
    @close="mutations.closeChannelCreate"
    @created="mutations.openCreatedChannel"
  />
  <ChannelEditDialog
    :channel="mutations.editingChannel.value"
    :saving="mutations.saving.value"
    :error="mutations.setupError.value"
    @close="mutations.closeChannelEdit"
    @save="mutations.saveChannel"
  />
  <ChannelArchiveDialog
    :channel="mutations.archiveTarget.value"
    :busy="mutations.archiving.value"
    :error="mutations.archiveError.value"
    :partial-result="mutations.archivePartial.value"
    @close="mutations.closeArchive"
    @confirm="mutations.archiveChannel"
  />
  <ChannelUnarchiveDialog
    v-if="mutations.restoreTarget.value"
    :key="mutations.restoreTarget.value.id"
    :channel="mutations.restoreTarget.value"
    @close="mutations.closeRestore"
    @restored="mutations.onRestored"
  />
  <RoomSetupDialog
    :mode="mutations.setupMode.value"
    :saving="mutations.saving.value"
    :error="mutations.setupError.value"
    :sessions="mutations.sessions.value"
    :sessions-loading="mutations.sessionsLoading.value"
    :sessions-error="mutations.sessionsError.value"
    :room-id="currentRoomId"
    :channel-id="currentChannelId"
    :groups="orderedGroups"
    :group-id="mutations.newMemberGroupId.value"
    :new-session-created="!!mutations.newMemberSessionId.value"
    @close="mutations.closeSetup"
    @create-member="mutations.saveNewMember"
    @reload-sessions="mutations.loadSessions"
  />
  <MemberEditDialog
    :member="mutations.editingMember.value"
    :linked-session="mutations.editingLinkedSession.value"
    :session-name-max-length="sessionNameMaxLength"
    :groups="orderedGroups"
    :current-channel-id="currentChannelId"
    :room="room"
    :working-path="workingPath"
    :channels="orderedActiveChannels"
    :saving="mutations.saving.value"
    :error="mutations.setupError.value"
    @close="mutations.closeMemberEdit"
    @save="mutations.saveMember"
  />
  <MemberGroupDialog
    :open="mutations.groupDialogOpen.value"
    :group="mutations.editingGroup.value"
    :default-parent-group-id="mutations.newGroupParentId.value"
    :groups="orderedGroups"
    :saving="mutations.saving.value"
    :error="mutations.setupError.value"
    @close="mutations.closeMemberGroup"
    @save="mutations.saveMemberGroup"
  />
  <RoomDeleteDialog
    :target="mutations.deleteTarget.value"
    :group-has-contents="mutations.deleteGroupHasContents.value"
    :channel-deletion-partial="mutations.channelDeletionPartial.value"
    :group-removal-partial="mutations.groupRemovalPartial.value"
    :room-id="currentRoomId"
    :channel-id="currentChannelId"
    :locked="mutations.deleteLocked.value"
    :member-deleted="mutations.memberDeleted.value"
    :saving="mutations.saving.value"
    :error="mutations.setupError.value"
    :session-bindings="mutations.deleteSessionBindings.value"
    :recovery-session-id="mutations.deleteRecoverySessionId.value"
    @close="mutations.closeDelete"
    @confirm="mutations.deleteNode"
  />
  <RoomClearDialog
    :channel="mutations.clearTarget.value"
    :saving="mutations.clearing.value"
    :error="mutations.clearError.value"
    @close="mutations.closeClear"
    @confirm="mutations.clearSelectedChannel"
  />
</template>

<script setup lang="ts">
  import { useI18n } from "vue-i18n";

  import AppButton from "@/components/AppButton.vue";
  import AppDialog from "@/components/AppDialog.vue";
  import ChannelArchiveDialog from "@/domains/channel/ChannelArchiveDialog.vue";
  import ChannelCreateDialog from "@/domains/channel/ChannelCreateDialog.vue";
  import ChannelEditDialog from "@/domains/channel/ChannelEditDialog.vue";
  import ChannelUnarchiveDialog from "@/domains/channel/ChannelUnarchiveDialog.vue";
  import MemberEditDialog from "@/domains/room/MemberEditDialog.vue";
  import MemberGroupDialog from "@/domains/room/MemberGroupDialog.vue";
  import RoomClearDialog from "@/domains/room/RoomClearDialog.vue";
  import RoomDeleteDialog from "@/domains/room/RoomDeleteDialog.vue";
  import RoomSetupDialog from "@/domains/room/RoomSetupDialog.vue";
  import TaskEditDialog from "@/domains/room/TaskEditDialog.vue";
  import type { useMessageDelete } from "@/domains/room/useMessageDelete";
  import type { useRoomResourceMutations } from "@/domains/room/useRoomResourceMutations";
  import type { useRoomTasks } from "@/domains/room/useRoomTasks";
  import { translateMessage } from "@/i18n";
  import type { Channel } from "@/services/channelApi";
  import type { Member, MemberGroup, Room } from "@/services/roomApi";

  defineProps<{
    currentRoomId?: string;
    currentChannelId?: string;
    room?: Pick<Room, "rawWorkspacePath" | "workspacePath">;
    workingPath?: string;
    orderedMembers: Member[];
    orderedGroups: MemberGroup[];
    orderedActiveChannels: Channel[];
    sessionNameMaxLength: number;
    tasks: ReturnType<typeof useRoomTasks>;
    mutations: ReturnType<typeof useRoomResourceMutations>;
    messageDelete: ReturnType<typeof useMessageDelete>;
  }>();

  const { t } = useI18n();
</script>
