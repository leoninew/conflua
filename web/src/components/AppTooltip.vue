<template>
  <TooltipProvider v-if="text || slots.content" :delay-duration="200">
    <TooltipRoot v-model:open="open">
      <TooltipTrigger as-child><slot /></TooltipTrigger>
      <TooltipPortal>
        <div class="app-tooltip-layer">
          <TooltipContent
            class="app-tooltip"
            :aria-label="text || undefined"
            :side-offset="6"
            :collision-padding="12"
          >
            <slot name="content">{{ text }}</slot>
            <TooltipArrow class="app-tooltip-arrow" />
          </TooltipContent>
        </div>
      </TooltipPortal>
    </TooltipRoot>
  </TooltipProvider>
  <slot v-else />
</template>

<script setup lang="ts">
  import {
    TooltipArrow,
    TooltipContent,
    TooltipPortal,
    TooltipProvider,
    TooltipRoot,
    TooltipTrigger,
  } from "reka-ui";
  import { useSlots } from "vue";

  defineProps<{ text?: string }>();
  const open = defineModel<boolean | undefined>("open");
  const slots = useSlots();
</script>

<style>
  .app-tooltip-layer {
    position: relative;
    z-index: 60;
  }

  .app-tooltip {
    max-width: min(320px, calc(100vw - 24px));
    padding: 10px 12px;
    border: 1px solid hsl(var(--border));
    border-radius: 8px;
    background: hsl(var(--popover));
    color: hsl(var(--popover-foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 400;
    overflow-wrap: anywhere;
    box-shadow: 0 4px 16px hsl(222 30% 10% / 0.12);
  }

  .app-tooltip-arrow {
    fill: hsl(var(--popover));
  }
</style>
