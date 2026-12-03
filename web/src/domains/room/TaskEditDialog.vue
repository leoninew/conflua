<template>
  <AppDialog
    :open="true"
    :title="task ? t('tasks.edit', { seq: task.seq }) : t('tasks.create')"
    :busy="saving"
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
            maxlength="4000"
            :disabled="saving"
            :clear-label="t('tasks.clearField', { field: t('tasks.description') })"
          />
        </div>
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
        <AppSelect
          id="task-parent"
          v-model="parent"
          :label="t('tasks.parent')"
          :placeholder="t('tasks.noParent')"
          :options="parentOptions"
          :disabled="saving"
        />
        <fieldset v-if="dependencyOptions.length" class="setup-field">
          <legend>{{ t("tasks.dependencies") }}</legend>
          <AppCheckboxGroup
            v-model="dependencies"
            :aria-label="t('tasks.dependencies')"
            :disabled="saving"
            class="task-dependency-options"
          >
            <AppCheckbox v-for="option in dependencyOptions" :key="option.id" :value="option.id">
              T{{ option.seq }} · {{ option.title }} · {{ t(`tasks.states.${option.status}`) }}
            </AppCheckbox>
          </AppCheckboxGroup>
        </fieldset>
        <div class="setup-field">
          <label for="task-note">{{ t("tasks.note") }}</label>
          <AppInput
            id="task-note"
            v-model="note"
            multiline
            maxlength="2000"
            :disabled="saving"
            :clear-label="t('tasks.clearField', { field: t('tasks.note') })"
          />
        </div>
        <div class="setup-field">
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
  import AppCheckbox from "@/components/AppCheckbox.vue";
  import AppCheckboxGroup from "@/components/AppCheckboxGroup.vue";
  import AppDialog from "@/components/AppDialog.vue";
  import AppInput from "@/components/AppInput.vue";
  import AppSelect from "@/components/AppSelect.vue";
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
  const original = props.task;
  const none = "none";
  const title = ref(original?.title ?? "");
  const description = ref(original?.description ?? "");
  const status = ref(original?.status ?? "todo");
  const assignee = ref(original?.assigneeMemberId ?? none);
  const parent = ref((original ? original.parentTaskId : props.initialParentTaskId) ?? none);
  const dependencies = ref([...(original?.dependsOnTaskIds ?? [])]);
  const note = ref(original?.note ?? "");
  const source = ref(original?.sourceMessageSeq?.toString() ?? "");
  const attempted = ref(false);
  const invalidTitle = computed(() => attempted.value && !title.value.trim());
  const invalidSource = computed(
    () =>
      attempted.value &&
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
    return props.tasks.filter((task) => !excluded.has(task.id));
  });
  const assigneeOptions = computed(() => {
    const options = props.members
      .filter((member) => !member.deletedAt)
      .map((member) => ({ value: member.id, label: member.name, disabled: false }));
    const id = original?.assigneeMemberId;
    if (id && !options.some((option) => option.value === id)) {
      options.push({
        value: id,
        label: props.members.find((member) => member.id === id)?.name ?? id,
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
    const sourceMessageSeq = source.value ? Number(source.value) : null;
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
        sourceMessageSeq,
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
    if (sourceMessageSeq !== original.sourceMessageSeq) {
      patch.sourceMessageSeq = sourceMessageSeq;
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
  .task-dependency-options {
    max-height: 10rem;
    overflow: auto;
  }
</style>
