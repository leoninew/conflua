<template>
  <template v-if="shuttle && shuttle.visible.value">
    <DropdownMenuRoot
      v-if="variant === 'desktop'"
      :modal="false"
      @update:open="handleDesktopOpenChange"
    >
      <AppTooltip :text="triggerTitle">
        <DropdownMenuTrigger
          class="project-shuttle-trigger"
          :class="{ 'is-compact': compact }"
          :disabled="Boolean(shuttle.switchingKey.value)"
          :aria-label="triggerAriaLabel"
        >
          <AppSpinner
            v-if="Boolean(shuttle.switchingKey.value)"
            class="project-shuttle-trigger-icon"
          />
          <ArrowLeftRight
            v-else
            :size="14"
            :stroke-width="1.8"
            class="project-shuttle-trigger-icon"
            aria-hidden="true"
          />
          <span class="project-shuttle-trigger-label">{{ t("shuttle.buttonLabel") }}</span>
          <span class="project-shuttle-trigger-count" aria-hidden="true">{{
            shuttle.deviceCount.value
          }}</span>
        </DropdownMenuTrigger>
      </AppTooltip>
      <DropdownMenuPortal>
        <DropdownMenuContent
          class="room-switcher-menu project-shuttle-menu"
          side="bottom"
          align="end"
          :side-offset="6"
          :collision-padding="12"
          :aria-label="t('shuttle.menuAria')"
        >
          <div
            class="project-shuttle-repo-header"
            :title="shuttle.repositoryKey.value ?? undefined"
          >
            <AppIcon name="git-branch" class="project-shuttle-repo-icon" />
            <span class="project-shuttle-repo-name">{{ shuttle.repositoryShortName.value }}</span>
            <AppSpinner v-if="shuttle.refreshing.value" class="project-shuttle-refresh-spinner" />
          </div>
          <DropdownMenuSeparator class="project-shuttle-separator" />
          <div class="project-shuttle-list">
            <template v-for="entry in shuttle.entries.value" :key="entry.key">
              <DropdownMenuItem
                v-if="entry.rooms.length === 1"
                class="project-shuttle-item"
                :class="{
                  'is-active': entry.rooms[0].isCurrentRoom,
                  'is-offline': !entry.isCurrentDevice && entry.liveStatus === 'offline',
                }"
                :aria-current="entry.rooms[0].isCurrentRoom ? 'true' : undefined"
                :title="formatSingleItemTitle(entry, entry.rooms[0])"
                @select="handleSelect(entry, entry.rooms[0])"
              >
                <AppIcon :name="entry.modeIcon" class="project-shuttle-item-icon" />
                <span class="project-shuttle-item-main">
                  <span class="project-shuttle-item-label">{{ entry.label }}</span>
                </span>
                <AppSpinner
                  v-if="isRoomSwitching(entry, entry.rooms[0])"
                  class="device-status-spinner"
                />
                <AppIcon
                  v-else-if="entry.rooms[0].isCurrentRoom"
                  name="check"
                  class="project-shuttle-check"
                />
                <span
                  v-else-if="entry.liveStatus === 'unauthorized'"
                  class="status-badge"
                  data-tone="warning"
                >
                  {{ t("shuttle.unauthorized") }}
                </span>
                <span
                  v-else-if="entry.liveStatus === 'checking'"
                  class="device-live-status project-shuttle-live-status"
                  data-status="checking"
                  aria-busy="true"
                  aria-hidden="true"
                >
                  <AppSpinner class="device-status-spinner" />
                </span>
                <span
                  v-else-if="entry.liveStatus === 'online' || entry.liveStatus === 'offline'"
                  class="device-live-status project-shuttle-live-status"
                  :data-status="entry.liveStatus"
                  :title="t(`peers.liveStatus.${entry.liveStatus}`)"
                  aria-hidden="true"
                >
                  <span class="device-status-dot" :data-status="entry.liveStatus" />
                </span>
              </DropdownMenuItem>
              <DropdownMenuGroup v-else class="project-shuttle-group">
                <DropdownMenuLabel class="project-shuttle-group-header" :title="entry.label">
                  <AppIcon :name="entry.modeIcon" class="project-shuttle-item-icon" />
                  <span class="project-shuttle-item-label">{{ entry.label }}</span>
                  <span
                    v-if="!entry.isCurrentDevice && entry.liveStatus === 'unauthorized'"
                    class="status-badge"
                    data-tone="warning"
                  >
                    {{ t("shuttle.unauthorized") }}
                  </span>
                  <span
                    v-else-if="!entry.isCurrentDevice && entry.liveStatus === 'checking'"
                    class="device-live-status project-shuttle-live-status"
                    data-status="checking"
                    aria-busy="true"
                    aria-hidden="true"
                  >
                    <AppSpinner class="device-status-spinner" />
                  </span>
                  <span
                    v-else-if="
                      !entry.isCurrentDevice &&
                      (entry.liveStatus === 'online' || entry.liveStatus === 'offline')
                    "
                    class="device-live-status project-shuttle-live-status"
                    :data-status="entry.liveStatus"
                    :title="t(`peers.liveStatus.${entry.liveStatus}`)"
                    aria-hidden="true"
                  >
                    <span class="device-status-dot" :data-status="entry.liveStatus" />
                  </span>
                </DropdownMenuLabel>
                <div class="project-shuttle-sublist">
                  <DropdownMenuItem
                    v-for="room in entry.rooms"
                    :key="room.id"
                    class="project-shuttle-item project-shuttle-subitem"
                    :class="{
                      'is-active': room.isCurrentRoom,
                      'is-offline': !entry.isCurrentDevice && entry.liveStatus === 'offline',
                    }"
                    :aria-current="room.isCurrentRoom ? 'true' : undefined"
                    :title="room.rawWorkspacePath || room.workspacePath"
                    @select="handleSelect(entry, room)"
                  >
                    <span class="project-shuttle-item-main">
                      <span class="project-shuttle-subitem-name">{{ room.name }}</span>
                      <span v-if="room.pathSummary" class="project-shuttle-subitem-path">{{
                        room.pathSummary
                      }}</span>
                    </span>
                    <AppSpinner v-if="isRoomSwitching(entry, room)" class="device-status-spinner" />
                    <AppIcon
                      v-else-if="room.isCurrentRoom"
                      name="check"
                      class="project-shuttle-check"
                    />
                  </DropdownMenuItem>
                </div>
              </DropdownMenuGroup>
            </template>
          </div>
        </DropdownMenuContent>
      </DropdownMenuPortal>
    </DropdownMenuRoot>

    <template v-else>
      <AppTooltip :text="triggerTitle">
        <button
          type="button"
          class="icon-button project-shuttle-mobile-trigger"
          :disabled="Boolean(shuttle.switchingKey.value)"
          :aria-label="triggerAriaLabel"
          @click="openMobileSheet"
        >
          <AppSpinner
            v-if="Boolean(shuttle.switchingKey.value)"
            class="project-shuttle-mobile-spinner"
          />
          <ArrowLeftRight v-else :size="18" :stroke-width="1.8" aria-hidden="true" />
          <span class="project-shuttle-mobile-badge" aria-hidden="true">{{
            shuttle.deviceCount.value
          }}</span>
        </button>
      </AppTooltip>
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
          <AppSpinner v-if="shuttle.refreshing.value" class="project-shuttle-refresh-spinner" />
        </div>
        <div class="project-shuttle-sheet-list" role="list" :aria-label="t('shuttle.menuAria')">
          <template v-for="entry in shuttle.entries.value" :key="entry.key">
            <button
              v-if="entry.rooms.length === 1"
              type="button"
              role="listitem"
              class="project-shuttle-sheet-item"
              :class="{
                'is-active': entry.rooms[0].isCurrentRoom,
                'is-offline': !entry.isCurrentDevice && entry.liveStatus === 'offline',
              }"
              :aria-current="entry.rooms[0].isCurrentRoom ? 'true' : undefined"
              :disabled="Boolean(shuttle.switchingKey.value)"
              @click="handleMobileSelect(entry, entry.rooms[0])"
            >
              <AppIcon :name="entry.modeIcon" class="project-shuttle-item-icon" />
              <span class="project-shuttle-item-main">
                <span class="project-shuttle-item-label">{{ entry.label }}</span>
              </span>
              <AppSpinner
                v-if="isRoomSwitching(entry, entry.rooms[0])"
                class="device-status-spinner"
              />
              <AppIcon
                v-else-if="entry.rooms[0].isCurrentRoom"
                name="check"
                class="project-shuttle-check"
              />
              <span
                v-else-if="entry.liveStatus === 'unauthorized'"
                class="status-badge"
                data-tone="warning"
              >
                {{ t("shuttle.unauthorized") }}
              </span>
              <span
                v-else-if="entry.liveStatus === 'checking'"
                class="device-live-status project-shuttle-live-status"
                data-status="checking"
                aria-busy="true"
                aria-hidden="true"
              >
                <AppSpinner class="device-status-spinner" />
              </span>
              <span
                v-else-if="entry.liveStatus === 'online' || entry.liveStatus === 'offline'"
                class="device-live-status project-shuttle-live-status"
                :data-status="entry.liveStatus"
                :title="t(`peers.liveStatus.${entry.liveStatus}`)"
                aria-hidden="true"
              >
                <span class="device-status-dot" :data-status="entry.liveStatus" />
              </span>
            </button>
            <div v-else class="project-shuttle-sheet-group" role="listitem">
              <div class="project-shuttle-group-header is-sheet">
                <AppIcon :name="entry.modeIcon" class="project-shuttle-item-icon" />
                <span class="project-shuttle-item-label">{{ entry.label }}</span>
                <span
                  v-if="!entry.isCurrentDevice && entry.liveStatus === 'unauthorized'"
                  class="status-badge"
                  data-tone="warning"
                >
                  {{ t("shuttle.unauthorized") }}
                </span>
                <span
                  v-else-if="!entry.isCurrentDevice && entry.liveStatus === 'checking'"
                  class="device-live-status project-shuttle-live-status"
                  data-status="checking"
                  aria-busy="true"
                  aria-hidden="true"
                >
                  <AppSpinner class="device-status-spinner" />
                </span>
                <span
                  v-else-if="
                    !entry.isCurrentDevice &&
                    (entry.liveStatus === 'online' || entry.liveStatus === 'offline')
                  "
                  class="device-live-status project-shuttle-live-status"
                  :data-status="entry.liveStatus"
                  :title="t(`peers.liveStatus.${entry.liveStatus}`)"
                  aria-hidden="true"
                >
                  <span class="device-status-dot" :data-status="entry.liveStatus" />
                </span>
              </div>
              <div class="project-shuttle-sublist is-sheet">
                <button
                  v-for="room in entry.rooms"
                  :key="room.id"
                  type="button"
                  class="project-shuttle-sheet-item project-shuttle-subitem"
                  :class="{
                    'is-active': room.isCurrentRoom,
                    'is-offline': !entry.isCurrentDevice && entry.liveStatus === 'offline',
                  }"
                  :aria-current="room.isCurrentRoom ? 'true' : undefined"
                  :disabled="Boolean(shuttle.switchingKey.value)"
                  @click="handleMobileSelect(entry, room)"
                >
                  <span class="project-shuttle-item-main">
                    <span class="project-shuttle-subitem-name">{{ room.name }}</span>
                    <span v-if="room.pathSummary" class="project-shuttle-subitem-path">{{
                      room.pathSummary
                    }}</span>
                  </span>
                  <AppSpinner v-if="isRoomSwitching(entry, room)" class="device-status-spinner" />
                  <AppIcon
                    v-else-if="room.isCurrentRoom"
                    name="check"
                    class="project-shuttle-check"
                  />
                </button>
              </div>
            </div>
          </template>
        </div>
      </AppSheet>
    </template>
  </template>
