<template>
  <div class="setup-field">
    <label :for="id">{{ label }}</label>
    <SelectRoot
      v-model="model"
      v-model:open="open"
      :disabled="disabled"
      :multiple="Array.isArray(model)"
    >
      <div
        ref="selectControl"
        :class="{ 'app-select-tag-control': Array.isArray(model) }"
        :data-invalid="Array.isArray(model) && invalid ? '' : undefined"
        :data-disabled="Array.isArray(model) && disabled ? '' : undefined"
        @click="openFromControl"
      >
        <ul v-if="selectedOptions.length" class="app-select-tags" role="list">
          <li v-for="(option, index) in selectedOptions" :key="option.value" :title="option.label">
            <span>{{ option.tagLabel ?? option.label }}</span>
            <button
              type="button"
              class="app-select-remove"
              :aria-label="t('common.removeSelection', { label: option.tagLabel ?? option.label })"
              :disabled="disabled"
              @click.stop="removeSelection(index)"
            >
              <AppIcon name="close" />
            </button>
          </li>
        </ul>
        <SelectTrigger
          :id="id"
          class="app-select-trigger"
          :aria-invalid="invalid || undefined"
          :aria-describedby="describedBy"
        >
          <SelectValue v-if="!Array.isArray(model)" :placeholder="placeholder">
            {{ selectedSingleLabel || placeholder }}
          </SelectValue>
          <SelectValue v-else v-show="!selectedOptions.length" :placeholder="placeholder" />
          <SelectIcon><AppIcon name="chevron-down" /></SelectIcon>
        </SelectTrigger>
      </div>
      <SelectPortal>
        <SelectContent
          class="app-select-content"
          :class="{ 'app-select-multiple': Array.isArray(model) }"
          :aria-multiselectable="Array.isArray(model) || undefined"
          :reference="Array.isArray(model) ? (selectControl ?? undefined) : undefined"
          position="popper"
          :side-offset="4"
          :collision-padding="12"
        >
          <SelectViewport class="app-select-viewport">
            <SelectItem
              v-for="option in options"
              :key="option.value"
              :value="option.value"
              :disabled="option.disabled"
              class="app-select-item"
            >
              <SelectItemText :class="{ 'app-select-option-label': Array.isArray(model) }">
                <span
                  :title="Array.isArray(model) ? option.label : undefined"
                  :style="{
                    paddingInlineStart: `${Math.min(option.depth ?? 0, 6) * 0.75}rem`,
                  }"
                >
                  {{ option.label }}
                </span>
              </SelectItemText>
              <SelectItemIndicator v-if="Array.isArray(model)" class="app-select-selected-mark">
                <AppIcon name="check" />
              </SelectItemIndicator>
            </SelectItem>
          </SelectViewport>
        </SelectContent>
      </SelectPortal>
    </SelectRoot>
    <slot />
  </div>
</template>

