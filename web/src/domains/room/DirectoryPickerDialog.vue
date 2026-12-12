<template>
  <component
    :is="mobile ? AppSheet : AppDialog"
    :open="open"
    :title="t('directoryPicker.title')"
    :busy="false"
    :content-class="mobile ? 'directory-picker-sheet' : 'directory-picker-dialog'"
    @close="close"
  >
    <div class="directory-picker-shell">
      <div
        v-if="hasQuickLocations"
        class="directory-picker-shortcuts"
        role="group"
        :aria-label="t('directoryPicker.quickLocations')"
      >
        <button
          v-if="listing?.homePath"
          type="button"
          class="directory-picker-chip"
          :class="{ 'is-active': isCurrentPath(listing.homePath) }"
          :title="formatDirectoryDisplayPath(listing.homePath)"
          :disabled="loading"
          @click="navigateTo(listing.homePath)"
        >
          <AppIcon name="folder-open" class="directory-picker-chip-icon" />
          <span>{{ t("directoryPicker.home") }}</span>
        </button>
        <template v-if="listing && listing.roots.length > 1">
          <button
            v-for="root in listing.roots"
            :key="root.path"
            type="button"
            class="directory-picker-chip"
            :class="{ 'is-active': isRootActive(root.path) }"
            :title="formatDirectoryDisplayPath(root.path)"
            :disabled="loading"
            @click="navigateTo(root.path)"
          >
            {{ root.name }}
          </button>
        </template>
        <button
          v-for="quick in extraQuickPaths"
          :key="quick.path"
          type="button"
          class="directory-picker-chip"
          :class="{ 'is-active': isCurrentPath(quick.path) }"
          :title="formatDirectoryDisplayPath(quick.path)"
          :disabled="loading"
          @click="navigateTo(quick.path)"
        >
          <AppIcon name="folder" class="directory-picker-chip-icon" />
          <span class="directory-picker-chip-label">{{ quick.label }}</span>
        </button>
      </div>

      <div class="directory-picker-nav">
        <button
          type="button"
          class="icon-button directory-picker-nav-btn"
          :disabled="!canGoUp"
          :aria-label="t('directoryPicker.parentDirectory')"
          :title="t('directoryPicker.parentDirectory')"
          @click="goUp"
        >
          <AppIcon name="arrow-left" />
        </button>
        <nav
          ref="breadcrumbsNav"
          class="directory-picker-breadcrumbs"
          :aria-label="t('directoryPicker.breadcrumbs')"
        >
          <template v-for="(crumb, index) in breadcrumbs" :key="crumb.path">
            <AppIcon v-if="index > 0" name="chevron" class="directory-picker-crumb-sep" />
            <button
              type="button"
              class="directory-picker-crumb"
              :class="{ 'is-current': index === breadcrumbs.length - 1 }"
              :aria-current="index === breadcrumbs.length - 1 ? 'location' : undefined"
              :disabled="loading"
              :title="formatDirectoryDisplayPath(crumb.path)"
              @click="navigateTo(crumb.path)"
            >
              {{ crumb.label }}
            </button>
          </template>
        </nav>
        <button
          type="button"
          class="icon-button directory-picker-nav-btn"
          :disabled="loading"
          :aria-label="t('directoryPicker.refresh')"
          :title="t('directoryPicker.refresh')"
          @click="refresh"
        >
          <AppIcon name="refresh" />
        </button>
      </div>

      <div class="directory-picker-toolbar">
        <AppInput
          v-model="searchQuery"
          class="directory-picker-search"
          :disabled="!listing"
          :placeholder="t('directoryPicker.filterPlaceholder')"
          :aria-label="t('directoryPicker.filterLabel')"
          :clear-label="t('directoryPicker.clearFilter')"
          autocomplete="off"
          @keydown.enter.prevent
        />
        <AppCheckbox
          v-model="includeHidden"
          class="directory-picker-hidden-toggle"
          :disabled="loading"
        >
          {{ t("directoryPicker.showHidden") }}
        </AppCheckbox>
      </div>

      <div v-if="listing?.fallbackFrom" class="directory-picker-notice" role="status">
        <AppIcon name="info" class="directory-picker-notice-icon" />
        <span>{{ t("directoryPicker.fallbackNotice", { path: listing.fallbackFrom }) }}</span>
      </div>

      <div v-if="listing?.truncated" class="directory-picker-notice" role="status">
        <AppIcon name="info" class="directory-picker-notice-icon" />
        <span>{{ t("directoryPicker.truncatedNotice", { count: listing.entries.length }) }}</span>
      </div>

      <div v-if="error && listing" class="directory-picker-inline-error" role="alert">
        <span class="directory-picker-inline-error-text">{{ translateMessage(error) }}</span>
        <AppButton variant="secondary" :disabled="loading" @click="retry">
          {{ t("common.retry") }}
        </AppButton>
      </div>

      <div class="directory-picker-content">
        <div v-if="loading && !listing" class="directory-picker-state">
          <AppLoading>{{ t("directoryPicker.loading") }}</AppLoading>
        </div>
        <div v-else-if="error && !listing" class="directory-picker-state" role="alert">
          <p class="field-error directory-picker-error-text">{{ translateMessage(error) }}</p>
          <AppButton variant="secondary" @click="retry">
            {{ t("common.retry") }}
          </AppButton>
        </div>
        <template v-else-if="listing">
          <ul v-if="filteredEntries.length" class="directory-picker-list" role="list">
            <li v-for="entry in filteredEntries" :key="entry.path" class="directory-picker-row">
              <button
                type="button"
                class="directory-picker-item"
                :class="{ 'is-hidden': entry.hidden }"
                :disabled="loading"
                @click="navigateTo(entry.path)"
              >
                <AppIcon name="folder" class="directory-picker-folder-icon" />
                <span class="directory-picker-item-name" :title="entry.name">{{ entry.name }}</span>
                <span v-if="entry.hidden" class="status-badge">
                  {{ t("directoryPicker.hiddenBadge") }}
                </span>
                <span v-if="isOccupied(entry.path)" class="status-badge" data-tone="info">
                  {{ t("directoryPicker.occupiedBadge") }}
                </span>
                <AppIcon name="chevron" class="directory-picker-item-chevron" />
              </button>
            </li>
          </ul>
          <p v-else class="directory-picker-empty" role="status">
            {{
              t(
                listing.entries.length > 0 && searchQuery.trim()
                  ? "directoryPicker.noMatchingEntries"
                  : "directoryPicker.emptyDirectory",
              )
            }}
          </p>
        </template>
      </div>

      <footer class="directory-picker-footer">
        <div class="directory-picker-current">
          <span class="directory-picker-current-label">{{
            t("directoryPicker.currentDirectory")
          }}</span>
          <span class="directory-picker-current-path" :title="currentDisplayPath">
            {{ currentDisplayPath || "—" }}
          </span>
        </div>
        <div class="directory-picker-actions">
          <AppButton variant="secondary" @click="close">
            {{ t("common.cancel") }}
          </AppButton>
          <AppButton variant="primary" :disabled="!canConfirm" @click="confirmSelection">
            {{ t("directoryPicker.selectCurrent") }}
          </AppButton>
        </div>
      </footer>
    </div>
  </component>