</template>

<script setup lang="ts">
  import { ArrowLeftRight } from "@lucide/vue";
  import {
    DropdownMenuContent,
    DropdownMenuGroup,
    DropdownMenuItem,
    DropdownMenuLabel,
    DropdownMenuPortal,
    DropdownMenuRoot,
    DropdownMenuSeparator,
    DropdownMenuTrigger,
  } from "reka-ui";
  import { computed, ref } from "vue";
  import { useI18n } from "vue-i18n";

  import AppIcon from "@/components/AppIcon.vue";
  import AppSheet from "@/components/AppSheet.vue";
  import AppSpinner from "@/components/AppSpinner.vue";
  import AppTooltip from "@/components/AppTooltip.vue";
  import type { ShuttleDeviceEntry, ShuttleRoomItem } from "@/domains/remote/projectShuttle";
  import { useOptionalProjectShuttle } from "@/domains/remote/useProjectShuttle";

  withDefaults(
    defineProps<{
      variant: "desktop" | "mobile";
      compact?: boolean;
    }>(),
    { compact: false },
  );

  const { t } = useI18n();
  const shuttle = useOptionalProjectShuttle();
  const sheetOpen = ref(false);

  const triggerTitle = computed(() => {
    const repo = shuttle?.repositoryShortName.value;
    return repo ? `${t("shuttle.title")} · ${repo}` : t("shuttle.title");
  });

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
    return parts.join(" · ");
  }

  function handleDesktopOpenChange(open: boolean): void {
    if (open) {
      shuttle?.refreshOnOpen();
    }
  }

  function openMobileSheet(): void {
    sheetOpen.value = true;
    shuttle?.refreshOnOpen();
  }

  function handleSelect(entry: ShuttleDeviceEntry, room: ShuttleRoomItem): void {
    if (!shuttle || room.isCurrentRoom) {
      return;
    }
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
</script>

<style scoped>
  .project-shuttle-trigger {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    flex-shrink: 0;
    height: 28px;
    padding: 0 8px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--card));
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: 1;
    font-weight: 500;
    white-space: nowrap;
    cursor: pointer;
    transition:
      background-color 120ms ease,
      border-color 120ms ease,
      color 120ms ease;
  }
  .project-shuttle-trigger:hover:not(:disabled),
  .project-shuttle-trigger[data-state="open"] {
    border-color: hsl(var(--primary) / 0.4);
    background: hsl(var(--primary) / 0.08);
    color: hsl(var(--primary));
  }
  .project-shuttle-trigger:focus-visible {
    outline: 1px solid hsl(var(--muted-foreground) / 0.7);
    outline-offset: 2px;
  }
  .project-shuttle-trigger:disabled {
    opacity: 0.55;
    cursor: wait;
  }
  .project-shuttle-trigger-icon {
    flex: none;
    width: 14px;
    height: 14px;
  }
  .project-shuttle-trigger-count {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 16px;
    height: 16px;
    padding: 0 4px;
    border-radius: var(--radius-xs);
    background: hsl(var(--muted));
    color: hsl(var(--foreground));
    font-size: 11px;
    font-variant-numeric: tabular-nums;
    line-height: 1;
  }
  .project-shuttle-trigger:hover:not(:disabled) .project-shuttle-trigger-count,
  .project-shuttle-trigger[data-state="open"] .project-shuttle-trigger-count {
    background: hsl(var(--primary) / 0.14);
    color: hsl(var(--primary));
  }
  .project-shuttle-trigger.is-compact {
    gap: 4px;
    padding: 0 6px;
  }
  .project-shuttle-trigger.is-compact .project-shuttle-trigger-label {
    display: none;
  }
  @container conversation (max-width: 760px) {
    .project-shuttle-trigger {
      gap: 4px;
      padding: 0 6px;
    }
    .project-shuttle-trigger-label {
      display: none;
    }
  }

  .project-shuttle-mobile-trigger {
    position: relative;
    flex: none;
    width: 32px;
    height: 32px;
    border-radius: var(--radius-sm);
    color: hsl(var(--primary));
  }
  .project-shuttle-mobile-spinner {
    width: 16px;
    height: 16px;
  }
  .project-shuttle-mobile-badge {
    position: absolute;
    top: 2px;
    right: 1px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 14px;
    height: 14px;
    padding: 0 3px;
    border-radius: var(--radius-xs);
    background: hsl(var(--primary));
    color: hsl(var(--primary-foreground));
    font-size: 10px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    line-height: 1;
    pointer-events: none;
  }

  :global(.room-switcher-menu.project-shuttle-menu) {
    width: clamp(236px, 268px, 304px);
    min-width: min(236px, calc(100vw - 24px));
    max-width: calc(100vw - 24px);
    padding: 6px;
    border-radius: var(--radius-sm);
  }
  :global(.project-shuttle-repo-header) {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    padding: 4px 8px 5px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  :global(.project-shuttle-repo-header.is-sheet) {
    padding: 0 2px 10px;
    border-bottom: 1px solid hsl(var(--border) / 0.7);
    margin-bottom: 8px;
  }
  :global(.project-shuttle-repo-icon) {
    flex: none;
    width: 13px;
    height: 13px;
  }
  :global(.project-shuttle-repo-name) {
    flex: 1 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  :global(.project-shuttle-refresh-spinner) {
    flex: none;
    width: 13px;
    height: 13px;
    color: hsl(var(--muted-foreground));
  }
  :global(.project-shuttle-separator) {
    height: 1px;
    margin: 2px 2px 5px;
    background: hsl(var(--border) / 0.7);
  }
  :global(.project-shuttle-list) {
    display: grid;
    gap: 2px;
    max-height: min(280px, 46vh);
    overflow-y: auto;
  }
  :global(.project-shuttle-item),
  :global(.project-shuttle-sheet-item) {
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
  :global(.project-shuttle-sheet-item) {
    min-height: 44px;
    padding: 8px 10px;
  }
  :global(.project-shuttle-item:hover:not(.is-active)),
  :global(.project-shuttle-item[data-highlighted]:not(.is-active)),
  :global(.project-shuttle-sheet-item:hover:not(.is-active):not(:disabled)) {
    background: hsl(var(--muted) / 0.78);
  }
  :global(.project-shuttle-item.is-active),
  :global(.project-shuttle-sheet-item.is-active) {
    background: var(--selection-background);
    color: hsl(var(--primary));
    font-weight: 500;
  }
  :global(.project-shuttle-item.is-offline),
  :global(.project-shuttle-sheet-item.is-offline) {
    opacity: 0.62;
  }
  :global(.project-shuttle-item.is-offline:hover),
  :global(.project-shuttle-item.is-offline[data-highlighted]) {
    opacity: 0.92;
  }
  :global(.project-shuttle-item-icon) {
    flex: none;
    width: 15px;
    height: 15px;
    color: hsl(var(--muted-foreground));
  }
  :global(.project-shuttle-item.is-active .project-shuttle-item-icon),
  :global(.project-shuttle-sheet-item.is-active .project-shuttle-item-icon) {
    color: hsl(var(--primary));
  }
  :global(.project-shuttle-item-main) {
    flex: 1 1 auto;
    min-width: 0;
    display: grid;
    gap: 1px;
  }
  :global(.project-shuttle-item-label),
  :global(.project-shuttle-subitem-name) {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  :global(.project-shuttle-subitem-path) {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-caption);
    line-height: 1.3;
    font-weight: 400;
    color: hsl(var(--muted-foreground));
  }
  :global(.project-shuttle-item.is-active .project-shuttle-subitem-path),
  :global(.project-shuttle-sheet-item.is-active .project-shuttle-subitem-path) {
    color: hsl(var(--primary) / 0.78);
  }
  :global(.project-shuttle-check) {
    flex: none;
    width: 15px;
    height: 15px;
    margin-left: auto;
    color: hsl(var(--primary));
  }
  :global(.project-shuttle-live-status) {
    margin-left: auto;
  }
  :global(.project-shuttle-group),
  :global(.project-shuttle-sheet-group) {
    display: grid;
    gap: 2px;
    margin-top: 2px;
  }
  :global(.project-shuttle-group:first-child),
  :global(.project-shuttle-sheet-group:first-child) {
    margin-top: 0;
  }
  :global(.project-shuttle-group-header) {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    padding: 5px 8px 2px;
    color: hsl(var(--foreground));
    font-size: var(--font-size-body);
    line-height: 1.35;
    user-select: none;
  }
  :global(.project-shuttle-group-header.is-sheet) {
    padding: 6px 10px 4px;
  }
  :global(.project-shuttle-sublist) {
    display: grid;
    gap: 2px;
    margin-left: 15px;
    padding-left: 8px;
    border-left: 1px solid hsl(var(--border) / 0.75);
  }
  :global(.project-shuttle-sublist.is-sheet) {
    margin-left: 17px;
    padding-left: 10px;
  }
  :global(.project-shuttle-subitem) {
    min-height: 30px;
    padding: 5px 8px;
  }
  :global(.project-shuttle-sheet-list) {
    display: grid;
    gap: 4px;
    padding-bottom: 4px;
  }
</style>
