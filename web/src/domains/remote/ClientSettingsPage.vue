<template>
  <div class="client-settings-page">
    <AppearanceSettingsCard section-id="client-settings-appearance" local-only />
    <LanguageSettingsCard section-id="client-settings-language" local-only />
    <AutoReadSettingsCard section-id="client-settings-auto-read" />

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

    <SettingsCard :title="t('appMenu.about')" section-id="client-settings-about">
      <dl class="client-about-meta">
        <div class="client-about-row">
          <dt>{{ t("appMenu.version") }}</dt>
          <dd class="client-about-version-value">
            <span>{{ versionDisplay }}</span>
            <AppNewVersionLink />
          </dd>
        </div>
        <div v-if="buildTimeDisplay" class="client-about-row">
          <dt>{{ t("appMenu.buildTime") }}</dt>
          <dd>{{ buildTimeDisplay }}</dd>
        </div>
        <div class="client-about-row">
          <dt>GitHub</dt>
          <dd>
            <a
              class="client-about-link"
              :href="GITHUB_REPOSITORY_URL"
              target="_blank"
              rel="noopener noreferrer"
              :aria-label="t('appMenu.githubRepository')"
            >
              <span>github.com/leoninew/conflua</span>
              <AppIcon name="external-link" class="client-about-link-icon" />
            </a>
          </dd>
        </div>
      </dl>
    </SettingsCard>
  </div>
</template>

<script setup lang="ts">
  import { computed, onActivated, onMounted, ref, useId } from "vue";
  import { useI18n } from "vue-i18n";

  import AppButton from "@/components/AppButton.vue";
  import AppIcon from "@/components/AppIcon.vue";
  import AppInput from "@/components/AppInput.vue";
  import AppNewVersionLink from "@/components/AppNewVersionLink.vue";
  import { useClientDeviceLabelForm } from "@/domains/remote/clientDeviceLabelForm";
  import AppearanceSettingsCard from "@/domains/settings/AppearanceSettingsCard.vue";
  import AutoReadSettingsCard from "@/domains/settings/AutoReadSettingsCard.vue";
  import LanguageSettingsCard from "@/domains/settings/LanguageSettingsCard.vue";
  import SettingsCard from "@/domains/settings/SettingsCard.vue";
  import {
    GITHUB_REPOSITORY_URL,
    formatAppVersion,
    getBuildTimeIso,
    getCachedAppVersion,
    loadAppVersion,
  } from "@/services/appMeta";
  import { useAppUpdate } from "@/services/appUpdate";
  import { useToastsStore } from "@/stores/toasts";
  import { formatDateTime } from "@/utils/time";

  const { t } = useI18n();
  const toasts = useToastsStore();

  const buildTimeIso = getBuildTimeIso();
  const buildTimeDisplay = computed(() => (buildTimeIso ? formatDateTime(buildTimeIso) : ""));

  const deviceForm = useClientDeviceLabelForm();
  const deviceLabelError = computed(() =>
    deviceForm.errorKey.value ? t(deviceForm.errorKey.value) : null,
  );
  const deviceLabelErrorId = useId();
  const deviceLabelHintId = useId();

  const appUpdate = useAppUpdate();
  const version = ref<string | null>(getCachedAppVersion());
  const loadingVersion = ref(false);
  const versionDisplay = computed(() => {
    if (loadingVersion.value) {
      return t("common.loading");
    }
    const formatted = version.value ? formatAppVersion(version.value) : "";
    return formatted || t("appMenu.versionUnavailable");
  });

  async function refreshVersion(): Promise<void> {
    const cached = getCachedAppVersion();
    if (cached !== null) {
      version.value = cached;
      loadingVersion.value = false;
      return;
    }
    loadingVersion.value = true;
    try {
      version.value = await loadAppVersion();
    } finally {
      loadingVersion.value = false;
    }
  }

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
    void refreshVersion();
    void appUpdate.refresh();
  });

  onActivated(() => {
    deviceForm.syncFromStorage();
    void refreshVersion();
    void appUpdate.refresh();
  });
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
  .client-about-link {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    color: hsl(var(--primary));
    text-decoration: none;
    overflow-wrap: anywhere;
  }
  .client-about-link:hover {
    text-decoration: underline;
  }
  .client-about-link:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: 2px;
    border-radius: 3px;
  }
  .client-about-link-icon {
    flex: none;
    width: 14px;
    height: 14px;
    color: hsl(var(--muted-foreground));
  }
  .client-about-meta {
    display: grid;
    grid-template-columns: max-content minmax(0, 1fr);
    column-gap: 16px;
    row-gap: 6px;
    margin: 0;
  }
  .client-about-row {
    display: contents;
  }
  .client-about-meta dt {
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
  }
  .client-about-meta dd {
    min-width: 0;
    margin: 0;
    color: hsl(var(--foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-variant-numeric: tabular-nums;
    overflow-wrap: anywhere;
  }
  .client-about-version-value {
    display: inline-flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 4px 8px;
  }
  @media (max-width: 720px) {
    .client-settings-page {
      padding: 16px max(14px, env(safe-area-inset-right)) calc(28px + env(safe-area-inset-bottom))
        max(14px, env(safe-area-inset-left));
    }
  }
</style>
