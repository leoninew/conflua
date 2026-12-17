<template>
  <div class="client-settings-page">
    <AppearanceSettingsCard section-id="client-settings-appearance" local-only />
    <LanguageSettingsCard section-id="client-settings-language" local-only />
    <AutoReadSettingsCard section-id="client-settings-auto-read" />
    <AlertSettingsCard section-id="settings-alerts" />

    <SettingsCard :title="t('remote.deviceLabel')" section-id="client-settings-device-label">
      <form class="client-device-form" novalidate @submit.prevent="saveDeviceLabel">
        <div class="client-device-row">
          <AppInput
            v-model="deviceForm.draft.value"
            :aria-label="t('remote.deviceLabel')"
            :aria-describedby="deviceLabelError ? deviceLabelErrorId : deviceLabelHintId"
            :placeholder="deviceForm.systemDeviceLabel.value"
            :clear-label="t('remote.clearDeviceLabel')"
            :invalid="Boolean(deviceLabelError)"
            maxlength="64"
            autocomplete="off"
            @update:model-value="deviceForm.clearError"
          />
          <AppButton type="submit" variant="primary" :disabled="!deviceForm.dirty.value">
            {{ t("settings.save") }}
          </AppButton>
        </div>
        <p v-if="deviceLabelError" :id="deviceLabelErrorId" class="field-error" role="alert">
          {{ deviceLabelError }}
        </p>
        <p :id="deviceLabelHintId" class="client-device-hint">
          {{ t("clientSettings.deviceLabelHint") }}
        </p>
      </form>
    </SettingsCard>

    <ShortcutsSettingsCard v-if="showShortcutsCard" section-id="settings-shortcuts" />

    <SettingsCard :title="t('appMenu.about')" section-id="client-settings-about">
      <AboutInfoContent ref="aboutInfoRef" show-changelog />
    </SettingsCard>
  </div>
</template>

<script setup lang="ts">
  import {
    computed,
    nextTick,
    onActivated,
    onBeforeUnmount,
    onMounted,
    ref,
    useId,
    watch,
  } from "vue";
  import { useI18n } from "vue-i18n";
  import { useRoute } from "vue-router";

  import AboutInfoContent from "@/components/AboutInfoContent.vue";
  import AppButton from "@/components/AppButton.vue";
  import AppInput from "@/components/AppInput.vue";
  import { useClientDeviceLabelForm } from "@/domains/remote/clientDeviceLabelForm";
  import AlertSettingsCard from "@/domains/settings/AlertSettingsCard.vue";
  import AppearanceSettingsCard from "@/domains/settings/AppearanceSettingsCard.vue";
  import AutoReadSettingsCard from "@/domains/settings/AutoReadSettingsCard.vue";
  import LanguageSettingsCard from "@/domains/settings/LanguageSettingsCard.vue";
  import SettingsCard from "@/domains/settings/SettingsCard.vue";
  import ShortcutsSettingsCard from "@/domains/settings/ShortcutsSettingsCard.vue";
  import { isAndroidShell } from "@/services/capacitorShell";
  import { useToastsStore } from "@/stores/toasts";

  const { t } = useI18n();
  const route = useRoute();
  const toasts = useToastsStore();

  const mobileQuery =
    typeof window !== "undefined" && typeof window.matchMedia === "function"
      ? window.matchMedia("(max-width: 720px)")
      : undefined;
  const mobile = ref(mobileQuery?.matches ?? false);
  const showShortcutsCard = computed(() => !mobile.value && !isAndroidShell());

  function syncMobileViewport(): void {
    mobile.value = mobileQuery?.matches ?? false;
  }

  async function syncTargetHash(hash: string | undefined): Promise<void> {
    if (typeof document === "undefined") {
      return;
    }
    if (
      hash !== "#settings-alerts" &&
      (hash !== "#settings-shortcuts" || !showShortcutsCard.value)
    ) {
      return;
    }
    const targetId = hash.slice(1);
    await nextTick();
    const section = document.getElementById(targetId);
    if (!section) {
      return;
    }
    const heading = section.querySelector<HTMLElement>(
      ":scope > .settings-card-header h2[tabindex='-1']",
    );
    (heading ?? section).focus({ preventScroll: true });
    section.scrollIntoView?.({ block: "start" });
  }

  const deviceForm = useClientDeviceLabelForm();
  const deviceLabelError = computed(() =>
    deviceForm.errorKey.value ? t(deviceForm.errorKey.value) : null,
  );
  const deviceLabelErrorId = useId();
  const deviceLabelHintId = useId();
  const aboutInfoRef = ref<InstanceType<typeof AboutInfoContent> | null>(null);

  function saveDeviceLabel(): void {
    const result = deviceForm.save();
    if (!result.ok) {
      return;
    }
    toasts.success({
      key:
        result.kind === "saved"
          ? "clientSettings.deviceLabelSaved"
          : "clientSettings.deviceLabelReset",
    });
  }

  onMounted(() => {
    syncMobileViewport();
    mobileQuery?.addEventListener?.("change", syncMobileViewport);
    if (route?.hash) {
      void syncTargetHash(route.hash);
    }
  });

  onBeforeUnmount(() => {
    mobileQuery?.removeEventListener?.("change", syncMobileViewport);
  });

  onActivated(() => {
    syncMobileViewport();
    deviceForm.syncFromStorage();
    aboutInfoRef.value?.refresh();
    if (route?.hash) {
      void syncTargetHash(route.hash);
    }
  });

  watch(
    [() => route?.hash, showShortcutsCard],
    ([hash]) => {
      void syncTargetHash(hash);
    },
    { immediate: true },
  );
</script>

<style scoped>
  .client-settings-page {
    width: min(100%, 640px);
    margin: 0 auto;
    padding: 16px 16px 48px;
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
  }
  .client-settings-page > :deep(.settings-section:first-of-type) {
    border-top: 0;
  }
  .client-settings-page > :deep(.settings-section:first-of-type .settings-card-header) {
    padding-top: 4px;
  }
  .client-device-form {
    display: grid;
    gap: 8px;
  }
  .client-device-row {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .client-device-row > :first-child {
    flex: 1 1 auto;
    min-width: 0;
  }
  .client-device-hint {
    margin: 0;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  @media (max-width: 720px) {
    .client-settings-page {
      padding: 16px max(14px, env(safe-area-inset-right)) calc(28px + env(safe-area-inset-bottom))
        max(14px, env(safe-area-inset-left));
    }
  }
</style>
