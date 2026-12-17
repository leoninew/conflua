<template>
  <SettingsCard :title="t('settings.appearanceTitle')" :section-id="sectionId">
    <RadioGroupRoot
      class="segmented-options"
      orientation="horizontal"
      :aria-label="t('settings.appearanceTitle')"
      :aria-busy="localOnly ? false : preferences.saving"
      :model-value="preferences.theme"
      :disabled="localOnly ? false : preferences.loading || loadFailed"
      @update:model-value="selectTheme"
    >
      <RadioGroupItem
        v-for="option in themeOptions"
        :key="option.value"
        class="segmented-option"
        :value="option.value"
      >
        <AppIcon :name="option.icon" class="segmented-option-icon" />
        <span>{{ option.label }}</span>
      </RadioGroupItem>
    </RadioGroupRoot>

    <div v-if="showZoomControls" class="appearance-zoom">
      <div class="appearance-zoom-row">
        <div class="appearance-zoom-meta">
          <span :id="zoomLabelId" class="appearance-zoom-title">{{ t("settings.zoomTitle") }}</span>
          <p class="appearance-zoom-hint">{{ t("settings.zoomHint") }}</p>
        </div>
        <div class="appearance-zoom-controls" role="group" :aria-labelledby="zoomLabelId">
          <button
            type="button"
            class="secondary-button appearance-zoom-btn"
            data-zoom-action="out"
            :disabled="!canZoomOut"
            :aria-label="t('settings.zoomOut')"
            :title="t('settings.zoomOut')"
            @click="zoomOut"
          >
            <AppIcon name="zoom-out" class="appearance-zoom-icon" />
          </button>
          <span class="appearance-zoom-value" data-testid="appearance-zoom-value">{{ zoom }}%</span>
          <button
            type="button"
            class="secondary-button appearance-zoom-btn"
            data-zoom-action="in"
            :disabled="!canZoomIn"
            :aria-label="t('settings.zoomIn')"
            :title="t('settings.zoomIn')"
            @click="zoomIn"
          >
            <AppIcon name="zoom-in" class="appearance-zoom-icon" />
          </button>
          <button
            type="button"
            class="secondary-button appearance-zoom-btn"
            data-zoom-action="reset"
            :disabled="isDefault"
            :aria-label="t('settings.zoomReset')"
            :title="t('settings.zoomReset')"
            @click="resetZoom"
          >
            <AppIcon name="rotate-ccw" class="appearance-zoom-icon" />
          </button>
        </div>
      </div>
    </div>
  </SettingsCard>
</template>

<script setup lang="ts">
  import { RadioGroupItem, RadioGroupRoot } from "reka-ui";
  import { computed, onBeforeUnmount, onMounted, ref, useId } from "vue";
  import { useI18n } from "vue-i18n";

  import AppIcon from "@/components/AppIcon.vue";
  import SettingsCard from "@/domains/settings/SettingsCard.vue";
  import { isAndroidShell } from "@/services/capacitorShell";
  import type { ThemePreference } from "@/services/preferencesApi";
  import { useUiZoom } from "@/services/uiZoom";
  import { usePreferencesStore } from "@/stores/preferences";
  import { useToastsStore } from "@/stores/toasts";

  const props = withDefaults(
    defineProps<{ sectionId: string; localOnly?: boolean; local?: boolean }>(),
    {
      localOnly: false,
      local: false,
    },
  );
  const { t } = useI18n();
  const preferences = usePreferencesStore();
  const toasts = useToastsStore();
  const zoomLabelId = useId();
  const mobileQuery =
    typeof window !== "undefined" && typeof window.matchMedia === "function"
      ? window.matchMedia("(max-width: 720px)")
      : undefined;
  const mobile = ref(mobileQuery?.matches ?? false);
  const showZoomControls = computed(() => !mobile.value && !isAndroidShell());
  const { zoom, canZoomIn, canZoomOut, isDefault, zoomIn, zoomOut, resetZoom } = useUiZoom();
  const themeOptions = computed(
    () =>
      [
        { value: "system" as ThemePreference, label: t("settings.system"), icon: "monitor" },
        { value: "light" as ThemePreference, label: t("settings.light"), icon: "sun" },
        { value: "dark" as ThemePreference, label: t("settings.dark"), icon: "moon" },
      ] as const,
  );
  const loadFailed = computed(() => preferences.error?.key === "settings.loadFailed");

  function syncMobileViewport(): void {
    mobile.value = mobileQuery?.matches ?? false;
  }

  onMounted(() => {
    mobileQuery?.addEventListener?.("change", syncMobileViewport);
  });

  onBeforeUnmount(() => {
    mobileQuery?.removeEventListener?.("change", syncMobileViewport);
  });

  async function selectTheme(value: unknown): Promise<void> {
    const option = themeOptions.value.find((entry) => entry.value === value);
    if (option && option.value !== preferences.theme) {
      if (
        await preferences.saveTheme(
          option.value,
          props.localOnly ? { localOnly: true } : props.local ? { local: true } : undefined,
        )
      ) {
        toasts.success({ key: "appMenu.themeSaved" });
      }
    }
  }
</script>

<style scoped>
  .appearance-zoom {
    margin-top: 16px;
    padding-top: 16px;
    border-top: 1px solid hsl(var(--border) / 0.7);
  }

  .appearance-zoom-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 12px 16px;
  }

  .appearance-zoom-meta {
    display: grid;
    gap: 4px;
    min-width: 0;
  }

  .appearance-zoom-title {
    color: hsl(var(--foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 500;
  }

  .appearance-zoom-hint {
    margin: 0;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }

  .appearance-zoom-controls {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }

  .appearance-zoom-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 32px;
    height: 32px;
    padding: 0;
  }

  .appearance-zoom-icon {
    width: 15px;
    height: 15px;
  }

  .appearance-zoom-value {
    min-width: 48px;
    text-align: center;
    color: hsl(var(--foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-variant-numeric: tabular-nums;
  }
</style>
