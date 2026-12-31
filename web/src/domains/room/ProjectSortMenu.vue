<template>
  <DropdownMenuRoot :open="open" @update:open="emit('update:open', $event)">
    <DropdownMenuTrigger as-child>
      <button
        type="button"
        class="project-sort-trigger"
        :class="{
          'is-mobile': variant === 'mobile',
          'mobile-project-sort-trigger': variant === 'mobile',
          'is-active': isTriggerActive,
        }"
        :aria-label="sortTriggerAriaLabel"
        :title="sortTriggerAriaLabel"
      >
        <span
          v-if="sortPreference.mode === 'default' && sortPreference.unreadFirst"
          class="navigation-message-dot project-sort-unread-dot"
          aria-hidden="true"
        />
        <AppIcon v-else :name="sortTriggerIcon" class="project-sort-icon" />
        <span class="project-sort-label">{{ sortTriggerShortLabel }}</span>
        <span
          v-if="sortPreference.unreadFirst && sortPreference.mode !== 'default'"
          class="navigation-message-dot project-sort-unread-dot"
          aria-hidden="true"
        />
        <span
          v-if="hasHiddenCollapsedActivity"
          class="navigation-message-dot project-sort-collapsed-dot"
          :class="{ 'mobile-project-sort-collapsed-dot': variant === 'mobile' }"
          aria-hidden="true"
        />
      </button>
    </DropdownMenuTrigger>
    <DropdownMenuPortal>
      <DropdownMenuContent
        class="room-switcher-menu project-sort-menu"
        :aria-label="t('navigation.sortProjects')"
        side="bottom"
        align="end"
        :side-offset="6"
        :collision-padding="12"
      >
        <DropdownMenuRadioGroup
          :model-value="sortPreference.mode"
          @update:model-value="handleSelectSortMode"
        >
          <DropdownMenuRadioItem
            v-for="option in sortModeOptions"
            :key="option.value"
            :value="option.value"
            class="room-menu-action project-sort-option"
          >
            <span class="project-sort-option-main">
              <AppIcon :name="option.icon" />
              <span>{{ option.label }}</span>
            </span>
            <span class="project-sort-check" aria-hidden="true">
              <DropdownMenuItemIndicator>
                <AppIcon name="check" />
              </DropdownMenuItemIndicator>
            </span>
          </DropdownMenuRadioItem>
        </DropdownMenuRadioGroup>
        <DropdownMenuSeparator class="project-sort-separator" />
        <DropdownMenuCheckboxItem
          :model-value="sortPreference.unreadFirst"
          class="room-menu-action project-sort-option"
          @update:model-value="handleToggleUnreadFirst"
        >
          <span class="project-sort-option-main">
            <span class="project-sort-option-dot" aria-hidden="true">
              <span class="navigation-message-dot" />
            </span>
            <span class="project-sort-option-label">{{ t("navigation.sortUnreadFirst") }}</span>
          </span>
          <span class="project-sort-check" aria-hidden="true">
            <DropdownMenuItemIndicator>
              <AppIcon name="check" />
            </DropdownMenuItemIndicator>
          </span>
        </DropdownMenuCheckboxItem>
        <DropdownMenuCheckboxItem
          :model-value="showCollapsed"
          class="room-menu-action project-sort-option"
          :aria-label="showCollapsedOptionAriaLabel"
          @update:model-value="handleToggleShowCollapsed"
        >
          <span class="project-sort-option-main">
            <AppIcon name="chevrons-up-down" />
            <span class="project-sort-option-label">{{ showCollapsedOptionLabel }}</span>
            <span
              v-if="hasHiddenCollapsedActivity"
              class="navigation-message-dot project-sort-collapsed-option-dot"
              :class="{ 'mobile-project-sort-collapsed-option-dot': variant === 'mobile' }"
              aria-hidden="true"
            />
          </span>
          <span class="project-sort-check" aria-hidden="true">
            <DropdownMenuItemIndicator>
              <AppIcon name="check" />
            </DropdownMenuItemIndicator>
          </span>
        </DropdownMenuCheckboxItem>
      </DropdownMenuContent>
    </DropdownMenuPortal>
  </DropdownMenuRoot>
