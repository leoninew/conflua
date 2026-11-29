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
            :aria-describedby="errors.name ? 'edit-member-name-error' : undefined"
            autocomplete="off"
          />
          <p v-if="errors.name" id="edit-member-name-error" class="field-error">
            {{ translateMessage(errors.name) }}
          </p>
        </div>
        <MemberGroupSelect
          id="edit-member-group"
          v-model="groupId"
          :label="t('groups.label')"
          :groups="groups ?? []"
          :disabled="saving"
        />
        <div v-if="member?.sessionId" class="setup-field">
          <label for="edit-session-name">
            {{ t("forms.sessionName") }}
            <span v-if="canEditSessionName && originalSessionName" class="required-mark">*</span>
          </label>
          <AppTooltip :text="!canEditSessionName ? t('forms.sessionNameReadonly') : undefined">
            <div>
              <AppInput
                id="edit-session-name"
                v-model="sessionNameInput"
                :maxlength="canEditSessionName ? effectiveSessionNameMaxLength : undefined"
                :disabled="saving"
                :readonly="!canEditSessionName"
                :invalid="!!errors.sessionName"
                :clear-label="t('forms.clearSessionName')"
                :aria-describedby="errors.sessionName ? 'edit-session-name-error' : undefined"
                autocomplete="off"
              />
            </div>
          </AppTooltip>
          <p v-if="errors.sessionName" id="edit-session-name-error" class="field-error">
            {{ translateMessage(errors.sessionName) }}
          </p>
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
  import { computed, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";

  import AppButton from "@/components/AppButton.vue";
  import AppDialog from "@/components/AppDialog.vue";
  import AppInput from "@/components/AppInput.vue";
  import AppTooltip from "@/components/AppTooltip.vue";
  import MemberGroupSelect from "@/domains/room/MemberGroupSelect.vue";
  import {
    canEditMemberSessionName,
    validateMemberEditSubmission,
    validateMemberName,
    validateMemberSessionName,
    type LinkedMemberSession,
  } from "@/domains/room/memberDisplayName";
  import { translateMessage } from "@/i18n";
  import type { MessageDescriptor } from "@/i18n";
  import { normalizeSessionNameMaxLength } from "@/services/appInfoApi";
  import type { Member, MemberGroup, UpdateMember } from "@/services/roomApi";

  import "./member-session.css";

  const { t } = useI18n();
  const props = defineProps<{
    member?: Member;
    groups?: MemberGroup[];
    linkedSession?: LinkedMemberSession;
    sessionNameMaxLength?: number;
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
  const sessionName = ref("");
  const originalSessionName = ref("");
  const errors = ref<Record<string, MessageDescriptor>>({});

  const effectiveSessionNameMaxLength = computed(() =>
    normalizeSessionNameMaxLength(props.sessionNameMaxLength),
  );
  const canEditSessionName = computed(() =>
    canEditMemberSessionName(props.member, props.linkedSession),
  );
  const readonlySessionName = computed(
    () => props.linkedSession?.name?.trim() || t("forms.noSessionName"),
  );
  const sessionNameInput = computed({
    get: () => (canEditSessionName.value ? sessionName.value : readonlySessionName.value),
    set: (value: string) => {
      if (canEditSessionName.value) {
        sessionName.value = value;
      }
    },
  });

  watch(
    () => [props.member?.id, props.member?.sessionId] as const,
    () => {
      name.value = props.member?.name ?? "";
      originalGroupId.value = props.member?.groupId ?? null;
      groupId.value = originalGroupId.value;
      originalSessionName.value = (props.linkedSession?.name ?? "").trim();
      sessionName.value = originalSessionName.value;
      errors.value = {};
    },
    { immediate: true },
  );

  watch(
    () => [props.member?.name, props.member?.groupId] as const,
    ([nextName, nextGroupId], [prevName, prevGroupId]) => {
      if (!props.member || (nextName === prevName && nextGroupId === prevGroupId)) {
        return;
      }
      if (nextName !== undefined && name.value.trim() === (prevName ?? "").trim()) {
        name.value = nextName;
      }
      if (nextGroupId !== prevGroupId) {
        originalGroupId.value = nextGroupId ?? null;
        if (groupId.value === (prevGroupId ?? null)) {
          groupId.value = originalGroupId.value;
        }
      }
    },
  );

  watch(
    () => props.linkedSession?.name,
    (nextSessionName) => {
      const normalized = (nextSessionName ?? "").trim();
      if (sessionName.value.trim() === originalSessionName.value) {
        sessionName.value = normalized;
      }
      originalSessionName.value = normalized;
    },
  );

  watch(name, (value) => {
    if (!validateMemberName(value)) {
      delete errors.value.name;
    }
  });

  watch(sessionName, (value) => {
    if (
      !validateMemberSessionName(
        value,
        originalSessionName.value,
        canEditSessionName.value,
        effectiveSessionNameMaxLength.value,
      )
    ) {
      delete errors.value.sessionName;
    }
  });

  function submit(): void {
    if (!props.member || props.saving) {
      return;
    }
    const result = validateMemberEditSubmission({
      name: name.value,
      groupId: groupId.value,
      originalGroupId: originalGroupId.value,
      groups: props.groups,
      sessionName: sessionName.value,
      originalSessionName: originalSessionName.value,
      canEditSessionName: canEditSessionName.value,
      sessionNameMaxLength: effectiveSessionNameMaxLength.value,
    });
    errors.value = result.errors;
    if (!result.request) {
      return;
    }
    emit("save", props.member.id, result.request);
  }
</script>
