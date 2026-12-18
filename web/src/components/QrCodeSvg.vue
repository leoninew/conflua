<template>
  <svg
    v-if="geometry"
    class="qr-code-svg"
    role="img"
    :aria-label="label"
    :width="size"
    :height="size"
    :style="{ width: `${size}px`, height: `${size}px` }"
    :viewBox="geometry.viewBox"
    shape-rendering="crispEdges"
  >
    <rect width="100%" height="100%" fill="#ffffff" />
    <path :d="geometry.pathData" fill="#0f172a" />
  </svg>
</template>

<script setup lang="ts">
  import { computed } from "vue";

  import { renderQrSvg, type QrSvgGeometry } from "@/utils/qrCode";

  const props = withDefaults(
    defineProps<{
      value: string;
      label: string;
      size?: number;
      quietZone?: number;
    }>(),
    {
      size: 176,
      quietZone: 4,
    },
  );

  const geometry = computed<QrSvgGeometry | null>(() => {
    try {
      return renderQrSvg(props.value, { quietZone: props.quietZone });
    } catch {
      return null;
    }
  });
</script>

<style scoped>
  .qr-code-svg {
    display: block;
    flex: none;
  }
</style>