</template>

<script setup lang="ts">
  import {
    DropdownMenuCheckboxItem,
    DropdownMenuContent,
    DropdownMenuItemIndicator,
    DropdownMenuPortal,
    DropdownMenuRadioGroup,
    DropdownMenuRadioItem,
    DropdownMenuRoot,
    DropdownMenuSeparator,
    DropdownMenuTrigger,
  } from "reka-ui";
  import { computed } from "vue";
  import { useI18n } from "vue-i18n";

  import AppIcon from "@/components/AppIcon.vue";
  import {
    isMobileProjectSortMode,
    type MobileProjectSortMode,
    type MobileProjectSortPreference,
  } from "@/domains/room/mobileProjectSort";

  type SortIconName =
    "arrow-up-down" | "arrow-down-a-z" | "arrow-up-z-a" | "clock-arrow-down" | "clock-arrow-up";

  const props = withDefaults(
    defineProps<{
      open: boolean;
      sortPreference: MobileProjectSortPreference;
      isCustomSort: boolean;
      showCollapsed: boolean;
      collapsedCount: number;
      hasHiddenCollapsedActivity: boolean;
      variant?: "desktop" | "mobile";
    }>(),
    {
      variant: "desktop",
    },
  );

  const emit = defineEmits<{
    "update:open": [open: boolean];
    selectMode: [mode: MobileProjectSortMode];
    toggleUnreadFirst: [checked: boolean];
    toggleShowCollapsed: [checked: boolean];
  }>();

  const { t } = useI18n();

  const isTriggerActive = computed(() => props.isCustomSort || props.showCollapsed);
  const showCollapsedOptionLabel = computed(() =>
    props.collapsedCount > 0
      ? t("navigation.showCollapsedProjectsCount", { count: props.collapsedCount })
      : t("navigation.showCollapsedProjects"),
  );
  const showCollapsedOptionAriaLabel = computed(() =>
    props.hasHiddenCollapsedActivity
      ? `${showCollapsedOptionLabel.value} · ${t("navigation.collapsedProjectsHaveUnread")}`
      : undefined,
  );

  const sortModeOptions = computed<
    readonly { value: MobileProjectSortMode; label: string; icon: SortIconName }[]
  >(() => [
    { value: "default", label: t("navigation.sortDefault"), icon: "arrow-up-down" },
    { value: "name-asc", label: t("navigation.sortNameAsc"), icon: "arrow-down-a-z" },
    { value: "name-desc", label: t("navigation.sortNameDesc"), icon: "arrow-up-z-a" },
    { value: "created-asc", label: t("navigation.sortCreatedAsc"), icon: "clock-arrow-down" },
    { value: "created-desc", label: t("navigation.sortCreatedDesc"), icon: "clock-arrow-up" },
  ]);

  const sortTriggerIcon = computed<SortIconName>(() => {
    if (props.sortPreference.mode === "name-asc") {
      return "arrow-down-a-z";
    }
    if (props.sortPreference.mode === "name-desc") {
      return "arrow-up-z-a";
    }
    if (props.sortPreference.mode === "created-asc") {
      return "clock-arrow-down";
    }
    if (props.sortPreference.mode === "created-desc") {
      return "clock-arrow-up";
    }
    return "arrow-up-down";
  });

  const sortTriggerShortLabel = computed(() => {
    if (props.sortPreference.mode === "name-asc") {
      return t("navigation.sortNameAscShort");
    }
    if (props.sortPreference.mode === "name-desc") {
      return t("navigation.sortNameDescShort");
    }
    if (props.sortPreference.mode === "created-asc") {
      return t("navigation.sortCreatedAscShort");
    }
    if (props.sortPreference.mode === "created-desc") {
      return t("navigation.sortCreatedDescShort");
    }
    if (props.sortPreference.unreadFirst) {
      return t("navigation.sortUnreadShort");
    }
    return t("navigation.sortDefaultShort");
  });

  const sortTriggerAriaLabel = computed(() => {
    const { mode, unreadFirst } = props.sortPreference;
    const base =
      mode === "default" && unreadFirst
        ? t("navigation.sortProjectsAria", { label: t("navigation.sortUnreadFirst") })
        : unreadFirst
          ? t("navigation.sortProjectsWithUnreadAria", { label: sortTriggerShortLabel.value })
          : t("navigation.sortProjectsAria", { label: sortTriggerShortLabel.value });
    const notes: string[] = [];
    if (props.showCollapsed) {
      notes.push(t("navigation.showingCollapsedProjects"));
    }
    if (props.hasHiddenCollapsedActivity) {
      notes.push(t("navigation.collapsedProjectsHaveUnread"));
    }
    return notes.length ? `${base} · ${notes.join(" · ")}` : base;
  });

  function handleSelectSortMode(value: unknown): void {
    if (!isMobileProjectSortMode(value)) {
      return;
    }
    emit("selectMode", value);
  }

  function handleToggleUnreadFirst(checked: boolean | "indeterminate"): void {
    emit("toggleUnreadFirst", checked === true);
  }

  function handleToggleShowCollapsed(checked: boolean | "indeterminate"): void {
    emit("toggleShowCollapsed", checked === true);
  }
