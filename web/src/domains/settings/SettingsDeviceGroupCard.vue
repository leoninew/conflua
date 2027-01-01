<template>
  <li
    v-if="group.kind === 'local'"
    class="entity-card settings-device-card settings-device-local"
    :class="{ 'is-active': group.device.isCurrent }"
    :aria-current="group.device.isCurrent ? 'true' : undefined"
    @contextmenu="onLocalContextMenu"
    @keydown="onLocalKeydown"
  >
    <button
      type="button"
      class="entity-card-select settings-device-select"
      :class="{ 'is-static': !group.device.canSwitch }"
      :disabled="busy"
      :title="`${group.device.label} · ${t('peers.localTag')}`"
      @click="emit('select', group.device)"
    >
      <AppIcon name="monitor" class="entity-card-icon" />
      <span class="entity-card-name">{{ group.device.label }}</span>
      <span v-if="showLocalTag(group.device.label)" class="status-badge device-local-tag">
        {{ t("peers.localTag") }}
      </span>
    </button>
    <div v-if="group.device.canRefresh" class="entity-card-actions settings-device-actions">
      <span
        v-if="isRefreshing(group.device.id)"
        class="device-live-status is-refreshing"
        role="status"
        aria-busy="true"
      >
        <AppSpinner class="device-status-spinner" />
        <span class="device-live-status-label">{{ t("peers.refreshing") }}</span>
      </span>
      <DropdownMenuRoot
        :open="openMenuId === group.device.id"
        :modal="false"
        @update:open="handleLocalMenuOpenChange"
      >
        <DropdownMenuTrigger as-child>
          <button
            type="button"
            class="icon-button entity-card-more"
            :disabled="isEndpointMenuDisabled(group.device.id)"
            :aria-label="t('peers.manageDevice', { name: group.device.label })"
            :title="t('peers.manageDevice', { name: group.device.label })"
            @click.stop
          >
            <AppIcon name="more" />
          </button>
        </DropdownMenuTrigger>
        <DropdownMenuPortal>
          <DropdownMenuContent
            class="room-switcher-menu"
            :aria-label="t('peers.manageDevice', { name: group.device.label })"
            side="bottom"
            align="end"
            :side-offset="4"
            :collision-padding="12"
          >
            <DropdownMenuItem class="room-menu-action" @select="emit('refresh', group.device)">
              <AppIcon name="refresh" />{{ t("gateways.refresh") }}
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenuPortal>
      </DropdownMenuRoot>
    </div>
  </li>

  <li
    v-else
    class="entity-card settings-device-card"
    :class="{ 'is-active': group.endpoint.device.isCurrent }"
    :aria-current="group.endpoint.device.isCurrent ? 'true' : undefined"
    @contextmenu="onRemoteContextMenu"
    @keydown="onRemoteKeydown"
  >
    <button
      type="button"
      class="entity-card-select settings-device-select"
      :class="{
        'is-static': !group.endpoint.device.canSwitch,
        'is-offline':
          !group.endpoint.device.isCurrent && group.endpoint.device.liveStatus === 'offline',
      }"
      :disabled="busy"
      :title="formatEndpointTooltip(group.endpoint)"
      :aria-label="formatEndpointAriaLabel(group.label, group.endpoint)"
      @click="emit('select', group.endpoint.device)"
    >
      <AppIcon name="monitor-cloud" class="entity-card-icon settings-device-icon-desktop" />
      <AppIcon :name="group.endpoint.icon" class="entity-card-icon settings-device-icon-mobile" />
      <span class="entity-card-meta">
        <span class="entity-card-name-row">
          <span class="entity-card-name" :title="group.label">{{ group.label }}</span>
          <span
            v-if="
              group.endpoint.device.statusBadge &&
              group.endpoint.device.statusBadge !== 'authorized'
            "
            class="status-badge"
            :data-tone="peerStatusTone(group.endpoint.device.statusBadge)"
          >
            {{ t(`peers.${group.endpoint.device.statusBadge}`) }}
          </span>
        </span>
        <span v-if="group.endpoint.address" class="entity-card-subtitle">{{
          group.endpoint.address
        }}</span>
      </span>
    </button>
    <div class="entity-card-actions settings-device-actions">
      <span
        v-if="isRefreshing(group.endpoint.id)"
        class="device-live-status is-refreshing"
        role="status"
        aria-busy="true"
      >
        <AppSpinner class="device-status-spinner" />
        <span class="device-live-status-label">{{ t("peers.refreshing") }}</span>
      </span>
      <AppSpinner v-else-if="activeSwitchingId === group.endpoint.id" class="entity-card-spinner" />
      <span
        v-else-if="group.endpoint.device.liveStatus === 'checking'"
        class="device-live-status"
        data-status="checking"
        aria-busy="true"
      >
        <AppSpinner class="device-status-spinner" />
      </span>
      <span
        v-else-if="group.endpoint.device.liveStatus === 'offline'"
        class="device-live-status"
        data-status="offline"
        :title="t('peers.liveStatus.offline')"
        :aria-label="t('peers.liveStatus.offline')"
      >
        <span class="device-live-status-label">
          {{ t("peers.liveStatus.offline") }}
        </span>
      </span>
      <AppTooltip :text="t(`peers.channel.${group.endpoint.mode}`)">
        <span
          class="remote-channel-badge settings-device-channel-badge"
          :aria-label="t(`peers.channel.${group.endpoint.mode}`)"
        >
          <AppIcon :name="group.endpoint.icon" class="remote-channel-icon" />
          <span class="remote-channel-label">
            {{ t(`peers.channel.${group.endpoint.mode}`) }}
          </span>
        </span>
      </AppTooltip>
      <DropdownMenuRoot
        v-if="hasDeviceRowMenu(group.endpoint.device) || resolveEndpointShareUrl(group.endpoint)"
        :open="openMenuId === group.endpoint.id"
        :modal="false"
        @update:open="handleRemoteMenuOpenChange"
      >
        <DropdownMenuTrigger as-child>
          <button
            type="button"
            class="icon-button entity-card-more"
            :disabled="isEndpointMenuDisabled(group.endpoint.id)"
            :aria-label="t('peers.manageDevice', { name: group.label })"
            :title="t('peers.manageDevice', { name: group.label })"
            @click.stop
          >
            <AppIcon name="more" />
          </button>
        </DropdownMenuTrigger>
        <DropdownMenuPortal>
          <DropdownMenuContent
            class="room-switcher-menu"
            :aria-label="t('peers.manageDevice', { name: group.label })"
            side="bottom"
            align="end"
            :side-offset="4"
            :collision-padding="12"
          >
            <DropdownMenuItem
              v-if="group.endpoint.device.canRefresh"
              class="room-menu-action"
              @select="emit('refresh', group.endpoint.device)"
            >
              <AppIcon name="refresh" />{{ t("gateways.refresh") }}
            </DropdownMenuItem>
            <DropdownMenuItem
              v-if="resolveEndpointShareUrl(group.endpoint)"
              class="room-menu-action"
              @select="copyEndpointAddress(group.endpoint)"
            >
              <AppIcon name="copy" />{{ t("remoteAccess.copy") }}
            </DropdownMenuItem>
            <DropdownMenuItem
              v-if="group.endpoint.device.canRename"
              class="room-menu-action"
              @select="emit('rename', group.endpoint.device)"
            >
              <AppIcon name="edit" />{{ t("peers.renameShort") }}
            </DropdownMenuItem>
            <DropdownMenuItem
              v-if="group.endpoint.device.canRemove"
              class="room-menu-action room-menu-danger"
              :disabled="group.endpoint.device.removeDisabled"
              @select="
                emit(
                  'removeDevice',
                  group.endpoint.device,
                  group.endpointCount > 1 ? formatEndpointSummary(group.endpoint) : undefined,
                )
              "
            >
              <AppIcon name="trash" />{{ t("peers.removeDevice") }}
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenuPortal>
      </DropdownMenuRoot>
    </div>
  </li>
