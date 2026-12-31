<template>
  <template v-if="shuttle && (shuttle.visible.value || shuttle.loading.value)">
    <template v-if="variant === 'desktop'">
      <button
        v-if="!shuttle.visible.value"
        type="button"
        class="icon-button project-shuttle-trigger is-loading"
        disabled
        aria-busy="true"
        :title="t('shuttle.loading')"
        :aria-label="t('shuttle.loading')"
      >
        <AppSpinner class="project-shuttle-trigger-icon" />
      </button>
      <DropdownMenuRoot
        v-else
        :modal="false"
        :open="desktopMenuOpen"
        @update:open="handleDesktopOpenChange"
      >
        <DropdownMenuTrigger
          class="icon-button project-shuttle-trigger"
          :disabled="Boolean(shuttle.switchingKey.value)"
          :title="triggerTitle"
          :aria-label="triggerAriaLabel"
          :aria-keyshortcuts="shuttleAriaKeyshortcuts"
        >
          <AppSpinner
            v-if="Boolean(shuttle.switchingKey.value)"
            class="project-shuttle-trigger-icon"
          />
          <ArrowLeftRight
            v-else
            :size="20"
            :stroke-width="1.7"
            aria-hidden="true"
            focusable="false"
          />
        </DropdownMenuTrigger>
        <DropdownMenuPortal>
          <DropdownMenuContent
            class="room-switcher-menu project-shuttle-menu"
            :class="{ 'is-keyboard-nav': keyboardNavActive }"
            side="bottom"
            align="end"
            :side-offset="6"
            :collision-padding="12"
            :aria-label="t('shuttle.menuAria')"
            loop
            @keydown="handleDesktopMenuKeydown"
            @pointermove="handleDesktopMenuPointerMove"
            @open-auto-focus="handleDesktopOpenAutoFocus"
            @close-auto-focus="handleDesktopCloseAutoFocus"
          >
            <div
              class="project-shuttle-repo-header"
              :title="shuttle.repositoryKey.value ?? undefined"
            >
              <AppIcon name="git-branch" class="project-shuttle-repo-icon" />
              <span class="project-shuttle-repo-name">{{ shuttle.repositoryShortName.value }}</span>
              <button
                type="button"
                class="project-shuttle-refresh-button"
                :disabled="shuttle.refreshing.value"
                :title="shuttle.refreshing.value ? t('shuttle.refreshing') : t('shuttle.refresh')"
                :aria-label="
                  shuttle.refreshing.value ? t('shuttle.refreshing') : t('shuttle.refresh')
                "
                @click.stop="shuttle.refreshNow()"
              >
                <AppIcon
                  name="refresh"
                  class="project-shuttle-refresh-icon"
                  :class="{ 'is-spinning': shuttle.refreshing.value }"
                />
              </button>
            </div>
            <DropdownMenuSeparator class="project-shuttle-separator" />
            <div class="project-shuttle-list">
              <DropdownMenuItem
                v-for="item in shuttleItems"
                :key="item.key"
                class="project-shuttle-item"
                :class="{
                  'is-active': item.room.isCurrentRoom,
                  'is-offline': !item.entry.isCurrentDevice && item.entry.liveStatus === 'offline',
                }"
                :aria-current="item.room.isCurrentRoom ? 'true' : undefined"
                :title="formatSingleItemTitle(item.entry, item.room)"
                :aria-label="formatSingleItemTitle(item.entry, item.room)"
                @select="handleSelect(item.entry, item.room)"
              >
                <AppIcon :name="item.entry.modeIcon" class="project-shuttle-item-icon" />
                <span class="project-shuttle-item-main">
                  <span class="project-shuttle-item-label">{{ item.primaryLabel }}</span>
                  <span v-if="item.secondaryLabel" class="project-shuttle-subitem-path">{{
                    item.secondaryLabel
                  }}</span>
                </span>
                <AppSpinner
                  v-if="isRoomSwitching(item.entry, item.room)"
                  class="device-status-spinner"
                />
                <span
                  v-else-if="
                    !item.entry.isCurrentDevice && item.entry.liveStatus === 'unauthorized'
                  "
                  class="status-badge"
                  data-tone="warning"
                >
                  {{ t("shuttle.unauthorized") }}
                </span>
                <span
                  v-else-if="!item.entry.isCurrentDevice && item.entry.liveStatus === 'checking'"
                  class="device-live-status project-shuttle-live-status"
                  data-status="checking"
                  aria-busy="true"
                  aria-hidden="true"
                >
                  <AppSpinner class="device-status-spinner" />
                </span>
                <span
                  v-else-if="!item.entry.isCurrentDevice && item.entry.liveStatus === 'offline'"
                  class="device-live-status project-shuttle-live-status"
                  data-status="offline"
                  :title="t('peers.liveStatus.offline')"
                  aria-hidden="true"
                >
                  <span class="device-live-status-label">
                    {{ t("peers.liveStatus.offline") }}
                  </span>
                </span>
              </DropdownMenuItem>
            </div>
          </DropdownMenuContent>
        </DropdownMenuPortal>
      </DropdownMenuRoot>
    </template>

    <template v-else>
      <button
        v-if="!shuttle.visible.value"
        type="button"
        class="icon-button project-shuttle-mobile-trigger is-loading"
        disabled
        aria-busy="true"
        :title="t('shuttle.loading')"
        :aria-label="t('shuttle.loading')"
      >
        <AppSpinner class="project-shuttle-mobile-spinner" />
      </button>
      <template v-else>
        <button
          type="button"
          class="icon-button project-shuttle-mobile-trigger"
          :disabled="Boolean(shuttle.switchingKey.value)"
          :title="triggerTitle"
          :aria-label="triggerAriaLabel"
          :aria-expanded="sheetOpen"
          @click="openMobileSheet"
        >
          <AppSpinner
            v-if="Boolean(shuttle.switchingKey.value)"
            class="project-shuttle-mobile-spinner"
          />
          <ArrowLeftRight
            v-else
            :size="20"
            :stroke-width="1.7"
            aria-hidden="true"
            focusable="false"
          />
        </button>
        <AppSheet
          :open="sheetOpen"
          :title="t('shuttle.title')"
          :busy="Boolean(shuttle.switchingKey.value)"
          content-class="project-shuttle-sheet"
          @update:open="sheetOpen = $event"
        >
          <div
            class="project-shuttle-repo-header is-sheet"
            :title="shuttle.repositoryKey.value ?? undefined"
          >
            <AppIcon name="git-branch" class="project-shuttle-repo-icon" />
            <span class="project-shuttle-repo-name">{{ shuttle.repositoryShortName.value }}</span>
            <button
              type="button"
              class="project-shuttle-refresh-button"
              :disabled="shuttle.refreshing.value"
              :title="shuttle.refreshing.value ? t('shuttle.refreshing') : t('shuttle.refresh')"
              :aria-label="
                shuttle.refreshing.value ? t('shuttle.refreshing') : t('shuttle.refresh')
              "
              @click.stop="shuttle.refreshNow()"
            >
              <AppIcon
                name="refresh"
                class="project-shuttle-refresh-icon"
                :class="{ 'is-spinning': shuttle.refreshing.value }"
              />
            </button>
          </div>
          <div class="project-shuttle-sheet-list" role="list" :aria-label="t('shuttle.menuAria')">
            <button
              v-for="item in shuttleItems"
              :key="item.key"
              type="button"
              role="listitem"
              class="project-shuttle-sheet-item"
              :class="{
                'is-active': item.room.isCurrentRoom,
                'is-offline': !item.entry.isCurrentDevice && item.entry.liveStatus === 'offline',
              }"
              :aria-current="item.room.isCurrentRoom ? 'true' : undefined"
              :title="formatSingleItemTitle(item.entry, item.room)"
              :aria-label="formatSingleItemTitle(item.entry, item.room)"
              :disabled="Boolean(shuttle.switchingKey.value)"
              @click="handleMobileSelect(item.entry, item.room)"
            >
              <AppIcon :name="item.entry.modeIcon" class="project-shuttle-item-icon" />
              <span class="project-shuttle-item-main">
                <span class="project-shuttle-item-label">{{ item.primaryLabel }}</span>
                <span v-if="item.secondaryLabel" class="project-shuttle-subitem-path">{{
                  item.secondaryLabel
                }}</span>
              </span>
              <AppSpinner
                v-if="isRoomSwitching(item.entry, item.room)"
                class="device-status-spinner"
              />
              <span
                v-else-if="!item.entry.isCurrentDevice && item.entry.liveStatus === 'unauthorized'"
                class="status-badge"
                data-tone="warning"
              >
                {{ t("shuttle.unauthorized") }}
              </span>
              <span
                v-else-if="!item.entry.isCurrentDevice && item.entry.liveStatus === 'checking'"
                class="device-live-status project-shuttle-live-status"
                data-status="checking"
                aria-busy="true"
                aria-hidden="true"
              >
                <AppSpinner class="device-status-spinner" />
              </span>
              <span
                v-else-if="!item.entry.isCurrentDevice && item.entry.liveStatus === 'offline'"
                class="device-live-status project-shuttle-live-status"
                data-status="offline"
                :title="t('peers.liveStatus.offline')"
                aria-hidden="true"
              >
                <span class="device-live-status-label">
                  {{ t("peers.liveStatus.offline") }}
                </span>
              </span>
            </button>
          </div>
        </AppSheet>
      </template>
    </template>
  </template>
