<template>
  <AppDialog
    :open="channel !== undefined"
    :title="t('channel.archiveTitle')"
    :busy="busy"
    :initial-focus="partialResult ? undefined : '#archive-channel-name'"
    @close="$emit('close')"
  >
    <div v-if="partialResult" class="setup-form">
      <div class="setup-form-content">
        <p role="status">{{ t("channel.archivedPartial") }}</p>
        <p v-if="error" class="field-error" role="alert">{{ translateMessage(error) }}</p>
        <ul class="grid max-h-48 gap-3 overflow-y-auto text-sm">
          <li v-for="failure in partialResult.sessionCloseFailures" :key="failure.sessionId">
            <SessionLookup :session-id="failure.sessionId" />
            <p v-if="failure.bindings.length">{{ t("forms.sessionBindings") }}</p>
            <p v-else-if="failure.status === 'unknown'">{{ t("errors.sessionCloseUnknown") }}</p>
            <p v-else>{{ t("errors.sessionCloseFailed") }}</p>
            <ul v-if="failure.bindings.length" class="break-all">
              <li
                v-for="binding in failure.bindings"
                :key="`${binding.roomId}:${binding.channelId}:${binding.memberId}`"
              >
                {{ t("forms.sessionBinding", binding) }}
              </li>
            </ul>
          </li>
        </ul>
      </div>
      <footer class="dialog-actions">
        <AppButton variant="secondary" :disabled="busy" @click="$emit('close')">
          {{ t("common.close") }}
        </AppButton>
      </footer>
    </div>
    <form v-else class="setup-form" novalidate @submit.prevent="submit">
      <div class="setup-form-content">
        <p>{{ t("channel.archiveConfirm") }}</p>
        <div class="setup-field">
          <label for="archive-channel-name">
            {{ t("channel.name") }} <span class="required-mark">*</span>
          </label>
          <AppInput
            id="archive-channel-name"
            v-model="name"
            maxlength="40"
            :disabled="busy"
            :invalid="nameError"
            :clear-label="t('channel.clearName')"
            :aria-describedby="nameError ? 'archive-channel-name-error' : undefined"
            autocomplete="off"
          />
          <p v-if="nameError" id="archive-channel-name-error" class="field-error" role="alert">
            {{ t("validation.name") }}
          </p>
        </div>
        <AppCheckbox v-model="closeSession" class="node-delete-check" :disabled="busy">
          {{ t("channel.archiveCloseSessions") }}
        </AppCheckbox>
        <p v-if="error" class="field-error" role="alert">{{ translateMessage(error) }}</p>
      </div>
      <footer class="dialog-actions">
        <AppButton variant="secondary" :disabled="busy" @click="$emit('close')">
          {{ t("common.cancel") }}
        </AppButton>
        <AppButton type="submit" :loading="busy" :loading-label="t('channel.archiving')">
          {{ t("channel.archive") }}
        </AppButton>
      </footer>
    </form>
  </AppDialog>
</template>

<script setup lang="ts">
  import { computed, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";

  import AppButton from "@/components/AppButton.vue";
  import AppCheckbox from "@/components/AppCheckbox.vue";
  import AppDialog from "@/components/AppDialog.vue";
  import AppInput from "@/components/AppInput.vue";
  import SessionLookup from "@/domains/room/SessionLookup.vue";
  import { translateMessage } from "@/i18n";
  import type { MessageDescriptor } from "@/i18n";
  import type { ChannelArchivePartial } from "@/services/api";
  import type { Channel } from "@/services/channelApi";

  export type ChannelArchiveConfirm = {
    name: string;
    closeSession: boolean;
  };

  const { t } = useI18n();
  const props = defineProps<{
    channel?: Channel;
    busy: boolean;
    error: MessageDescriptor | null;
    partialResult?: ChannelArchivePartial | null;
  }>();
  const emit = defineEmits<{ close: []; confirm: [payload: ChannelArchiveConfirm] }>();
  const name = ref("");
  const closeSession = ref(true);
  const attempted = ref(false);
  const nameError = computed(() => attempted.value && !name.value.trim());

  watch(
    () => props.channel,
    (channel) => {
      name.value = channel?.name ?? "";
      closeSession.value = true;
      attempted.value = false;
    },
    { immediate: true },
  );

  function submit(): void {
    if (!props.channel || props.busy || props.partialResult) {
      return;
    }
    attempted.value = true;
    if (nameError.value) {
      return;
    }
    emit("confirm", { name: name.value.trim(), closeSession: closeSession.value });
  }
</script>

<style scoped>
  .setup-form-content :deep(.node-delete-check),
  .setup-form-content :deep(.node-delete-check[data-state="checked"]) {
    justify-self: start;
    gap: 8px;
    min-height: 28px;
    padding: 0;
    border-color: transparent;
    background: transparent;
    color: hsl(var(--foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    text-align: start;
  }

  .setup-form-content :deep(.node-delete-check:focus-visible) {
    outline: 2px solid hsl(var(--primary));
    outline-offset: 2px;
  }
</style>
