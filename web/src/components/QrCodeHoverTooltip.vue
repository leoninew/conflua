<template>
  <AppTooltip v-if="trimmedValue" content-class="qr-hover-tooltip">
    <slot />
    <template #content>
      <QrCodeSvg :value="trimmedValue" :label="label" :size="size" />
    </template>
  </AppTooltip>
  <slot v-else />
</template>

<script setup lang="ts">
  import { computed } from "vue";

  import AppTooltip from "@/components/AppTooltip.vue";
  import QrCodeSvg from "@/components/QrCodeSvg.vue";

  const props = withDefaults(
    defineProps<{
      value?: string | null;
      label: string;
      size?: number;
    }>(),
    {
      value: undefined,
      size: 156,
    },
  );

  const trimmedValue = computed(() => props.value?.trim() ?? "");
</script>

<style>
  .app-tooltip.qr-hover-tooltip {
    max-width: none;
    padding: 0;
    overflow: hidden;
    background: #ffffff;
  }
  .app-tooltip.qr-hover-tooltip .app-tooltip-arrow {
    fill: #ffffff;
  }
</style>