</template>

<script setup lang="ts">
  import {
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuPortal,
    DropdownMenuRoot,
    DropdownMenuTrigger,
  } from "reka-ui";
  import { onBeforeUnmount, ref } from "vue";
  import { useI18n } from "vue-i18n";

  import AppIcon from "@/components/AppIcon.vue";
  import AppSpinner from "@/components/AppSpinner.vue";
  import AppTooltip from "@/components/AppTooltip.vue";
  import {
    buildLocalDeviceCardMenuItems,
    buildRemoteDeviceCardMenuItems,
  } from "@/domains/settings/settingsCardContextMenu";
  import {
    resolveEndpointShareUrl,
    type SettingsDeviceEndpoint,
    type SettingsDeviceGroup,
  } from "@/domains/settings/settingsDeviceGroups";
  import {
    hasDeviceRowMenu,
    peerStatusTone,
    type UnifiedDeviceRow,
  } from "@/domains/settings/unifiedDeviceTypes";
  import {
    onContextMenuOpen,
    openContextMenuFromEvent,
    openContextMenuFromKeyboard,
  } from "@/services/contextMenu";
  import { useToastsStore } from "@/stores/toasts";
  import { copyText } from "@/utils/clipboard";

  const props = defineProps<{
    group: SettingsDeviceGroup;
    busy: boolean;
    activeSwitchingId: string | null;
    activeRefreshingId?: string | null;
  }>();

  const emit = defineEmits<{
    select: [device: UnifiedDeviceRow];
    refresh: [device: UnifiedDeviceRow];
    rename: [device: UnifiedDeviceRow];
    removeDevice: [device: UnifiedDeviceRow, endpointSummary?: string];
  }>();

  const { t } = useI18n();
  const toasts = useToastsStore();
  const openMenuId = ref<string | null>(null);

  const stopContextMenuListener = onContextMenuOpen(() => {
    openMenuId.value = null;
  });

  onBeforeUnmount(() => {
    stopContextMenuListener();
  });

  function handleMenuOpenChange(id: string, open: boolean): void {
    if (open) {
      openMenuId.value = id;
    } else if (openMenuId.value === id) {
      openMenuId.value = null;
    }
  }

  function handleLocalMenuOpenChange(open: boolean): void {
    if (props.group.kind === "local") {
      handleMenuOpenChange(props.group.device.id, open);
    }
  }

  function handleRemoteMenuOpenChange(open: boolean): void {
    if (props.group.kind !== "local") {
      handleMenuOpenChange(props.group.endpoint.id, open);
    }
  }

  function buildLocalContextMenuOptions() {
    if (props.group.kind !== "local") {
      return null;
    }
    const { device } = props.group;
    const disabled = isEndpointMenuDisabled(device.id);
    const items = buildLocalDeviceCardMenuItems({
      canRefresh: device.canRefresh,
      disabled,
      translate: t,
      onRefresh: () => {
        if (!isEndpointMenuDisabled(device.id)) {
          emit("refresh", device);
        }
      },
    });
    if (!items.length) {
      return null;
    }
    return {
      ariaLabel: t("peers.manageDevice", { name: device.label }),
      items,
    };
  }

  function buildRemoteContextMenuOptions() {
    if (props.group.kind === "local") {
      return null;
    }
    const { endpoint, label, endpointCount } = props.group;
    const { device } = endpoint;
    const disabled = isEndpointMenuDisabled(endpoint.id);
    const items = buildRemoteDeviceCardMenuItems({
      canRefresh: device.canRefresh,
      shareUrl: resolveEndpointShareUrl(endpoint),
      canRename: device.canRename,
      canRemove: device.canRemove,
      removeDisabled: device.removeDisabled,
      disabled,
      translate: t,
      onRefresh: () => {
        if (!isEndpointMenuDisabled(endpoint.id)) {
          emit("refresh", device);
        }
      },
      onCopyAddress: () => {
        if (!isEndpointMenuDisabled(endpoint.id)) {
          return copyEndpointAddress(endpoint);
        }
      },
      onRename: () => {
        if (!isEndpointMenuDisabled(endpoint.id)) {
          emit("rename", device);
        }
      },
      onRemove: () => {
        if (!isEndpointMenuDisabled(endpoint.id) && !device.removeDisabled) {
          emit(
            "removeDevice",
            device,
            endpointCount > 1 ? formatEndpointSummary(endpoint) : undefined,
          );
        }
      },
    });
    if (!items.length) {
      return null;
    }
    return {
      ariaLabel: t("peers.manageDevice", { name: label }),
      items,
    };
  }

  function onLocalContextMenu(event: MouseEvent): void {
    const options = buildLocalContextMenuOptions();
    if (options) {
      openContextMenuFromEvent(event, options);
    }
  }

  function onLocalKeydown(event: KeyboardEvent): void {
    const options = buildLocalContextMenuOptions();
    if (options) {
      openContextMenuFromKeyboard(event, options);
    }
  }

  function onRemoteContextMenu(event: MouseEvent): void {
    const options = buildRemoteContextMenuOptions();
    if (options) {
      openContextMenuFromEvent(event, options);
    }
  }

  function onRemoteKeydown(event: KeyboardEvent): void {
    const options = buildRemoteContextMenuOptions();
    if (options) {
      openContextMenuFromKeyboard(event, options);
    }
  }

  async function copyEndpointAddress(endpoint: SettingsDeviceEndpoint): Promise<void> {
    const url = resolveEndpointShareUrl(endpoint);
    if (!url) {
      return;
    }
    try {
      await copyText(url);
      toasts.success({ key: "remoteAccess.copied" });
    } catch {
      toasts.error({ key: "remoteAccess.copyFailed" });
    }
  }

  function isRefreshing(deviceId: string): boolean {
    return Boolean(props.activeRefreshingId) && props.activeRefreshingId === deviceId;
  }

  function isEndpointMenuDisabled(endpointId: string): boolean {
    return props.busy || props.activeSwitchingId === endpointId || isRefreshing(endpointId);
  }

  function showLocalTag(label: string): boolean {
    const trimmed = label.trim();
    return Boolean(trimmed) && trimmed !== t("peers.local") && trimmed !== t("peers.localTag");
  }

  function formatEndpointSummary(endpoint: SettingsDeviceEndpoint): string {
    const modeLabel = t(`peers.channel.${endpoint.mode}`);
    return endpoint.address ? `${modeLabel} · ${endpoint.address}` : modeLabel;
  }

  function formatEndpointTooltip(endpoint: SettingsDeviceEndpoint): string {
    const modeLabel = t(`peers.channel.${endpoint.mode}`);
    const statusText =
      endpoint.device.liveStatus && endpoint.device.liveStatus !== "checking"
        ? ` · ${t(`peers.liveStatus.${endpoint.device.liveStatus}`)}`
        : "";
    return `${modeLabel} · ${endpoint.device.address}${statusText}`;
  }

  function formatEndpointAriaLabel(label: string, endpoint: SettingsDeviceEndpoint): string {
    const parts = [label, t(`peers.channel.${endpoint.mode}`), endpoint.address];
    if (endpoint.device.liveStatus && endpoint.device.liveStatus !== "checking") {
      parts.push(t(`peers.liveStatus.${endpoint.device.liveStatus}`));
    }
    return parts.filter(Boolean).join(" · ");
  }
</script>

<style scoped>
  .settings-device-card {
    padding: 6px 8px;
  }
  .settings-device-local .settings-device-select {
    min-height: 36px;
  }
  .settings-device-select {
    gap: 10px;
    transition: opacity 120ms ease;
  }
  .settings-device-select.is-offline {
    opacity: 0.62;
  }
  .settings-device-select.is-offline:hover {
    opacity: 0.92;
  }
  .settings-device-icon-mobile {
    display: none;
  }
  .settings-device-actions {
    gap: 8px;
  }
  .entity-card-spinner {
    width: 14px;
    height: 14px;
  }
  .device-live-status.is-refreshing {
    color: hsl(var(--primary));
  }
  .device-live-status.is-refreshing :deep(.device-status-spinner) {
    color: currentColor;
  }
  @media (max-width: 720px) {
    .settings-device-icon-desktop,
    .settings-device-channel-badge {
      display: none;
    }
    .settings-device-icon-mobile {
      display: block;
    }
  }
  @media (hover: none), (pointer: coarse) {
    .settings-device-select {
      min-height: 44px;
    }
    .settings-device-card .entity-card-more {
      width: 36px;
      height: 36px;
    }
  }
</style>
