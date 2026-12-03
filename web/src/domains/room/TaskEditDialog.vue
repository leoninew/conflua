<template>
  <AppDialog
    :open="true"
    :title="task ? t('tasks.edit', { seq: task.seq }) : t('tasks.create')"
    :busy="saving"
    content-class="task-edit-dialog"
    initial-focus="#task-title"
    @close="emit('close')"
  >
    <form class="setup-form" @submit.prevent="submit">
      <div class="setup-form-content">
        <div class="setup-field">
          <label for="task-title"
            >{{ t("tasks.title") }} <span class="required-mark">*</span></label
          >
          <AppInput
            id="task-title"
            v-model="title"
            :clear-label="t('tasks.clearField', { field: t('tasks.title') })"
            maxlength="200"
            :invalid="invalidTitle"
            :aria-describedby="invalidTitle ? 'task-title-error' : undefined"
            :disabled="saving"
            aria-required="true"
          />
          <p v-if="invalidTitle" id="task-title-error" class="field-error" role="alert">
            {{ t("tasks.titleRequired") }}
          </p>
        </div>
        <div class="setup-field">
          <label for="task-description">{{ t("tasks.description") }}</label>
          <AppInput
            id="task-description"
            v-model="description"
            multiline
            :rows="2"
            maxlength="4000"
            :disabled="saving"
            :clear-label="t('tasks.clearField', { field: t('tasks.description') })"
          />
        </div>
        <div class="task-edit-assignment">
          <AppSelect
            id="task-status"
            v-model="status"
            :label="t('tasks.status')"
            :placeholder="t('tasks.status')"
            :options="taskStatuses.map((value) => ({ value, label: t(`tasks.states.${value}`) }))"
            :disabled="saving"
          />
          <AppSelect
            id="task-assignee"
            v-model="assignee"
            :label="t('tasks.assignee')"
            :placeholder="t('tasks.unassigned')"
            :options="assigneeOptions"
            :disabled="saving"
          />
        </div>
        <AppSelect
          id="task-parent"
          v-model="parent"
          :label="t('tasks.parent')"
          :placeholder="t('tasks.noParent')"
          :options="parentOptions"
          :disabled="saving"
        />
        <AppSelect
          v-if="dependencyOptions.length || dependencies.length"
          id="task-dependencies"
          v-model="dependencies"
          :label="t('tasks.dependencies')"
          :placeholder="t('tasks.noDependencies')"
          :options="dependencyOptions"
          :disabled="saving"
        />
        <div class="setup-field">
          <label for="task-note">{{ t("tasks.note") }}</label>
          <AppInput
            id="task-note"
            v-model="note"
            multiline
            :rows="3"
            maxlength="2000"
            :disabled="saving"
            :clear-label="t('tasks.clearField', { field: t('tasks.note') })"
          />
        </div>
        <div v-if="!task" class="setup-field">
          <label for="task-source">{{ t("tasks.source") }}</label>
          <AppInput
            id="task-source"
            v-model="source"
            type="text"
            inputmode="numeric"
            :invalid="invalidSource"
            :aria-describedby="invalidSource ? 'task-source-error' : undefined"
            :clear-label="t('tasks.clearField', { field: t('tasks.source') })"
            :disabled="saving"
          />
          <p v-if="invalidSource" id="task-source-error" class="field-error" role="alert">
            {{ t("tasks.sourceInvalid") }}
          </p>
        </div>
        <p v-if="error" class="field-error" role="alert">{{ translateMessage(error) }}</p>
      </div>
      <footer class="dialog-actions">
        <AppButton variant="secondary" :disabled="saving" @click="emit('close')">{{
          t("common.cancel")
        }}</AppButton>
        <AppButton type="submit" :loading="saving">{{ t("tasks.save") }}</AppButton>
      </footer>
    </form>
  </AppDialog>
</template>

