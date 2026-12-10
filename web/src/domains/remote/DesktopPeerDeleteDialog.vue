<template>
  <AppDialog
    open
    :busy="deleting"
    :title="t('peers.remove', { name: target.label })"
    @close="emit('close')"
  >
    <div class="setup-form">
      <p>{{ t("peers.deleteConfirm", { name: target.label }) }}</p>
      <p v-if="error" class="field-error" role="alert">{{ translateMessage(error) }}</p>
      <footer class="dialog-actions">
        <AppButton variant="secondary" :disabled="deleting" @click="emit('close')">
          {{ t("common.cancel") }}
        </AppButton>
        <AppButton variant="warning" :loading="deleting" @click="confirmDelete">
          {{ t("common.delete") }}
        </AppButton>
      </footer>
    </div>
  </AppDialog>
</template>

<script setup lang="ts">
  import { onScopeDispose, ref } from "vue";
  import { useI18n } from "vue-i18n";
  import AppButton from "@/components/AppButton.vue";
  import AppDialog from "@/components/AppDialog.vue";
  import { translateMessage, type MessageDescriptor } from "@/i18n";
  import { describeApiError } from "@/services/api";
  import { removeDeviceCacheStorage } from "@/services/cacheStorage";
  import { deletePeer, type RemotePeerTargetView } from "@/services/remotePeersApi";

  const props = defineProps<{ target: RemotePeerTargetView }>();
  const emit = defineEmits<{ close: []; deleted: [targetId: string] }>();
  const { t } = useI18n();
  const deleting = ref(false);
  const error = ref<MessageDescriptor>();
  const controller = new AbortController();
  const { signal } = controller;
  onScopeDispose(() => controller.abort());

  async function confirmDelete() {
    if (deleting.value) {
      return;
    }
    deleting.value = true;
    error.value = undefined;
    try {
      await deletePeer(props.target.targetId);
      removeDeviceCacheStorage({ kind: "peer", id: props.target.targetId });
      if (!signal.aborted) {
        emit("deleted", props.target.targetId);
      }
    } catch (caught) {
      if (!signal.aborted) {
        error.value = describeApiError(caught, "peers.failed");
      }
    } finally {
      deleting.value = false;
    }
  }
</script>
