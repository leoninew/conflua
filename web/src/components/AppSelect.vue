<template>
  <div class="setup-field">
    <label :for="id">{{ label }}</label>
    <SelectRoot v-model="model" :disabled="disabled">
      <SelectTrigger
        :id="id"
        class="app-select-trigger"
        :aria-invalid="invalid || undefined"
        :aria-describedby="describedBy"
      >
        <SelectValue :placeholder="placeholder" />
        <SelectIcon><AppIcon name="chevron-down" /></SelectIcon>
      </SelectTrigger>
      <SelectPortal>
        <SelectContent
          class="app-select-content"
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
              <SelectItemText>
                <span
                  :style="{
                    paddingInlineStart: `${Math.min(option.depth ?? 0, 6) * 0.75}rem`,
                  }"
                >
                  {{ option.label }}
                </span>
              </SelectItemText>
            </SelectItem>
          </SelectViewport>
        </SelectContent>
      </SelectPortal>
    </SelectRoot>
    <slot />
  </div>
</template>

<script setup lang="ts">
  import {
    SelectContent,
    SelectIcon,
    SelectItem,
    SelectItemText,
    SelectPortal,
    SelectRoot,
    SelectTrigger,
    SelectValue,
    SelectViewport,
  } from "reka-ui";

  import AppIcon from "@/components/AppIcon.vue";

  export type AppSelectOption = {
    value: string;
    label: string;
    depth?: number;
    disabled?: boolean;
  };

  defineProps<{
    id: string;
    label: string;
    placeholder: string;
    options: AppSelectOption[];
    disabled?: boolean;
    invalid?: boolean;
    describedBy?: string;
  }>();
  const model = defineModel<string>({ required: true });
</script>
