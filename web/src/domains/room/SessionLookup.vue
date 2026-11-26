<template>
  <div class="grid min-w-0 gap-2 text-sm">
    <p class="break-all">{{ t("setup.recoverySessionId", { id: sessionId }) }}</p>
    <div>
      <AppButton variant="secondary" :loading="loading" @click="lookup">
        {{ t("session.lookup") }}
      </AppButton>
    </div>
    <p v-if="result" role="status">{{ t(result) }}</p>
    <p v-if="error" class="field-error" role="alert">{{ translateMessage(error) }}</p>
  </div>
</template>

<script setup lang="ts">
  import { ref } from "vue";
  import { useI18n } from "vue-i18n";
  import AppButton from "@/components/AppButton.vue";
  import { translateMessage } from "@/i18n";
  import type { MessageDescriptor } from "@/i18n";
  import { describeApiError } from "@/services/api";
  import { fetchCodexSession } from "@/services/roomApi";

  const props = defineProps<{ sessionId: string }>();
  const { t } = useI18n();
  const loading = ref(false);
  const error = ref<MessageDescriptor>();
  const result = ref<string>();

  async function lookup(): Promise<void> {
    if (loading.value) {
      return;
    }
    loading.value = true;
    result.value = undefined;
    error.value = undefined;
    try {
      const session = await fetchCodexSession(props.sessionId);
      result.value = session.archived
        ? "session.archived"
        : `session.lookupStatus.${session.status}`;
    } catch (caught) {
      error.value = describeApiError(caught, "errors.sessionLookup");
    } finally {
      loading.value = false;
    }
  }
</script>
