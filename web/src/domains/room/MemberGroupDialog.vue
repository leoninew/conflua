<template>
  <AppDialog
    :open="open"
    :title="group ? t('groups.edit') : t('groups.create')"
    :busy="saving"
    initial-focus="#member-group-name"
    @close="$emit('close')"
  >
    <form class="setup-form" novalidate @submit.prevent="submit">
      <div class="setup-form-content">
        <div class="setup-field">
          <label for="member-group-name"
            >{{ t("groups.name") }} <span class="required-mark">*</span></label
          >
          <AppInput
            id="member-group-name"
            v-model="name"
            :maxlength="80"
            :disabled="saving"
            :invalid="!!errors.name"
            :clear-label="t('forms.clearName')"
            aria-describedby="member-group-name-error"
          />
          <p v-if="errors.name" id="member-group-name-error" class="field-error">
            {{ t("validation.name") }}
          </p>
        </div>
        <MemberGroupSelect
          id="member-group-parent"
          v-model="parentGroupId"
          :label="t('groups.parent')"
          :groups="parentGroups"
          :disabled="saving"
        />
        <p v-if="error" class="field-error" role="alert">{{ translateMessage(error) }}</p>
      </div>
      <footer class="dialog-actions">
        <AppButton variant="secondary" :disabled="saving" @click="$emit('close')">
          {{ t("common.cancel") }}
        </AppButton>
        <AppButton type="submit" :loading="saving" :loading-label="t('settings.saving')">
          {{ t("settings.save") }}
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
  import MemberGroupSelect from "@/domains/room/MemberGroupSelect.vue";
  import { availableParentGroups } from "@/domains/room/memberTree";
  import { translateMessage } from "@/i18n";
  import type { MessageDescriptor } from "@/i18n";
  import type { MemberGroup, SaveMemberGroup } from "@/services/roomApi";

  const props = defineProps<{
    open: boolean;
    group?: MemberGroup;
    defaultParentGroupId?: string | null;
    groups: MemberGroup[];
    saving: boolean;
    error: MessageDescriptor | null;
  }>();
  const emit = defineEmits<{
    close: [];
    save: [groupId: string | undefined, request: SaveMemberGroup];
  }>();
  const { t } = useI18n();
  const name = ref("");
  const parentGroupId = ref<string | null>(null);
  const errors = ref<{ name?: boolean }>({});
  const parentGroups = computed(() => availableParentGroups(props.groups, props.group?.id));

  watch(
    () => [props.open, props.group?.id, props.defaultParentGroupId] as const,
    () => {
      const initialParentId = props.group
        ? (props.group.parentGroupId ?? null)
        : (props.defaultParentGroupId ?? null);
      name.value = props.group?.name ?? "";
      parentGroupId.value =
        initialParentId !== null && parentGroups.value.some(({ id }) => id === initialParentId)
          ? initialParentId
          : null;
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
    if (!props.open || props.saving) {
      return;
    }
    errors.value = {};
    if (!name.value.trim()) {
      errors.value.name = true;
      return;
    }
    const parentChanged = parentGroupId.value !== (props.group?.parentGroupId ?? null);
    if (
      parentChanged &&
      parentGroupId.value !== null &&
      !parentGroups.value.some(({ id }) => id === parentGroupId.value)
    ) {
      return;
    }
    emit("save", props.group?.id, {
      name: name.value.trim(),
      ...(parentChanged ? { parentGroupId: parentGroupId.value } : {}),
    });
  }
</script>
