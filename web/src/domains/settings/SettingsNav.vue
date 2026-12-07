<template>
  <nav class="settings-index" :aria-label="label">
    <ul class="settings-index-list">
      <li v-for="item in items" :key="item.id">
        <a
          :href="`#settings-${item.id}`"
          class="settings-index-link"
          :aria-current="activeId === item.id ? 'location' : undefined"
          @click.prevent="emit('select', item.id)"
        >
          <AppIcon v-if="item.icon" :name="item.icon" />
          <span>{{ t(item.label) }}</span>
        </a>
      </li>
    </ul>
  </nav>
</template>

<script setup lang="ts">
  import { useI18n } from "vue-i18n";

  import AppIcon from "@/components/AppIcon.vue";

  export type SettingsNavIcon = InstanceType<typeof AppIcon>["$props"]["name"];
  export interface SettingsNavItem {
    id: string;
    label: string;
    icon?: SettingsNavIcon;
  }

  defineProps<{
    label: string;
    items: SettingsNavItem[];
    activeId: string;
  }>();
  const emit = defineEmits<{ select: [id: string] }>();
  const { t } = useI18n();
</script>

<style scoped>
  .settings-index {
    position: sticky;
    top: 16px;
    align-self: start;
    padding-inline-end: 12px;
    border-inline-end: 1px solid hsl(var(--border));
  }
  .settings-index-list {
    display: flex;
    flex-direction: column;
    gap: 2px;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .settings-index-link {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 36px;
    padding: 6px 10px;
    border-inline-start: 2px solid transparent;
    border-radius: 0 6px 6px 0;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 400;
    text-decoration: none;
    overflow-wrap: anywhere;
  }
  .settings-index-link:hover,
  .settings-index-link[aria-current="location"] {
    background: hsl(var(--muted));
    color: hsl(var(--foreground));
  }
  .settings-index-link[aria-current="location"] {
    border-inline-start-color: hsl(var(--primary));
    font-weight: 500;
  }
  .settings-index-link:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: -2px;
  }
  .settings-index-link :deep(svg) {
    flex: none;
    width: 16px;
    height: 16px;
  }
  @media (max-width: 640px) {
    .settings-index {
      display: none;
    }
  }
</style>