</template>

<script setup lang="ts">
  import { ArrowLeftRight } from "@lucide/vue";
  import {
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuPortal,
    DropdownMenuRoot,
    DropdownMenuSeparator,
    DropdownMenuTrigger,
  } from "reka-ui";
  import { computed, onActivated, onDeactivated, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";

  import AppIcon from "@/components/AppIcon.vue";
  import AppSheet from "@/components/AppSheet.vue";
  import AppSpinner from "@/components/AppSpinner.vue";
  import type { ShuttleDeviceEntry, ShuttleRoomItem } from "@/domains/remote/projectShuttle";
  import { useOptionalProjectShuttle } from "@/domains/remote/useProjectShuttle";
  import {
    formatAriaKeyshortcuts,
    formatShortcutText,
    useKeyboardShortcut,
  } from "@/services/keyboardShortcuts";

  const props = defineProps<{
    variant: "desktop" | "mobile";
  }>();

  const { t } = useI18n();
  const shuttle = useOptionalProjectShuttle();
  const sheetOpen = ref(false);
  const desktopMenuOpen = ref(false);
  const keyboardNavActive = ref(false);
  const keepAliveActive = ref(true);
  const KEYBOARD_NAV_KEYS = new Set(["ArrowUp", "ArrowDown", "Home", "End"]);
  let openedByShortcut = false;
  let suppressCloseAutoFocus = false;
  let previousFocus: HTMLElement | null = null;

  const shuttleShortcutText = computed(() =>
    props.variant === "desktop" ? formatShortcutText("shuttle-project-device") : "",
  );
  const shuttleAriaKeyshortcuts = computed(() =>
    props.variant === "desktop" ? formatAriaKeyshortcuts("shuttle-project-device") : undefined,
  );
  const baseTriggerTitle = computed(() => {
    const repo = shuttle?.repositoryShortName.value;
    return repo ? `${t("shuttle.title")} · ${repo}` : t("shuttle.title");
  });
  const triggerTitle = computed(() =>
    shuttleShortcutText.value
      ? `${baseTriggerTitle.value} (${shuttleShortcutText.value})`
      : baseTriggerTitle.value,
  );

  interface FlatShuttleItem {
    key: string;
    entry: ShuttleDeviceEntry;
    room: ShuttleRoomItem;
    primaryLabel: string;
    secondaryLabel: string | null;
  }

  const shuttleItems = computed<FlatShuttleItem[]>(() =>
    (shuttle?.entries.value ?? []).flatMap((entry) =>
      entry.rooms.map((room) => ({
        key: `${entry.key}:${room.id}`,
        entry,
        room,
        primaryLabel: entry.label,
        secondaryLabel: entry.rooms.length > 1 ? room.pathSummary || null : null,
      })),
    ),
  );

  const triggerAriaLabel = computed(() =>
    t("shuttle.buttonAria", { count: shuttle?.deviceCount.value ?? 0 }),
  );

  function isRoomSwitching(entry: ShuttleDeviceEntry, room: ShuttleRoomItem): boolean {
    const active = shuttle?.switchingKey.value;
    if (!active) {
      return false;
    }
    if (active === `${entry.key}:${room.id}`) {
      return true;
    }
    return (
      entry.switchPayload.kind === "android" && active === `android:${entry.switchPayload.deviceId}`
    );
  }

  function formatSingleItemTitle(entry: ShuttleDeviceEntry, room: ShuttleRoomItem): string {
    const parts = [entry.label];
    if (room.rawWorkspacePath || room.workspacePath) {
      parts.push(room.rawWorkspacePath || room.workspacePath);
    }
    if (!entry.isCurrentDevice && entry.liveStatus === "offline") {
      parts.push(t("peers.liveStatus.offline"));
    } else if (!entry.isCurrentDevice && entry.liveStatus === "unauthorized") {
      parts.push(t("shuttle.unauthorized"));
    }
    return parts.join(" · ");
  }

  onActivated(() => {
    keepAliveActive.value = true;
  });
  onDeactivated(() => {
    keepAliveActive.value = false;
    openedByShortcut = false;
    suppressCloseAutoFocus = false;
    previousFocus = null;
    keyboardNavActive.value = false;
    desktopMenuOpen.value = false;
  });
  watch(desktopMenuOpen, (open) => {
    if (!open) {
      keyboardNavActive.value = false;
    }
  });

  function handleDesktopOpenChange(open: boolean): void {
    keyboardNavActive.value = false;
    desktopMenuOpen.value = open;
    if (open) {
      shuttle?.refreshOnOpen();
    }
  }

  function handleDesktopMenuKeydown(event: KeyboardEvent): void {
    if (event.altKey || event.ctrlKey || event.metaKey || event.isComposing) {
      return;
    }
    if (KEYBOARD_NAV_KEYS.has(event.key)) {
      keyboardNavActive.value = true;
    }
  }

  function handleDesktopMenuPointerMove(): void {
    if (keyboardNavActive.value) {
      keyboardNavActive.value = false;
    }
  }

  function toggleDesktopMenuByShortcut(): void {
    if (desktopMenuOpen.value) {
      handleDesktopOpenChange(false);
      return;
    }
    openedByShortcut = true;
    suppressCloseAutoFocus = false;
    previousFocus =
      typeof document !== "undefined" && document.activeElement instanceof HTMLElement
        ? document.activeElement
        : null;
    handleDesktopOpenChange(true);
  }

  function handleDesktopOpenAutoFocus(event: Event): void {
    if (!openedByShortcut) {
      return;
    }
    const contentEl =
      event.target instanceof HTMLElement
        ? event.target
        : event.currentTarget instanceof HTMLElement
          ? event.currentTarget
          : null;
    if (!contentEl) {
      return;
    }
    const targetItem =
      contentEl.querySelector<HTMLElement>(
        '[data-reka-collection-item][aria-current="true"]:not([data-disabled])',
      ) ?? contentEl.querySelector<HTMLElement>("[data-reka-collection-item]:not([data-disabled])");
    if (targetItem) {
      event.preventDefault();
      targetItem.focus();
    }
  }

  function handleDesktopCloseAutoFocus(event: Event): void {
    const wasShortcut = openedByShortcut;
    const restoreTarget = previousFocus;
    openedByShortcut = false;
    previousFocus = null;
    if (suppressCloseAutoFocus) {
      suppressCloseAutoFocus = false;
      event.preventDefault();
      return;
    }
    if (wasShortcut && restoreTarget?.isConnected) {
      event.preventDefault();
      restoreTarget.focus();
    }
  }

  useKeyboardShortcut("shuttle-project-device", toggleDesktopMenuByShortcut, {
    enabled: () =>
      props.variant === "desktop" &&
      keepAliveActive.value &&
      Boolean(shuttle?.visible.value && !shuttle.switchingKey.value),
    allowWhenModalOpen: () => desktopMenuOpen.value,
  });

  function openMobileSheet(): void {
    sheetOpen.value = true;
    shuttle?.refreshOnOpen();
  }

  function handleSelect(entry: ShuttleDeviceEntry, room: ShuttleRoomItem): void {
    if (!shuttle || room.isCurrentRoom) {
      return;
    }
    suppressCloseAutoFocus = true;
    desktopMenuOpen.value = false;
    void shuttle.shuttleTo(entry, room);
  }

  async function handleMobileSelect(
    entry: ShuttleDeviceEntry,
    room: ShuttleRoomItem,
  ): Promise<void> {
    if (!shuttle) {
      return;
    }
    if (room.isCurrentRoom) {
      sheetOpen.value = false;
      return;
    }
    const switched = await shuttle.shuttleTo(entry, room);
    if (switched) {
      sheetOpen.value = false;
    }
  }

  defineExpose({
    desktopMenuOpen,
    keyboardNavActive,
    handleDesktopMenuKeydown,
    handleDesktopMenuPointerMove,
    handleDesktopOpenAutoFocus,
    handleDesktopCloseAutoFocus,
    handleSelect,
  });
</script>

<style scoped>
  .project-shuttle-trigger {
    transition:
      background-color 140ms ease,
      color 140ms ease,
      opacity 140ms ease;
    animation: project-shuttle-trigger-in 150ms ease-out;
  }
  .project-shuttle-trigger[data-state="open"] {
    background: hsl(var(--muted));
    color: hsl(var(--foreground));
  }
  .project-shuttle-trigger:disabled {
    cursor: wait;
  }
  .project-shuttle-trigger.is-loading:disabled {
    opacity: 0.72;
  }
  .project-shuttle-trigger-icon {
    width: 16px;
    height: 16px;
  }

  .project-shuttle-mobile-trigger {
    flex: none;
    width: 32px;
    height: 32px;
    animation: project-shuttle-trigger-in 150ms ease-out;
  }
  .project-shuttle-mobile-trigger.is-loading:disabled {
    opacity: 0.72;
  }
  .project-shuttle-mobile-trigger :deep(svg) {
    width: 20px;
    height: 20px;
  }
  .project-shuttle-mobile-spinner {
    width: 18px;
    height: 18px;
  }

  @keyframes project-shuttle-trigger-in {
    from {
      opacity: 0;
      transform: scale(0.9);
    }
    to {
      opacity: 1;
      transform: scale(1);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .project-shuttle-trigger,
    .project-shuttle-mobile-trigger {
      animation: none;
    }
  }
</style>

<style>
  .room-switcher-menu.project-shuttle-menu {
    width: clamp(236px, 268px, 304px);
    min-width: min(236px, calc(100vw - 24px));
    max-width: calc(100vw - 24px);
    padding: 6px;
    border-radius: var(--radius-sm);
    transform-origin: var(--reka-dropdown-menu-content-transform-origin, top right);
  }
  .room-switcher-menu.project-shuttle-menu[data-state="open"] {
    animation: project-shuttle-menu-in 150ms cubic-bezier(0.16, 1, 0.3, 1);
  }
  .room-switcher-menu.project-shuttle-menu[data-side="top"][data-state="open"] {
    animation: project-shuttle-menu-in-top 150ms cubic-bezier(0.16, 1, 0.3, 1);
  }
  .room-switcher-menu.project-shuttle-menu[data-state="closed"] {
    animation: project-shuttle-menu-out 110ms ease-in;
  }
  @keyframes project-shuttle-menu-in {
    from {
      opacity: 0;
      transform: translateY(-4px) scale(0.96);
    }
    to {
      opacity: 1;
      transform: translateY(0) scale(1);
    }
  }
  @keyframes project-shuttle-menu-in-top {
    from {
      opacity: 0;
      transform: translateY(4px) scale(0.96);
    }
    to {
      opacity: 1;
      transform: translateY(0) scale(1);
    }
  }
  @keyframes project-shuttle-menu-out {
    from {
      opacity: 1;
      transform: translateY(0) scale(1);
    }
    to {
      opacity: 0;
      transform: translateY(-3px) scale(0.97);
    }
  }
  .project-shuttle-repo-header {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    padding: 4px 6px 5px 8px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  .project-shuttle-repo-header.is-sheet {
    padding: 0 2px 10px;
    border-bottom: 1px solid hsl(var(--border) / 0.7);
    margin-bottom: 8px;
  }
  .project-shuttle-repo-icon {
    flex: none;
    width: 13px;
    height: 13px;
  }
  .project-shuttle-repo-name {
    flex: 1 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .project-shuttle-refresh-button {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
    width: 22px;
    height: 22px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-xs);
    background: transparent;
    color: hsl(var(--muted-foreground));
    cursor: pointer;
    transition:
      background-color 120ms ease,
      color 120ms ease;
  }
  .project-shuttle-refresh-button:hover:not(:disabled) {
    background: hsl(var(--muted));
    color: hsl(var(--foreground));
  }
  .project-shuttle-refresh-button:focus-visible {
    outline: 1px solid hsl(var(--muted-foreground) / 0.7);
    outline-offset: 1px;
  }
  .project-shuttle-refresh-button:disabled {
    opacity: 0.7;
    cursor: wait;
  }
  .project-shuttle-repo-header.is-sheet .project-shuttle-refresh-button {
    width: 36px;
    height: 36px;
    margin: -7px -6px -7px 0;
  }
  .project-shuttle-repo-header.is-sheet .project-shuttle-refresh-icon {
    width: 16px;
    height: 16px;
  }
  .project-shuttle-refresh-icon {
    width: 13px;
    height: 13px;
  }
  .project-shuttle-refresh-icon.is-spinning {
    animation: project-shuttle-spin 900ms linear infinite;
  }
  @keyframes project-shuttle-spin {
    from {
      transform: rotate(0deg);
    }
    to {
      transform: rotate(360deg);
    }
  }
  .project-shuttle-separator {
    height: 1px;
    margin: 2px 2px 5px;
    background: hsl(var(--border) / 0.7);
  }
  .project-shuttle-list {
    display: grid;
    gap: 2px;
    max-height: min(280px, 46vh);
    overflow-y: auto;
  }
  .project-shuttle-item,
  .project-shuttle-sheet-item {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    min-width: 0;
    min-height: 34px;
    padding: 6px 8px;
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: hsl(var(--foreground));
    font-size: var(--font-size-body);
    line-height: 1.35;
    text-align: left;
    cursor: pointer;
    outline: none;
    transition:
      background-color 120ms ease,
      color 120ms ease,
      opacity 120ms ease;
  }
  .project-shuttle-sheet-item {
    min-height: 44px;
    padding: 8px 10px;
  }
  .project-shuttle-item:hover:not(.is-active),
  .project-shuttle-item[data-highlighted]:not(.is-active),
  .project-shuttle-sheet-item:hover:not(.is-active):not(:disabled) {
    background: hsl(var(--muted) / 0.78);
  }
  .project-shuttle-item.is-active,
  .project-shuttle-sheet-item.is-active {
    background: var(--selection-background);
    color: hsl(var(--primary));
    font-weight: 500;
  }
  .project-shuttle-menu.is-keyboard-nav .project-shuttle-item[data-highlighted] {
    outline: 1.5px dashed hsl(var(--primary));
    outline-offset: -2px;
  }
  .project-shuttle-item.is-offline .project-shuttle-item-icon,
  .project-shuttle-item.is-offline .project-shuttle-item-main,
  .project-shuttle-sheet-item.is-offline .project-shuttle-item-icon,
  .project-shuttle-sheet-item.is-offline .project-shuttle-item-main {
    opacity: 0.62;
    transition: opacity 120ms ease;
  }
  .project-shuttle-item.is-offline:hover .project-shuttle-item-icon,
  .project-shuttle-item.is-offline:hover .project-shuttle-item-main,
  .project-shuttle-item.is-offline[data-highlighted] .project-shuttle-item-icon,
  .project-shuttle-item.is-offline[data-highlighted] .project-shuttle-item-main,
  .project-shuttle-sheet-item.is-offline:hover .project-shuttle-item-icon,
  .project-shuttle-sheet-item.is-offline:hover .project-shuttle-item-main {
    opacity: 0.92;
  }
  .project-shuttle-item-icon {
    flex: none;
    width: 15px;
    height: 15px;
    color: hsl(var(--muted-foreground));
  }
  .project-shuttle-item.is-active .project-shuttle-item-icon,
  .project-shuttle-sheet-item.is-active .project-shuttle-item-icon {
    color: hsl(var(--primary));
  }
  .project-shuttle-item-main {
    flex: 1 1 auto;
    min-width: 0;
    display: grid;
    gap: 1px;
  }
  .project-shuttle-item-label {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .project-shuttle-subitem-path {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-caption);
    line-height: 1.3;
    font-weight: 400;
    color: hsl(var(--muted-foreground));
  }
  .project-shuttle-item.is-active .project-shuttle-subitem-path,
  .project-shuttle-sheet-item.is-active .project-shuttle-subitem-path {
    color: hsl(var(--primary) / 0.78);
  }
  .project-shuttle-live-status {
    margin-left: auto;
  }
  .project-shuttle-sheet-list {
    display: grid;
    gap: 4px;
    padding-bottom: 4px;
  }
  @media (prefers-reduced-motion: reduce) {
    .room-switcher-menu.project-shuttle-menu[data-state="open"],
    .room-switcher-menu.project-shuttle-menu[data-side="top"][data-state="open"],
    .room-switcher-menu.project-shuttle-menu[data-state="closed"] {
      animation: none;
    }
  }
</style>
