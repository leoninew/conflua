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
          <label :id="zoomLabelId" :for="zoomInputId" class="appearance-zoom-title">{{
            t("settings.zoomTitle")
          }}</label>
          <p class="appearance-zoom-hint">{{ t("settings.zoomHint") }}</p>
        </div>
        <div class="appearance-zoom-controls">
          <NumberFieldRoot
            :id="zoomInputId"
            class="appearance-zoom-field"
            :model-value="zoomRatio"
            :min="UI_ZOOM_MIN / 100"
            :max="UI_ZOOM_MAX / 100"
            :step="0.05"
            :step-snapping="true"
            :starting-value="UI_ZOOM_DEFAULT / 100"
            :format-options="ZOOM_FORMAT_OPTIONS"
            :locale="locale"
            :disable-wheel-change="true"
            :aria-labelledby="zoomLabelId"
            @update:model-value="handleZoomChange"
          >
            <NumberFieldDecrement
              class="appearance-zoom-step"
              data-zoom-action="out"
              :aria-label="t('settings.zoomOut')"
              :title="t('settings.zoomOut')"
            >
              <AppIcon name="minus" class="appearance-zoom-icon" />
            </NumberFieldDecrement>
            <NumberFieldInput
              class="appearance-zoom-input"
              data-testid="appearance-zoom-value"
              :aria-labelledby="zoomLabelId"
              @blur="handleZoomBlur"
            />
            <NumberFieldIncrement
              class="appearance-zoom-step"
              data-zoom-action="in"
              :aria-label="t('settings.zoomIn')"
              :title="t('settings.zoomIn')"
            >
              <AppIcon name="plus" class="appearance-zoom-icon" />
            </NumberFieldIncrement>
          </NumberFieldRoot>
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
  import {
    NumberFieldDecrement,
    NumberFieldIncrement,
    NumberFieldInput,
    NumberFieldRoot,
    RadioGroupItem,
    RadioGroupRoot,
  } from "reka-ui";
  import { computed, onBeforeUnmount, onMounted, ref, useId } from "vue";
  import { useI18n } from "vue-i18n";

  import AppIcon from "@/components/AppIcon.vue";
  import SettingsCard from "@/domains/settings/SettingsCard.vue";
  import { isAndroidShell } from "@/services/capacitorShell";
  import type { ThemePreference } from "@/services/preferencesApi";
  import { UI_ZOOM_DEFAULT, UI_ZOOM_MAX, UI_ZOOM_MIN, useUiZoom } from "@/services/uiZoom";
  import { usePreferencesStore } from "@/stores/preferences";
  import { useToastsStore } from "@/stores/toasts";

  const ZOOM_FORMAT_OPTIONS: Intl.NumberFormatOptions = {
    style: "percent",
  };

  const props = withDefaults(
    defineProps<{ sectionId: string; localOnly?: boolean; local?: boolean }>(),
    {
      localOnly: false,
      local: false,
    },
  );
  const { t, locale } = useI18n();
  const preferences = usePreferencesStore();
  const toasts = useToastsStore();
  const zoomLabelId = useId();
  const zoomInputId = useId();
  const mobileQuery =
    typeof window !== "undefined" && typeof window.matchMedia === "function"
      ? window.matchMedia("(max-width: 720px)")
      : undefined;
  const mobile = ref(mobileQuery?.matches ?? false);
  const showZoomControls = computed(() => !mobile.value && !isAndroidShell());
  const { zoom, isDefault, setZoom, resetZoom } = useUiZoom();
  const zoomRatio = computed(() => zoom.value / 100);
  const themeOptions = computed(
    () =>
      [
        { value: "system" as ThemePreference, label: t("settings.system"), icon: "monitor" },
        { value: "light" as ThemePreference, label: t("settings.light"), icon: "sun" },
        { value: "dark" as ThemePreference, label: t("settings.dark"), icon: "moon" },
      ] as const,
  );
  const loadFailed = computed(() => preferences.error?.key === "settings.loadFailed");

  function handleZoomChange(value: number | null | undefined): void {
    if (typeof value !== "number" || !Number.isFinite(value)) {
      return;
    }
    setZoom(Math.round(value * 100));
  }

  function handleZoomBlur(event: FocusEvent): void {
    const input = event.target as HTMLInputElement | null;
    if (input && !input.value.trim()) {
      input.value = `${zoom.value}%`;
    }
  }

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

  .appearance-zoom-field {
    display: inline-flex;
    align-items: center;
    height: 32px;
    border: 1px solid hsl(var(--input));
    border-radius: 6px;
    background: hsl(var(--card));
    overflow: hidden;
    transition: border-color 150ms;
  }

  .appearance-zoom-field:focus-within {
    border-color: hsl(var(--muted-foreground) / 0.65);
  }

  .appearance-zoom-step {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 30px;
    height: 100%;
    padding: 0;
    border: 0;
    background: transparent;
    color: hsl(var(--muted-foreground));
    cursor: pointer;
    transition:
      background-color 140ms ease,
      color 140ms ease;
  }

  .appearance-zoom-step:hover:not(:disabled) {
    background: hsl(var(--muted));
    color: hsl(var(--foreground));
  }

  .appearance-zoom-step:disabled {
    opacity: 0.4;
    cursor: not-allowed;
  }

  .appearance-zoom-input {
    width: 54px;
    height: 100%;
    padding: 0 4px;
    border: 0;
    border-inline: 1px solid hsl(var(--border) / 0.7);
    background: transparent;
    color: hsl(var(--foreground));
    font: inherit;
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-variant-numeric: tabular-nums;
    text-align: center;
    outline: none;
    box-shadow: none;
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
    width: 14px;
    height: 14px;
  }
</style>
