<template>
  <TooltipProvider v-if="text || shortcutKeys.length > 0 || slots.content" :delay-duration="200">
    <TooltipRoot v-model:open="open" ignore-non-keyboard-focus>
      <TooltipTrigger as-child><slot /></TooltipTrigger>
      <TooltipPortal>
        <div class="app-tooltip-layer">
          <TooltipContent
            :class="['app-tooltip', contentClass]"
            :aria-label="text || undefined"
            :side-offset="6"
            :collision-padding="12"
          >
            <slot name="content">
              <span v-if="shortcutKeys.length > 0" class="app-tooltip-shortcut-row">
                <span v-if="text">{{ text }}</span>
                <span class="app-tooltip-keys" aria-hidden="true">
                  <kbd
                    v-for="(key, index) in shortcutKeys"
                    :key="`${index}:${key}`"
                    class="app-tooltip-kbd"
                  >
                    {{ key }}
                  </kbd>
                </span>
              </span>
              <template v-else>{{ text }}</template>
            </slot>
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
  import { computed, useSlots } from "vue";

  const props = defineProps<{
    text?: string;
    shortcut?: string | readonly string[];
    contentClass?: string;
  }>();
  const open = defineModel<boolean | undefined>("open");
  const slots = useSlots();

  const shortcutKeys = computed<string[]>(() => {
    if (!props.shortcut) {
      return [];
    }
    if (typeof props.shortcut === "string") {
      const trimmed = props.shortcut.trim();
      return trimmed ? [trimmed] : [];
    }
    return props.shortcut.map((key) => key.trim()).filter(Boolean);
  });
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
    border-radius: var(--radius-md);
    background: hsl(var(--popover));
    color: hsl(var(--popover-foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 400;
    overflow-wrap: anywhere;
    box-shadow: var(--shadow-md);
  }

  .app-tooltip-shortcut-row {
    display: inline-flex;
    align-items: center;
    gap: 8px;
  }

  .app-tooltip-keys {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    flex-shrink: 0;
  }

  .app-tooltip-kbd {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 18px;
    height: 18px;
    padding: 0 5px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-xs);
    background: hsl(var(--muted) / 0.85);
    color: hsl(var(--muted-foreground));
    font-family: inherit;
    font-size: var(--font-size-micro);
    line-height: 1;
    font-weight: 500;
  }

  .app-tooltip-arrow {
    fill: hsl(var(--popover));
  }
</style>
