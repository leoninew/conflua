<template>
  <AppDialog
    :open="Boolean(renamingDevice)"
    :title="renamingDevice ? t('peers.rename', { name: renamingDevice.label }) : ''"
    :busy="renaming"
    @close="emit('closeRename')"
  >
    <form class="setup-form" novalidate @submit.prevent="submitRename">
      <div class="setup-field">
        <label for="rename-peer-input">{{ t("peers.name") }}</label>
        <AppInput
          id="rename-peer-input"
          v-model="renameDraft"
          :disabled="renaming"
          :invalid="Boolean(renameError)"
          :clear-label="t('remoteAccess.clear')"
          autocomplete="off"
          @input="emit('clearRenameError')"
        />
        <p v-if="renameError" class="field-error" role="alert">
          {{ translateMessage(renameError) }}
        </p>
      </div>
      <footer class="dialog-actions">
        <AppButton variant="secondary" :disabled="renaming" @click="emit('closeRename')">
          {{ t("common.cancel") }}
        </AppButton>
        <AppButton
          type="submit"
          variant="primary"
          :loading="renaming"
          :loading-label="t('settings.saving')"
        >
          {{ t("peers.save") }}
        </AppButton>
      </footer>
    </form>
  </AppDialog>

  <AppDialog
    :open="Boolean(removalRequest)"
    :title="removalDialogTitle"
    :busy="removingBusy"
    @close="emit('closeRemove')"
  >
    <div class="setup-form">
      <p>{{ removalDialogPrompt }}</p>
      <p v-if="removeError" class="field-error" role="alert">{{ removeError }}</p>
      <footer class="dialog-actions">
        <AppButton variant="secondary" :disabled="removingBusy" @click="emit('closeRemove')">
          {{ t("common.cancel") }}
        </AppButton>
        <AppButton
          variant="warning"
          :loading="removingBusy"
          :loading-label="t('forms.deleting')"
          @click="emit('confirmRemove')"
        >
          {{ t("peers.removeShort") }}
        </AppButton>
      </footer>
    </div>
  </AppDialog>
</template>

<script setup lang="ts">
  import { computed, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";

  import AppButton from "@/components/AppButton.vue";
  import AppDialog from "@/components/AppDialog.vue";
  import AppInput from "@/components/AppInput.vue";
  import type { RemovalRequest, UnifiedDeviceRow } from "@/domains/settings/unifiedDeviceTypes";
  import { translateMessage, type MessageDescriptor } from "@/i18n";

  const props = defineProps<{
    renamingDevice: UnifiedDeviceRow | null;
    renaming: boolean;
    renameError: MessageDescriptor | null;
    removalRequest: RemovalRequest | null;
    removingBusy: boolean;
    removeError: string | null;
  }>();

  const emit = defineEmits<{
    closeRename: [];
    clearRenameError: [];
    submitRename: [nextLabel: string];
    closeRemove: [];
    confirmRemove: [];
  }>();

  const { t } = useI18n();
  const renameDraft = ref("");

  watch(
    () => props.renamingDevice,
    (device) => {
      renameDraft.value = device?.label ?? "";
    },
  );

  const removalDialogTitle = computed(() => {
    const req = props.removalRequest;
    if (!req) {
      return "";
    }
    if (req.kind === "channel") {
      return t(
        req.channel.mode === "lan" ? "peers.removeLanChannelTitle" : "peers.removeGateChannelTitle",
        { name: req.device.label },
      );
    }
    return t("peers.remove", { name: req.device.label });
  });

  const removalDialogPrompt = computed(() => {
    const req = props.removalRequest;
    if (!req) {
      return "";
    }
    if (req.kind === "channel") {
      return t("peers.removeChannelConfirm", {
        name: req.device.label,
        channel: t(`peers.channel.${req.channel.mode}`),
      });
    }
    return t("peers.deleteConfirm", { name: req.device.label });
  });

  function submitRename(): void {
    emit("submitRename", renameDraft.value.trim());
  }
</script>
