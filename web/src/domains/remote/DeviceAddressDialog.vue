<template>
  <AppDialog :open="open" :busy="busy" :title="t('peers.add')" @close="handleClose">
    <form class="setup-form" novalidate @submit.prevent="handleSubmit">
      <div class="setup-field">
        <label :for="`${inputIdPrefix}-address`">{{ addressLabel }}</label>
        <AppInput
          :id="`${inputIdPrefix}-address`"
          v-model="address"
          :disabled="busy"
          :invalid="Boolean(displayedError)"
          :clear-label="t('remoteAccess.clear')"
          :placeholder="t('peers.clientAddInputPlaceholder')"
          autocomplete="off"
          autocapitalize="off"
          spellcheck="false"
          @input="clearErrors"
        />
        <p v-if="hint" class="field-hint">{{ hint }}</p>
      </div>
      <div class="setup-field">
        <label :for="`${inputIdPrefix}-label`">{{ t("peers.optionalName") }}</label>
        <AppInput
          :id="`${inputIdPrefix}-label`"
          v-model="label"
          :disabled="busy"
          :clear-label="t('remoteAccess.clear')"
          autocomplete="off"
        />
      </div>
      <p v-if="displayedError" class="field-error" role="alert">{{ displayedError }}</p>
      <footer class="dialog-actions">
        <AppButton variant="secondary" :disabled="busy" @click="handleClose">
          {{ t("common.cancel") }}
        </AppButton>
        <AppButton
          type="submit"
          variant="primary"
          :loading="busy"
          :loading-label="t('settings.saving')"
        >
          {{ t("peers.save") }}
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
  import { parseDeviceAddress, type ParsedDeviceAddress } from "@/domains/remote/deviceDirectory";
  import { translateMessage, type MessageDescriptor } from "@/i18n";

  export type ValidDeviceAddress = Extract<ParsedDeviceAddress, { ok: true }>;

  const props = withDefaults(
    defineProps<{
      open: boolean;
      busy?: boolean;
      error?: string | MessageDescriptor | null;
      addressLabel?: string;
      hint?: string;
      inputIdPrefix?: string;
    }>(),
    {
      busy: false,
      error: null,
      addressLabel: undefined,
      hint: undefined,
      inputIdPrefix: "device-add",
    },
  );

  const emit = defineEmits<{
    close: [];
    clearError: [];
    submit: [parsed: ValidDeviceAddress, label: string];
  }>();

  const { t } = useI18n();
  const address = ref("");
  const label = ref("");
  const localError = ref<string | null>(null);

  const addressLabel = computed(() => props.addressLabel ?? t("peers.address"));
  const displayedError = computed(() => {
    if (localError.value) {
      return localError.value;
    }
    if (!props.error) {
      return null;
    }
    return typeof props.error === "string" ? props.error : translateMessage(props.error);
  });

  watch(
    () => props.open,
    (isOpen) => {
      if (isOpen) {
        address.value = "";
        label.value = "";
        localError.value = null;
      }
    },
  );

  function clearErrors(): void {
    localError.value = null;
    emit("clearError");
  }

  function handleClose(): void {
    if (props.busy) {
      return;
    }
    localError.value = null;
    emit("close");
  }

  function handleSubmit(): void {
    if (props.busy) {
      return;
    }
    const parsed = parseDeviceAddress(address.value);
    if (!parsed.ok) {
      localError.value = t(
        parsed.reason === "missing_server_device_id"
          ? "peers.missingServerDeviceId"
          : "peers.clientAddInvalid",
      );
      return;
    }
    localError.value = null;
    emit("submit", parsed, label.value.trim());
  }
</script>

<style scoped>
  .field-hint {
    margin: 0;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
</style>
