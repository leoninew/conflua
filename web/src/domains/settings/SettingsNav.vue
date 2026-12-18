<template>
  <nav class="settings-index" :aria-label="label">
    <div v-for="group in groups" :key="group.id" class="settings-index-group">
      <div v-if="!group.hideTitle" class="settings-index-group-title">{{ t(group.label) }}</div>
      <ul class="settings-index-list">
        <li v-for="item in group.items" :key="item.id">
          <a
            :href="`#settings-${item.id}`"
            class="settings-index-link"
            :aria-current="
              activeGroup === group.id && activeId === item.id ? 'location' : undefined
            "
            @click.prevent="emit('select', group.id, item.id, $event.detail === 0)"
          >
            <AppIcon v-if="item.icon" :name="item.icon" />
            <span class="settings-index-link-label">{{ t(item.label) }}</span>
            <span v-if="item.badge" class="settings-index-badge">{{ item.badge }}</span>
            <span v-else-if="item.hint" class="settings-index-hint">{{ t(item.hint) }}</span>
          </a>
        </li>
      </ul>
    </div>
  </nav>
</template>

<script setup lang="ts">
  import { useI18n } from "vue-i18n";

  import AppIcon from "@/components/AppIcon.vue";
  import type { SettingsGroupId } from "@/domains/settings/settingsNavigation";

  export type SettingsNavIcon = InstanceType<typeof AppIcon>["$props"]["name"];
  export interface SettingsNavItem {
    id: string;
    label: string;
    icon?: SettingsNavIcon;
    badge?: string | number;
    hint?: string;
  }
  export interface SettingsNavGroup {
    id: SettingsGroupId;
    label: string;
    hideTitle?: boolean;
    items: SettingsNavItem[];
  }

  defineProps<{
    label: string;
    groups: SettingsNavGroup[];
    activeGroup: SettingsGroupId;
    activeId: string;
  }>();
  const emit = defineEmits<{ select: [group: SettingsGroupId, id: string, keyboard: boolean] }>();
  const { t } = useI18n();
</script>

<style scoped>
  .settings-index {
    position: sticky;
    top: 16px;
    align-self: start;
    display: grid;
    gap: 18px;
    padding-inline-end: 14px;
    border-inline-end: 1px solid hsl(var(--border));
  }
  .settings-index-group {
    display: grid;
    gap: 4px;
  }
  .settings-index-group-title {
    padding: 0 10px 2px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 500;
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
  }
  .settings-index-link-label {
    flex: 1 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .settings-index-badge {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
    min-width: 20px;
    height: 20px;
    padding: 0 5px;
    border-radius: 4px;
    background: hsl(var(--warning) / 0.18);
    color: hsl(var(--warning));
    font-size: var(--font-size-micro);
    line-height: var(--line-height-micro);
    font-weight: 400;
    font-variant-numeric: tabular-nums;
  }
  .settings-index-hint {
    flex: none;
    color: hsl(var(--muted-foreground) / 0.8);
    font-size: var(--font-size-micro);
    line-height: var(--line-height-micro);
    white-space: nowrap;
  }
  .settings-index-link:hover,
  .settings-index-link[aria-current="location"] {
    background: hsl(var(--muted));
    color: hsl(var(--foreground));
  }
  .settings-index-link[aria-current="location"] {
    border-inline-start-color: hsl(var(--primary));
    background: var(--selection-background);
    color: hsl(var(--primary));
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
  @media (max-width: 720px) {
    .settings-index {
      display: none;
    }
  }
</style>
