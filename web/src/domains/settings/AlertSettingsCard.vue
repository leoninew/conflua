<template>
  <SettingsCard :title="t('alerts.title')" :section-id="props.sectionId">
    <div class="alert-settings">
      <p class="alert-settings-description">{{ t("alerts.description") }}</p>

      <div class="alert-setting-group">
        <label :for="desktopSwitchId" class="alert-setting-toggle">
          <SwitchRoot
            :id="desktopSwitchId"
            :model-value="desktopEnabled"
            :disabled="!notificationSupported || requestingPermission"
            class="app-switch"
            :aria-label="t('alerts.desktopNotification')"
            @update:model-value="handleDesktopToggle"
          >
            <SwitchThumb class="app-switch-thumb" />
          </SwitchRoot>
          <span class="alert-setting-label">{{ t("alerts.desktopNotification") }}</span>
        </label>
        <p class="alert-settings-hint">{{ t("alerts.desktopNotificationHint") }}</p>
        <p
          v-if="!notificationSupported"
          class="alert-settings-hint alert-settings-notice"
          data-notice="unsupported"
          role="status"
        >
          {{ t("alerts.permissionUnsupportedHint") }}
        </p>
        <p
          v-else-if="permission === 'denied'"
          class="alert-settings-hint alert-settings-warning"
          data-notice="denied"
          role="status"
        >
          {{ t("alerts.permissionDeniedHint") }}
        </p>
      </div>

      <div class="alert-setting-group">
        <div class="alert-sound-row">
          <label :for="soundSwitchId" class="alert-setting-toggle">
            <SwitchRoot
              :id="soundSwitchId"
              :model-value="preferences.sound"
              class="app-switch"
              :aria-label="t('alerts.sound')"
              @update:model-value="handleSoundToggle"
            >
              <SwitchThumb class="app-switch-thumb" />
            </SwitchRoot>
            <span class="alert-setting-label">{{ t("alerts.sound") }}</span>
          </label>
          <button
            type="button"
            class="secondary-button alert-test-sound-btn"
            @click="handlePreviewSound"
          >
            {{ t("alerts.testSound") }}
          </button>
        </div>
        <p class="alert-settings-hint">{{ t("alerts.soundHint") }}</p>
      </div>

      <div class="alert-setting-group">
        <span :id="scopeLabelId" class="alert-scope-label">{{ t("alerts.scopeLabel") }}</span>
        <RadioGroupRoot
          class="segmented-options alert-scope-group"
          orientation="horizontal"
          :aria-labelledby="scopeLabelId"
          :model-value="preferences.scope"
          :disabled="!anyAlertEnabled"
          @update:model-value="handleScopeChange"
        >
          <RadioGroupItem class="segmented-option" value="mentions">
            <span>{{ t("alerts.scopeMentions") }}</span>
          </RadioGroupItem>
          <RadioGroupItem class="segmented-option" value="all">
            <span>{{ t("alerts.scopeAll") }}</span>
          </RadioGroupItem>
        </RadioGroupRoot>
      </div>
    </div>
  </SettingsCard>
</template>

<script setup lang="ts">
  import { RadioGroupItem, RadioGroupRoot, SwitchRoot, SwitchThumb } from "reka-ui";
  import { computed, ref, useId } from "vue";
  import { useI18n } from "vue-i18n";

  import SettingsCard from "@/domains/settings/SettingsCard.vue";
  import {
    getNotificationPermission,
    isDesktopNotificationSupported,
    playAlertChime,
    requestNotificationPermission,
    unlockAlertAudio,
    useAlertPreferences,
    type AlertScope,
  } from "@/services/messageAlerts";

  const props = withDefaults(defineProps<{ sectionId?: string }>(), {
    sectionId: "settings-alerts",
  });

  const { t } = useI18n();
  const { preferences, setDesktopNotification, setSound, setScope } = useAlertPreferences();

  const desktopSwitchId = useId();
  const soundSwitchId = useId();
  const scopeLabelId = useId();

  const notificationSupported = ref(isDesktopNotificationSupported());
  const permission = ref<NotificationPermission | "unsupported">(getNotificationPermission());
  const requestingPermission = ref(false);

  const desktopEnabled = computed(
    () =>
      notificationSupported.value &&
      permission.value !== "denied" &&
      preferences.value.desktopNotification,
  );

  const anyAlertEnabled = computed(() => desktopEnabled.value || preferences.value.sound);

  async function handleDesktopToggle(next: boolean): Promise<void> {
    if (!notificationSupported.value || requestingPermission.value) {
      return;
    }
    if (!next) {
      setDesktopNotification(false);
      return;
    }
    const current = getNotificationPermission();
    permission.value = current;
    if (current === "denied" || current === "unsupported") {
      setDesktopNotification(false);
      return;
    }
    if (current === "default") {
      requestingPermission.value = true;
      try {
        const result = await requestNotificationPermission();
        permission.value = result;
        setDesktopNotification(result === "granted");
      } finally {
        requestingPermission.value = false;
      }
      return;
    }
    setDesktopNotification(true);
  }

  function handleSoundToggle(next: boolean): void {
    if (next) {
      unlockAlertAudio();
      setSound(true);
      return;
    }
    setSound(false);
  }

  function handlePreviewSound(): void {
    unlockAlertAudio();
    playAlertChime();
  }

  function handleScopeChange(value: unknown): void {
    if (!anyAlertEnabled.value) {
      return;
    }
    if (value === "mentions" || value === "all") {
      setScope(value as AlertScope);
    }
  }

  defineExpose({
    preferences,
    notificationSupported,
    permission,
    requestingPermission,
    desktopEnabled,
    anyAlertEnabled,
    handleDesktopToggle,
    handleSoundToggle,
    handlePreviewSound,
    handleScopeChange,
  });
</script>

<style scoped>
  .alert-settings {
    display: grid;
    gap: 16px;
  }

  .alert-settings-description {
    margin: 0;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }

  .alert-setting-group {
    display: grid;
    gap: 6px;
  }

  .alert-sound-row {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px 12px;
  }

  .alert-setting-toggle {
    display: inline-flex;
    align-items: center;
    gap: 10px;
    width: fit-content;
    max-width: 100%;
    min-height: 32px;
    cursor: pointer;
    user-select: none;
  }

  .alert-setting-label {
    color: hsl(var(--foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 400;
  }

  .alert-test-sound-btn {
    padding: 4px 12px;
    min-height: 28px;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }

  .alert-settings-hint {
    margin: 0;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    color: hsl(var(--muted-foreground));
  }

  .alert-settings-warning {
    color: hsl(var(--warning));
  }

  .alert-scope-label {
    color: hsl(var(--foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 500;
  }

  .alert-scope-group[data-disabled] {
    opacity: 0.5;
  }
</style>
