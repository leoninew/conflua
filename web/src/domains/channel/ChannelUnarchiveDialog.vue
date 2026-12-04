<template>
  <AppDialog
    :open="true"
    :title="t('channel.unarchive')"
    :busy="busy"
    initial-focus="#restore-channel-name"
    @close="emit('close')"
  >
    <form class="setup-form" novalidate @submit.prevent="submit">
      <div class="setup-form-content">
        <div class="setup-field">
          <label for="restore-channel-name"
            >{{ t("channel.name") }} <span class="required-mark">*</span></label
          >
          <AppInput
            id="restore-channel-name"
            v-model="name"
            maxlength="40"
            :clear-label="t('channel.clearName')"
            :disabled="busy"
            :invalid="!!nameError"
            :aria-describedby="nameError ? 'restore-name-error' : undefined"
          />
          <p v-if="nameError" id="restore-name-error" class="field-error" role="alert">
            {{ t(nameError) }}
          </p>
        </div>
        <p v-if="error" class="field-error" role="alert">{{ translateMessage(error) }}</p>
      </div>
      <footer class="dialog-actions">
        <AppButton variant="secondary" :disabled="busy" @click="emit('close')">{{
          t("common.cancel")
        }}</AppButton>
        <AppButton type="submit" :loading="busy" :disabled="directoryMissing">{{
          t("channel.unarchive")
        }}</AppButton>
      </footer>
    </form>
  </AppDialog>
</template>

<script setup lang="ts">
  import { computed, ref } from "vue";
  import { useI18n } from "vue-i18n";
  import AppDialog from "@/components/AppDialog.vue";
  import AppButton from "@/components/AppButton.vue";
  import AppInput from "@/components/AppInput.vue";
  import { translateMessage, type MessageDescriptor } from "@/i18n";
  import { ApiClientError, describeApiError } from "@/services/api";
  import type { Channel } from "@/services/channelApi";
  import { useChannelsStore } from "@/stores/channels";

  const props = defineProps<{ channel: Channel }>();
  const emit = defineEmits<{ close: []; restored: [channel: Channel] }>();
  const { t } = useI18n();
  const channels = useChannelsStore();
  const name = ref(props.channel.name);
  const attempted = ref(false);
  const busy = ref(false);
  const conflict = ref<string>();
  const directoryMissing = ref(false);
  const error = ref<MessageDescriptor>();
  const nameError = computed(() => {
    if (attempted.value && !name.value.trim()) {
      return "validation.name";
    }
    if (name.value.trim() === conflict.value) {
      return "channel.restoreNameConflict";
    }
    return undefined;
  });

  async function submit() {
    attempted.value = true;
    if (nameError.value || busy.value || directoryMissing.value) {
      return;
    }
    const channel = props.channel;
    const submitted = name.value.trim();
    busy.value = true;
    error.value = undefined;
    try {
      await channels.unarchive(
        channel.roomId,
        channel.id,
        submitted === channel.name ? undefined : submitted,
      );
      emit("restored", channel);
    } catch (caught) {
      if (caught instanceof ApiClientError && caught.code === "channel_name_conflict") {
        conflict.value = submitted;
      } else if (caught instanceof ApiClientError && caught.code === "channel_directory_missing") {
        directoryMissing.value = true;
        error.value = { key: "channel.restoreDirectoryMissing" };
      } else {
        error.value = describeApiError(caught, "errors.channelUnarchive");
      }
    } finally {
      busy.value = false;
    }
  }
</script>