</script>

<style scoped>
  .project-sort-trigger {
    position: relative;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 5px;
    flex: none;
    min-width: 40px;
    min-height: 38px;
    padding: 0 10px;
    border: 1px solid hsl(var(--input));
    border-radius: var(--radius-sm);
    background: hsl(var(--card));
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 500;
    white-space: nowrap;
    cursor: pointer;
    transition:
      border-color 150ms,
      background-color 150ms,
      color 150ms;
  }
  .project-sort-trigger.is-mobile {
    min-width: 44px;
    min-height: 44px;
  }
  .project-sort-trigger:hover,
  .project-sort-trigger[aria-expanded="true"] {
    background: hsl(var(--muted));
  }
  .project-sort-trigger.is-active {
    border-color: hsl(var(--primary) / 0.45);
    background: var(--selection-background);
    color: hsl(var(--primary));
  }
  .project-sort-trigger.is-active:hover,
  .project-sort-trigger.is-active[aria-expanded="true"] {
    border-color: hsl(var(--primary) / 0.6);
  }
  .project-sort-trigger:focus-visible {
    outline: 1px solid hsl(var(--muted-foreground) / 0.7);
    outline-offset: 2px;
  }
  .project-sort-trigger.is-mobile:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: -2px;
  }
  .project-sort-icon {
    flex: none;
    width: 15px;
    height: 15px;
    color: hsl(var(--muted-foreground));
  }
  .project-sort-trigger.is-active .project-sort-icon {
    color: hsl(var(--primary));
  }
  .project-sort-unread-dot {
    flex: none;
  }
  .project-sort-collapsed-dot {
    position: absolute;
    top: 4px;
    right: 4px;
    pointer-events: none;
  }
  :global(.room-switcher-menu.project-sort-menu) {
    min-width: 196px;
    max-width: min(280px, calc(100vw - 24px));
  }
  :global(.project-sort-option) {
    justify-content: space-between;
  }
  :global(.project-sort-option[data-state="checked"]) {
    color: hsl(var(--primary));
    font-weight: 500;
  }
  :global(.project-sort-option[data-state="checked"] svg) {
    color: hsl(var(--primary));
  }
  :global(.project-sort-option-main) {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }
  :global(.project-sort-option-main svg) {
    flex: none;
  }
  :global(.project-sort-option-label) {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  :global(.project-sort-collapsed-option-dot) {
    flex: none;
  }
  :global(.project-sort-option-dot) {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 16px;
    height: 16px;
    flex: none;
  }
  :global(.project-sort-check) {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 16px;
    height: 16px;
    flex: none;
    color: hsl(var(--primary));
  }
  :global(.project-sort-check svg) {
    width: 15px;
    height: 15px;
  }
  :global(.project-sort-separator) {
    height: 1px;
    margin: 4px 6px;
    background: hsl(var(--border));
  }
</style>