<script setup lang="ts">
  import { computed, ref } from "vue";
  import { useI18n } from "vue-i18n";

  import AppButton from "@/components/AppButton.vue";
  import AppDialog from "@/components/AppDialog.vue";
  import AppInput from "@/components/AppInput.vue";
  import AppSelect from "@/components/AppSelect.vue";
  import { useMemberDisplayName } from "@/domains/room/memberDisplayName";
  import { blockedChoices, taskRows } from "@/domains/room/taskTree";
  import { translateMessage, type MessageDescriptor } from "@/i18n";
  import type { Member } from "@/services/roomApi";
  import { taskStatuses, type CreateTask, type Task, type UpdateTask } from "@/services/taskApi";

  const props = defineProps<{
    task?: Task;
    initialParentTaskId?: string;
    tasks: Task[];
    members: Member[];
    saving: boolean;
    error?: MessageDescriptor;
  }>();
  const emit = defineEmits<{
    close: [];
    create: [request: CreateTask];
    update: [id: string, request: UpdateTask];
  }>();
  const { t } = useI18n();
  const displayMemberName = useMemberDisplayName();
  const original = props.task;
  const none = "none";
  const title = ref(original?.title ?? "");
  const description = ref(original?.description ?? "");
  const status = ref(original?.status ?? "todo");
  const assignee = ref(original?.assigneeMemberId ?? none);
  const parent = ref((original ? original.parentTaskId : props.initialParentTaskId) ?? none);
  const dependencies = ref([...(original?.dependsOnTaskIds ?? [])]);
  const note = ref(original?.note ?? "");
  const source = ref("");
  const attempted = ref(false);
  const invalidTitle = computed(() => attempted.value && !title.value.trim());
  const invalidSource = computed(
    () =>
      attempted.value &&
      !original &&
      !!source.value &&
      (!/^\d+$/.test(source.value) ||
        !Number.isSafeInteger(Number(source.value)) ||
        Number(source.value) < 1),
  );
  const parentOptions = computed(() => {
    const excluded = blockedChoices(props.tasks, original?.id, "parent");
    return [
      { value: none, label: t("tasks.noParent") },
      ...taskRows(props.tasks)
        .filter(({ task }) => !excluded.has(task.id))
        .map(({ task, depth }) => ({
          value: task.id,
          label: `T${task.seq} · ${task.title}`,
          depth,
        })),
    ];
  });
  const dependencyOptions = computed(() => {
    const excluded = blockedChoices(props.tasks, original?.id, "dependency");
    return props.tasks
      .filter((task) => !excluded.has(task.id))
      .map((task) => ({
        value: task.id,
        label: `T${task.seq} · ${task.title}`,
        tagLabel: `T${task.seq}`,
      }));
  });
  const assigneeOptions = computed(() => {
    const options = props.members
      .filter((member) => !member.deletedAt)
      .map((member) => ({
        value: member.id,
        label: displayMemberName(member, member.id),
        disabled: false,
      }));
    const id = original?.assigneeMemberId;
    if (id && !options.some((option) => option.value === id)) {
      options.push({
        value: id,
        label: displayMemberName(
          props.members.find((member) => member.id === id),
          id,
        ),
        disabled: true,
      });
    }
    return [{ value: none, label: t("tasks.unassigned") }, ...options];
  });

  function submit(): void {
    attempted.value = true;
    if (props.saving || invalidTitle.value || invalidSource.value) {
      return;
    }
    const assigneeMemberId = assignee.value === none ? null : assignee.value;
    const parentTaskId = parent.value === none ? null : parent.value;
    const trimmed = title.value.trim();
    const descriptionText = description.value.trim() ? description.value : null;
    const noteText = note.value.trim() ? note.value : null;
    if (!original) {
      emit("create", {
        title: trimmed,
        description: descriptionText,
        status: status.value,
        assigneeMemberId,
        parentTaskId,
        dependsOnTaskIds: dependencies.value,
        note: noteText,
        sourceMessageSeq: source.value ? Number(source.value) : null,
      });
      return;
    }
    const patch: UpdateTask = {};
    if (trimmed !== original.title) {
      patch.title = trimmed;
    }
    if (descriptionText !== original.description) {
      patch.description = descriptionText;
    }
    if (noteText !== original.note) {
      patch.note = noteText;
    }
    if (status.value !== original.status) {
      patch.status = status.value;
    }
    if (assigneeMemberId !== original.assigneeMemberId) {
      if (assigneeMemberId) {
        patch.assigneeMemberId = assigneeMemberId;
      } else {
        patch.clearAssignee = true;
      }
    }
    if (parentTaskId !== original.parentTaskId) {
      if (parentTaskId) {
        patch.parentTaskId = parentTaskId;
      } else {
        patch.clearParent = true;
      }
    }
    if (JSON.stringify(dependencies.value) !== JSON.stringify(original.dependsOnTaskIds)) {
      patch.dependsOnTaskIds = dependencies.value;
    }
    if (Object.keys(patch).length) {
      emit("update", original.id, patch);
    } else {
      emit("close");
    }
  }
</script>

<style scoped>
  :global(.app-dialog.task-edit-dialog) {
    width: min(720px, calc(100vw - 32px));
  }

  .task-edit-assignment {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 18px;
  }

  :deep(#task-description),
  :deep(#task-note) {
    min-height: 0;
  }

  @media (min-width: 600px) {
    .task-edit-assignment {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
  }
</style>