<script setup lang="ts" generic="Value extends string | string[] = string">
  import {
    SelectContent,
    SelectIcon,
    SelectItem,
    SelectItemIndicator,
    SelectItemText,
    SelectPortal,
    SelectRoot,
    SelectTrigger,
    SelectValue,
    SelectViewport,
  } from "reka-ui";
  import { computed, nextTick, ref, useTemplateRef } from "vue";
  import { useI18n } from "vue-i18n";

  import AppIcon from "@/components/AppIcon.vue";

  export type AppSelectOption = {
    value: string;
    label: string;
    tagLabel?: string;
    depth?: number;
    disabled?: boolean;
  };

  const props = defineProps<{
    id: string;
    label: string;
    placeholder: string;
    options: AppSelectOption[];
    disabled?: boolean;
    invalid?: boolean;
    describedBy?: string;
  }>();
  const model = defineModel<Value>({ required: true });
  const { t } = useI18n();
  const open = ref(false);
  const selectControl = useTemplateRef<HTMLDivElement>("selectControl");
  const selectedSingleLabel = computed<string>(() => {
    if (Array.isArray(model.value) || !model.value) {
      return "";
    }
    return props.options.find((option) => option.value === model.value)?.label ?? model.value;
  });
  const selectedOptions = computed<AppSelectOption[]>(() => {
    if (!Array.isArray(model.value)) {
      return [];
    }
    const optionsByValue = new Map(props.options.map((option) => [option.value, option]));
    return model.value.map((value) => optionsByValue.get(value) ?? { value, label: value });
  });

  function openFromControl(event: MouseEvent): void {
    if (!Array.isArray(model.value) || props.disabled || !(event.target instanceof Element)) {
      return;
    }
    if (event.target.closest(".app-select-trigger")) {
      return;
    }
    selectControl.value?.querySelector<HTMLButtonElement>(".app-select-trigger")?.focus();
    open.value = true;
  }

  async function removeSelection(index: number): Promise<void> {
    if (!Array.isArray(model.value)) {
      return;
    }
    model.value = model.value.filter((_, selectedIndex) => selectedIndex !== index) as Value;
    await nextTick();
    const buttons = selectControl.value?.querySelectorAll<HTMLButtonElement>(".app-select-remove");
    const nextButton = buttons?.[index] ?? buttons?.[index - 1];
    const trigger = selectControl.value?.querySelector<HTMLButtonElement>(".app-select-trigger");
    (nextButton ?? trigger)?.focus();
  }

  defineExpose({
    selectedSingleLabel,
    selectedOptions,
  });
</script>

<style scoped>
  .app-select-tag-control {
    display: flex;
    align-items: flex-start;
    min-width: 0;
    border: 1px solid hsl(var(--input));
    border-radius: 6px;
    background: hsl(var(--card));
  }

  .app-select-tag-control:focus-within {
    border-color: hsl(var(--muted-foreground) / 0.65);
  }

  .app-select-tag-control[data-invalid] {
    border-color: hsl(var(--destructive));
  }

  .app-select-tag-control[data-disabled] {
    opacity: 0.6;
  }

  .app-select-tag-control[data-disabled] .app-select-trigger:disabled {
    opacity: 1;
  }

  .app-select-tag-control .app-select-trigger {
    flex: 1;
    min-width: 0;
    border: 0;
  }

  .app-select-tags {
    display: flex;
    flex: 1;
    flex-wrap: wrap;
    gap: 4px;
    min-width: 0;
    padding: 5px 0 5px 6px;
  }

  .app-select-tags + .app-select-trigger {
    flex: 0 0 auto;
    width: auto;
  }

  .app-select-tags li {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    max-width: 100%;
    padding-inline-start: 8px;
    border-radius: 4px;
    background: hsl(var(--muted));
    font-size: var(--font-size-caption);
    overflow-wrap: anywhere;
  }

  .app-select-remove {
    display: grid;
    flex-shrink: 0;
    width: 24px;
    height: 26px;
    place-items: center;
    border-radius: 4px;
    color: hsl(var(--muted-foreground));
  }

  .app-select-remove:hover:not(:disabled),
  .app-select-remove:focus-visible {
    background: hsl(var(--foreground) / 0.08);
    color: hsl(var(--foreground));
  }

  .app-select-remove :deep(svg) {
    width: 12px;
    height: 12px;
  }

  :global(.app-select-content.app-select-multiple) {
    width: var(--reka-popper-anchor-width);
    min-width: 0;
  }

  :global(.app-select-multiple .app-select-viewport) {
    max-height: min(280px, var(--reka-select-content-available-height));
  }

  :global(.app-select-multiple .app-select-item) {
    justify-content: space-between;
    gap: 8px;
  }

  :global(.app-select-multiple .app-select-option-label) {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .app-select-selected-mark {
    display: flex;
    flex: 0 0 16px;
  }

  .app-select-selected-mark :deep(svg) {
    width: 16px;
    height: 16px;
  }
</style>
