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
        <div v-if="displayWorkingPath" class="setup-field">
          <span id="edit-member-working-path-label" class="member-field-label">
            {{ t("forms.currentDirectory") }}
          </span>
          <div
            class="member-working-path"
            :title="displayWorkingPath"
            aria-labelledby="edit-member-working-path-label"
          >
            {{ displayWorkingPath }}
          </div>
        </div>
        <AppSelect
          v-if="currentChannelId"
          id="edit-member-channel"
          v-model="targetChannelId"
          :label="t('forms.targetChannel')"
          :placeholder="t('forms.targetChannel')"
          :options="channelOptions"
          :disabled="saving || !hasOtherMigratableChannels"
          :invalid="!!errors.targetChannelId"
          :described-by="channelDescribedBy"
        >
          <p v-if="errors.targetChannelId" id="edit-member-channel-error" class="field-error">
            {{ translateMessage(errors.targetChannelId) }}
          </p>
          <p
            v-else-if="!hasOtherMigratableChannels"
            id="edit-member-channel-hint"
            class="field-hint"
          >
            {{ t("forms.noOtherMigratableChannels") }}
          </p>
        </AppSelect>
        <div class="member-group-field">
          <MemberGroupSelect
            id="edit-member-group"
            v-model="groupId"
            :label="t('groups.label')"
            :groups="groups ?? []"
            :disabled="saving || isMigrating"
          />
          <p v-if="isMigrating" id="edit-member-group-hint" class="field-hint">
            {{ t("forms.migrateGroupHint") }}
          </p>
        </div>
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
        <div v-if="member?.kind === 'agent' && member?.sessionId" class="setup-field">
          <span id="edit-member-hosting-mode-label" class="member-field-label">
            {{ t("forms.hostingMode") }}
          </span>
          <RadioGroupRoot
            v-model="hostingMode"
            class="member-runtime-options"
            orientation="horizontal"
            aria-labelledby="edit-member-hosting-mode-label"
            aria-describedby="edit-member-hosting-mode-hint"
            :disabled="saving"
          >
            <RadioGroupItem value="managed" class="member-runtime-option">
              <AppIcon name="plug" class="runtime-option-icon" />
              {{ t("forms.hostingModeManaged") }}
            </RadioGroupItem>
            <RadioGroupItem
              value="external"
              class="member-runtime-option"
              :disabled="cannotSwitchToExternal"
            >
              <AppIcon name="external-link" class="runtime-option-icon" />
              {{ t("forms.hostingModeExternal") }}
            </RadioGroupItem>
          </RadioGroupRoot>
          <p id="edit-member-hosting-mode-hint" class="field-hint">
            {{ hostingModeHint }}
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
  import { RadioGroupItem, RadioGroupRoot } from "reka-ui";
  import { computed, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";

  import AppButton from "@/components/AppButton.vue";
  import AppDialog from "@/components/AppDialog.vue";
  import AppIcon from "@/components/AppIcon.vue";
  import AppInput from "@/components/AppInput.vue";
  import AppSelect, { type AppSelectOption } from "@/components/AppSelect.vue";
  import AppTooltip from "@/components/AppTooltip.vue";
  import MemberGroupSelect from "@/domains/room/MemberGroupSelect.vue";
  import {
    canEditMemberSessionName,
    filterMigratableChannels,
    validateMemberEditSubmission,
    validateMemberName,
    validateMemberSessionName,
    type LinkedMemberSession,
  } from "@/domains/room/memberDisplayName";
  import { resolveMemberHostingMode } from "@/domains/room/memberStatusHint";
  import { resolveChannelDisplayWorkingPath } from "@/domains/room/projectDisplay";
  import { translateMessage } from "@/i18n";
  import type { MessageDescriptor } from "@/i18n";
  import { normalizeSessionNameMaxLength } from "@/services/appInfoApi";
  import type { Channel } from "@/services/channelApi";
  import type {
    Member,
    MemberGroup,
    MemberHostingMode,
    Room,
    UpdateMember,
  } from "@/services/roomApi";

  import "./member-session.css";

  const { t } = useI18n();
  const props = defineProps<{
    member?: Member;
    groups?: MemberGroup[];
    linkedSession?: LinkedMemberSession;
    sessionNameMaxLength?: number;
    currentChannelId?: string;
    room?: Pick<Room, "rawWorkspacePath" | "workspacePath">;
    workingPath?: string;
    channels?: Channel[];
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
  const savedGroupDraft = ref<string | null>(null);
  const targetChannelId = ref("");
  const sessionName = ref("");
  const originalSessionName = ref("");
  const hostingMode = ref<MemberHostingMode>("managed");
  const originalHostingMode = ref<MemberHostingMode>("managed");
  const errors = ref<Record<string, MessageDescriptor>>({});

  const cannotSwitchToExternal = computed(
    () => originalHostingMode.value === "managed" && props.member?.presence === "busy",
  );

  const hostingModeHint = computed(() => {
    if (cannotSwitchToExternal.value) {
      return t("forms.hostingModeBusyHint");
    }
    return hostingMode.value === "external"
      ? t("forms.hostingModeExternalHint")
      : t("forms.hostingModeManagedHint");
  });

  const displayWorkingPath = computed(() => {
    const currentChannel = props.currentChannelId
      ? props.channels?.find((channel) => channel.id === props.currentChannelId)
      : undefined;
    return resolveChannelDisplayWorkingPath({
      room: props.room,
      channel: currentChannel,
      snapshotWorkingPath: props.workingPath,
    });
  });

  const migratableChannels = computed(() =>
    filterMigratableChannels({
      channels: props.channels ?? [],
      currentChannelId: props.currentChannelId,
      currentWorkingPath: displayWorkingPath.value,
    }),
  );

  const channelOptions = computed<AppSelectOption[]>(() => {
    const options = migratableChannels.value.map((channel) => ({
      value: channel.id,
      label: channel.isDefault ? t("channel.default") : channel.name,
    }));
    if (
      props.currentChannelId &&
      !options.some((option) => option.value === props.currentChannelId)
    ) {
      options.unshift({
        value: props.currentChannelId,
        label: t("channel.default"),
      });
    }
    return options;
  });

  const hasOtherMigratableChannels = computed(() =>
    Boolean(
      props.currentChannelId &&
      migratableChannels.value.some((channel) => channel.id !== props.currentChannelId),
    ),
  );

  const isMigrating = computed(() =>
    Boolean(
      props.currentChannelId &&
      targetChannelId.value &&
      targetChannelId.value !== props.currentChannelId,
    ),
  );

  const channelDescribedBy = computed(() => {
    if (errors.value.targetChannelId) {
      return "edit-member-channel-error";
    }
    if (!hasOtherMigratableChannels.value) {
      return "edit-member-channel-hint";
    }
    return undefined;
  });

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
    () => [props.member?.id, props.member?.sessionId, props.currentChannelId] as const,
    () => {
      name.value = props.member?.name ?? "";
      originalGroupId.value = props.member?.groupId ?? null;
      groupId.value = originalGroupId.value;
      savedGroupDraft.value = originalGroupId.value;
      targetChannelId.value = props.currentChannelId ?? "";
      originalSessionName.value = (props.linkedSession?.name ?? "").trim();
      sessionName.value = originalSessionName.value;
      originalHostingMode.value = resolveMemberHostingMode(props.member);
      hostingMode.value = originalHostingMode.value;
      errors.value = {};
    },
    { immediate: true },
  );

  watch(isMigrating, (migrating, wasMigrating) => {
    if (migrating && !wasMigrating) {
      savedGroupDraft.value = groupId.value;
      groupId.value = null;
    } else if (!migrating && wasMigrating) {
      groupId.value = savedGroupDraft.value;
    }
  });

  watch(targetChannelId, () => {
    delete errors.value.targetChannelId;
  });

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
        if (isMigrating.value) {
          if (savedGroupDraft.value === (prevGroupId ?? null)) {
            savedGroupDraft.value = originalGroupId.value;
          }
        } else if (groupId.value === (prevGroupId ?? null)) {
          groupId.value = originalGroupId.value;
          savedGroupDraft.value = originalGroupId.value;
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
      currentChannelId: props.currentChannelId,
      targetChannelId: targetChannelId.value,
      migratableChannelIds: migratableChannels.value.map((channel) => channel.id),
      ...(props.member.kind === "agent" && props.member.sessionId
        ? {
            hostingMode: hostingMode.value,
            originalHostingMode: originalHostingMode.value,
          }
        : {}),
    });
    errors.value = result.errors;
    if (!result.request) {
      return;
    }
    emit("save", props.member.id, result.request);
  }
</script>
