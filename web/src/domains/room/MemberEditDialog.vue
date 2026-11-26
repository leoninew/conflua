<template>
  <AppDialog
    :open="!!member"
    :title="t('forms.editMember')"
    :busy="saving"
    content-class="member-session-dialog"
    initial-focus="#edit-member-name"
    @close="$emit('close')"
  >
    <form class="setup-form" novalidate @submit.prevent="submit">
      <div class="setup-form-content">
        <div class="setup-field">
          <label for="edit-member-name"
            >{{ t("forms.memberName") }} <span class="required-mark">*</span></label
          >
          <AppInput
            id="edit-member-name"
            v-model="name"
            :maxlength="80"
            :disabled="saving"
            :invalid="!!errors.name"
            :clear-label="t('forms.clearName')"
            aria-describedby="edit-member-name-error"
            autocomplete="off"
          />
          <p v-if="errors.name" id="edit-member-name-error" class="field-error">
            {{ translateMessage(errors.name) }}
          </p>
        </div>
        <MemberGroupSelect
          v-if="groups?.length || groupId !== null"
          id="edit-member-group"
          v-model="groupId"
          :label="t('groups.label')"
          :empty-label="t('groups.ungrouped')"
          :groups="groups ?? []"
          :disabled="saving"
        />
        <div v-if="member?.sessionId" class="setup-field">
          <p id="edit-member-session-label">{{ t("forms.linkedSession") }}</p>
          <ul class="session-candidate-list" aria-labelledby="edit-member-session-label">
            <li class="session-candidate">
              <span class="session-candidate-name" :title="linkedSession?.name">
                {{ linkedSession?.name ?? t("forms.noSessionName") }}
              </span>
              <span class="session-candidate-meta session-candidate-text" :title="member.sessionId">
                {{ member.sessionId }}
              </span>
            </li>
          </ul>
        </div>
        <p v-if="error" class="field-error" role="alert">{{ translateMessage(error) }}</p>
      </div>
      <footer class="dialog-actions">
        <AppButton variant="secondary" :disabled="saving" @click="$emit('close')">
          {{ t("common.cancel") }}
        </AppButton>
        <AppButton type="submit" :loading="saving" :loading-label="t('settings.saving')">
          {{ t("forms.saveMember") }}
        </AppButton>
      </footer>
    </form>
  </AppDialog>
</template>

<script setup lang="ts">
  import { translateMessage } from "@/i18n";
  import type { MessageDescriptor } from "@/i18n";
  import { ref, watch } from "vue";
  import { useI18n } from "vue-i18n";

  import AppButton from "@/components/AppButton.vue";
  import AppDialog from "@/components/AppDialog.vue";
  import AppInput from "@/components/AppInput.vue";
  import MemberGroupSelect from "@/domains/room/MemberGroupSelect.vue";
  import type { Member, MemberGroup, Session, UpdateMember } from "@/services/roomApi";

  import "./member-session.css";

  const { t } = useI18n();
  const props = defineProps<{
    member?: Member;
    groups?: MemberGroup[];
    linkedSession?: Pick<Session, "id" | "name">;
    saving: boolean;
    error: MessageDescriptor | null;
  }>();
  const emit = defineEmits<{
    close: [];
    save: [memberId: string, request: UpdateMember];
  }>();
  const name = ref("");
  const groupId = ref<string | null>(null);
  const originalGroupId = ref<string | null>(null);
  const errors = ref<Record<string, MessageDescriptor>>({});

  watch(
    () => props.member?.id,
    () => {
      name.value = props.member?.name ?? "";
      originalGroupId.value = props.member?.groupId ?? null;
      groupId.value = originalGroupId.value;
      errors.value = {};
    },
    { immediate: true },
  );
  watch(name, (value) => {
    if (value.trim()) {
      delete errors.value.name;
    }
  });

  function submit(): void {
    if (!props.member || props.saving) {
      return;
    }
    errors.value = {};
    if (!name.value.trim()) {
      errors.value.name = { key: "validation.name" };
    }
    const groupChanged = groupId.value !== originalGroupId.value;
    const invalidGroup =
      groupId.value !== null && !props.groups?.some(({ id }) => id === groupId.value);
    if (Object.keys(errors.value).length || (groupChanged && invalidGroup)) {
      return;
    }
    emit("save", props.member.id, {
      name: name.value.trim(),
      ...(groupChanged ? { groupId: groupId.value } : {}),
    });
  }
</script>
