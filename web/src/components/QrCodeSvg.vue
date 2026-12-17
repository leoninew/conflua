<template>
  <div v-if="geometry" class="qr-code-frame">
    <svg
      class="qr-code-svg"
      role="img"
      :aria-label="label"
      :width="size"
      :height="size"
      :viewBox="geometry.viewBox"
      shape-rendering="crispEdges"
    >
      <rect width="100%" height="100%" fill="#ffffff" />
      <path :d="geometry.pathData" fill="#0f172a" />
    </svg>
  </div>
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
  .qr-code-frame {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 6px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-md);
    background: #ffffff;
    box-shadow: var(--shadow-sm, none);
  }
  .qr-code-svg {
    display: block;
    max-width: 100%;
    height: auto;
  }
</style>
