<template>
  <section class="sidebar-section" :aria-label="title">
    <header class="room-panel-heading sidebar-section-heading">
      <h2 class="room-panel-title">{{ title }}</h2>
      <div class="sidebar-section-actions">
        <slot name="actions" />
        <button
          v-if="actionLabel"
          type="button"
          class="icon-button"
          :aria-label="actionLabel"
          :title="actionLabel"
          :disabled="busy || creating"
          @click="$emit('create')"
        >
          <AppSpinner v-if="creating" />
          <AppIcon v-else name="plus" />
        </button>
      </div>
    </header>
    <slot />
  </section>
</template>

<script setup lang="ts">
  import AppIcon from "@/components/AppIcon.vue";
  import AppSpinner from "@/components/AppSpinner.vue";

  defineProps<{
    title: string;
    actionLabel?: string;
    busy: boolean;
    creating?: boolean;
  }>();
  defineEmits<{ create: [] }>();
</script>