</template>

<script setup lang="ts">
  import { computed, nextTick, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";

  import AppButton from "@/components/AppButton.vue";
  import AppCheckbox from "@/components/AppCheckbox.vue";
  import AppDialog from "@/components/AppDialog.vue";
  import AppIcon from "@/components/AppIcon.vue";
  import AppInput from "@/components/AppInput.vue";
  import AppLoading from "@/components/AppLoading.vue";
  import AppSheet from "@/components/AppSheet.vue";
  import {
    formatDirectoryDisplayPath,
    normalizeDirectoryCompareKey,
    useDirectoryPicker,
    useDirectoryPickerViewport,
  } from "@/domains/room/directoryPicker";
  import { translateMessage } from "@/i18n";

  const props = defineProps<{
    open: boolean;
    initialPath?: string;
    quickPaths?: readonly string[];
    occupiedPaths?: readonly string[];
  }>();
  const emit = defineEmits<{
    close: [];
    select: [path: string];
  }>();

  const { t } = useI18n();
  const breadcrumbsNav = ref<HTMLElement>();
  const { mobile } = useDirectoryPickerViewport();

  const {
    listing,
    loading,
    error,
    searchQuery,
    includeHidden,
    breadcrumbs,
    filteredEntries,
    extraQuickPaths,
    currentDisplayPath,
    canGoUp,
    canConfirm,
    isOccupied,
    isCurrentPath,
    navigateTo,
    goUp,
    refresh,
    retry,
    confirmSelection,
    close,
  } = useDirectoryPicker({
    open: () => props.open,
    initialPath: () => props.initialPath,
    quickPaths: () => props.quickPaths,
    occupiedPaths: () => props.occupiedPaths,
    onClose: () => emit("close"),
    onSelect: (path) => emit("select", path),
  });

  const hasQuickLocations = computed(
    () =>
      Boolean(listing.value?.homePath) ||
      (listing.value?.roots.length ?? 0) > 1 ||
      extraQuickPaths.value.length > 0,
  );

  function isRootActive(rootPath: string): boolean {
    const current = listing.value?.currentPath;
    if (!current) {
      return false;
    }
    const currentKey = normalizeDirectoryCompareKey(current);
    const rootKey = normalizeDirectoryCompareKey(rootPath);
    return currentKey === rootKey || currentKey.startsWith(rootKey);
  }

  watch(
    () => listing.value?.currentPath,
    async () => {
      await nextTick();
      const element = breadcrumbsNav.value;
      if (element) {
        element.scrollLeft = element.scrollWidth;
      }
    },
  );
</script>

<style>
  .dialog-overlay:has(+ .directory-picker-dialog),
  .app-sheet-overlay:has(+ .directory-picker-sheet) {
    z-index: 54;
  }

  .app-dialog.directory-picker-dialog {
    z-index: 55;
    display: flex;
    flex-direction: column;
    width: min(560px, calc(100vw - 32px));
    height: min(620px, calc(100dvh - 48px));
    overflow: hidden;
  }

  .app-dialog.directory-picker-dialog > .dialog-heading {
    flex-shrink: 0;
    margin-bottom: 12px;
  }

  .app-sheet.directory-picker-sheet {
    z-index: 55;
    height: min(82dvh, calc(var(--app-viewport-height, 100dvh) - env(safe-area-inset-top) - 16px));
  }

  .app-sheet.directory-picker-sheet > .app-sheet-body {
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }
</style>

<style scoped>
  .directory-picker-shell {
    display: flex;
    flex-direction: column;
    flex: 1 1 auto;
    min-height: 0;
    gap: 10px;
  }

  .directory-picker-shortcuts {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
    overflow-x: auto;
    padding-bottom: 2px;
    scrollbar-width: thin;
  }

  .directory-picker-chip {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    flex: none;
    max-width: 180px;
    min-height: 30px;
    padding: 4px 10px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--background) / 0.6);
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 500;
    white-space: nowrap;
  }

  .directory-picker-chip:hover:not(:disabled) {
    background: hsl(var(--muted));
  }

  .directory-picker-chip.is-active {
    border-color: hsl(var(--primary) / 0.45);
    background: var(--selection-background);
    color: hsl(var(--primary));
  }

  .directory-picker-chip-icon {
    flex: none;
    width: 14px;
    height: 14px;
    color: hsl(var(--muted-foreground));
  }

  .directory-picker-chip.is-active .directory-picker-chip-icon {
    color: hsl(var(--primary));
  }

  .directory-picker-chip-label {
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .directory-picker-nav {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
    padding: 4px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--background) / 0.5);
  }

  .directory-picker-nav-btn {
    flex: none;
    width: 32px;
    height: 32px;
  }

  .directory-picker-nav-btn :deep(svg) {
    width: 16px;
    height: 16px;
  }

  .directory-picker-breadcrumbs {
    display: flex;
    align-items: center;
    gap: 2px;
    flex: 1 1 auto;
    min-width: 0;
    overflow-x: auto;
    scrollbar-width: none;
  }

  .directory-picker-breadcrumbs::-webkit-scrollbar {
    display: none;
  }

  .directory-picker-crumb-sep {
    flex: none;
    width: 14px;
    height: 14px;
    color: hsl(var(--muted-foreground));
  }

  .directory-picker-crumb {
    flex: none;
    max-width: 180px;
    min-height: 28px;
    padding: 2px 6px;
    border: 0;
    border-radius: var(--radius-xs);
    background: transparent;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 400;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .directory-picker-crumb:hover:not(:disabled) {
    background: hsl(var(--muted));
    color: hsl(var(--foreground));
  }

  .directory-picker-crumb.is-current {
    color: hsl(var(--foreground));
    font-weight: 500;
  }

  .directory-picker-toolbar {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-shrink: 0;
  }

  .directory-picker-search {
    flex: 1 1 auto;
  }

  .directory-picker-hidden-toggle {
    flex: none;
    white-space: nowrap;
  }

  .directory-picker-notice {
    display: flex;
    align-items: flex-start;
    gap: 6px;
    flex-shrink: 0;
    padding: 7px 10px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--muted) / 0.55);
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }

  .directory-picker-notice-icon {
    flex: none;
    width: 15px;
    height: 15px;
    margin-top: 2px;
    color: hsl(var(--primary));
  }

  .directory-picker-inline-error {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-shrink: 0;
    padding: 8px 10px;
    border: 1px solid hsl(var(--destructive) / 0.35);
    border-radius: var(--radius-sm);
    background: hsl(var(--destructive) / 0.06);
  }

  .directory-picker-inline-error-text {
    color: hsl(var(--destructive));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    overflow-wrap: anywhere;
  }

  .directory-picker-content {
    flex: 1 1 auto;
    min-height: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--card));
  }

  .directory-picker-state {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 12px;
    min-height: 180px;
    height: 100%;
    padding: 20px 16px;
    text-align: center;
  }

  .directory-picker-error-text {
    margin: 0;
    max-width: 360px;
  }

  .directory-picker-list {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .directory-picker-row + .directory-picker-row {
    border-top: 1px solid hsl(var(--border) / 0.7);
  }

  .directory-picker-item {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    min-height: 40px;
    padding: 8px 12px;
    border: 0;
    background: transparent;
    color: hsl(var(--foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 400;
    text-align: left;
  }

  .directory-picker-item:hover:not(:disabled) {
    background: hsl(var(--muted) / 0.7);
  }

  .directory-picker-item.is-hidden .directory-picker-folder-icon,
  .directory-picker-item.is-hidden .directory-picker-item-name {
    opacity: 0.72;
  }

  .directory-picker-folder-icon {
    flex: none;
    width: 18px;
    height: 18px;
    color: hsl(var(--primary));
  }

  .directory-picker-item-name {
    flex: 1 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .directory-picker-item-chevron {
    flex: none;
    width: 16px;
    height: 16px;
    color: hsl(var(--muted-foreground));
  }

  .directory-picker-empty {
    margin: 0;
    padding: 28px 16px;
    text-align: center;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }

  .directory-picker-footer {
    display: flex;
    flex-direction: column;
    gap: 10px;
    flex-shrink: 0;
    padding-top: 10px;
    border-top: 1px solid hsl(var(--border));
  }

  .directory-picker-current {
    display: grid;
    gap: 2px;
    min-width: 0;
  }

  .directory-picker-current-label {
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }

  .directory-picker-current-path {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 500;
  }

  .directory-picker-actions {
    display: flex;
    justify-content: flex-end;
    gap: 10px;
  }

  @media (max-width: 720px), (hover: none), (pointer: coarse) {
    .directory-picker-chip {
      min-height: 36px;
    }

    .directory-picker-nav-btn {
      width: 38px;
      height: 38px;
    }

    .directory-picker-crumb {
      min-height: 34px;
      padding: 4px 8px;
    }

    .directory-picker-item {
      min-height: 44px;
      padding: 10px 12px;
    }
  }

  @media (max-width: 480px) {
    .directory-picker-toolbar {
      flex-direction: column;
      align-items: stretch;
      gap: 8px;
    }

    .directory-picker-hidden-toggle {
      align-self: flex-start;
    }

    .directory-picker-actions {
      display: grid;
      grid-template-columns: minmax(0, 1fr) minmax(0, 1.4fr);
    }

    .directory-picker-actions :deep(.app-button) {
      min-height: 42px;
      width: 100%;
    }
  }
</style>
