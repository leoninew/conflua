<template>
  <section :id="sectionId" class="settings-section" :aria-labelledby="titleId">
    <header class="settings-card-header">
      <div class="settings-card-heading">
        <h2 :id="titleId" tabindex="-1">{{ title }}</h2>
        <slot name="titleSuffix" />
      </div>
      <slot name="actions" />
    </header>
    <div class="settings-card-body">
      <slot />
    </div>
  </section>
</template>

<script setup lang="ts">
  import { useId } from "vue";

  defineProps<{ title: string; sectionId: string }>();
  const titleId = useId();
</script>

<style scoped>
  .settings-section {
    min-width: 0;
    border-top: 1px solid hsl(var(--border));
    scroll-margin-block-start: 16px;
  }
  .settings-card-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px 12px;
    padding: 16px 0 10px;
  }
  .settings-card-heading {
    display: flex;
    align-items: baseline;
    flex-wrap: wrap;
    gap: 4px 10px;
  }
  .settings-card-header h2 {
    margin: 0;
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 600;
  }
  .settings-card-header h2:focus {
    outline: none;
  }
  .settings-card-header h2:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: 2px;
    border-radius: 4px;
  }
  .settings-card-body {
    padding: 0 0 24px;
  }
  @media (max-width: 480px) {
    .settings-card-header {
      padding: 14px 0 8px;
    }
    .settings-card-body {
      padding: 0 0 18px;
    }
  }
</style>
