<template>
  <li
    v-if="group.kind === 'local'"
    class="entity-card settings-device-card settings-device-local"
    :class="{ 'is-active': group.device.isCurrent }"
    :aria-current="group.device.isCurrent ? 'true' : undefined"
  >
    <button
      type="button"
      class="entity-card-select settings-device-select"
      :class="{ 'is-static': !group.device.canSwitch }"
      :disabled="busy"
      :title="`${group.device.label} · ${t('peers.localTag')}`"
      @click="emit('select', group.device)"
    >
      <AppIcon name="monitor" class="settings-device-icon" />
      <span class="settings-device-name">{{ group.device.label }}</span>
      <span
        v-if="showLocalTag(group.device.label)"
        class="status-badge settings-device-badge device-local-tag"
      >
        {{ t("peers.localTag") }}
      </span>
    </button>
  </li>

  <li
    v-else-if="group.kind === 'single'"
    class="entity-card settings-device-card"
    :class="{ 'is-active': group.endpoint.device.isCurrent }"
    :aria-current="group.endpoint.device.isCurrent ? 'true' : undefined"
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
      @click="emit('select', group.endpoint.device)"
    >
      <AppIcon :name="group.endpoint.icon" class="settings-device-icon" />
      <span class="entity-card-meta">
        <span class="entity-card-name-row">
          <span class="settings-device-name" :title="group.label">{{ group.label }}</span>
          <span class="status-badge settings-device-badge device-mode-label">
            {{ t(`peers.channel.${group.endpoint.mode}`) }}
          </span>
          <span
            v-if="
              group.endpoint.device.statusBadge &&
              group.endpoint.device.statusBadge !== 'authorized'
            "
            class="status-badge settings-device-badge"
            :data-tone="peerStatusTone(group.endpoint.device.statusBadge)"
          >
            {{ t(`peers.${group.endpoint.device.statusBadge}`) }}
          </span>
        </span>
        <span v-if="group.endpoint.address" class="settings-device-address">{{
          group.endpoint.address
        }}</span>
      </span>
    </button>
    <div class="entity-card-actions">
      <AppSpinner v-if="activeSwitchingId === group.endpoint.id" class="entity-card-spinner" />
      <span
        v-else-if="group.endpoint.device.liveStatus === 'checking'"
        class="device-live-status"
        data-status="checking"
        aria-busy="true"
      >
        <AppSpinner class="device-status-spinner" />
      </span>
      <span
        v-else-if="group.endpoint.device.liveStatus"
        class="device-live-status"
        :data-status="group.endpoint.device.liveStatus"
        :title="t(`peers.liveStatus.${group.endpoint.device.liveStatus}`)"
        :aria-label="t(`peers.liveStatus.${group.endpoint.device.liveStatus}`)"
      >
        <span
          class="device-status-dot"
          :data-status="group.endpoint.device.liveStatus"
          aria-hidden="true"
        />
        <span class="device-live-status-label">
          {{ t(`peers.liveStatus.${group.endpoint.device.liveStatus}`) }}
        </span>
      </span>
      <DropdownMenuRoot v-if="hasDeviceRowMenu(group.endpoint.device)" :modal="false">
        <DropdownMenuTrigger as-child>
          <button
            type="button"
            class="icon-button settings-device-more"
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
              @select="emit('removeDevice', group.endpoint.device)"
            >
              <AppIcon name="trash" />{{ t("peers.removeDevice") }}
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenuPortal>
      </DropdownMenuRoot>
    </div>
  </li>

  <li v-else class="entity-card settings-device-group-card">
    <div class="settings-device-group-header">
      <div class="settings-device-group-title">
        <AppIcon name="monitor-cloud" class="settings-device-icon" />
        <span class="settings-device-name" :title="group.label">{{ group.label }}</span>
      </div>
      <DropdownMenuRoot v-if="hasGroupHeaderMenu(group)" :modal="false">
        <DropdownMenuTrigger as-child>
          <button
            type="button"
            class="icon-button settings-device-more"
            :disabled="isGroupHeaderMenuDisabled(group)"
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
              v-if="group.endpoints.some((ep) => ep.device.canRefresh)"
              class="room-menu-action"
              @select="
                emit(
                  'refreshGroup',
                  group.endpoints.map((ep) => ep.device),
                )
              "
            >
              <AppIcon name="refresh" />{{ t("gateways.refresh") }}
            </DropdownMenuItem>
            <DropdownMenuItem
              v-if="group.primaryDevice.canRename"
              class="room-menu-action"
              @select="emit('rename', group.primaryDevice)"
            >
              <AppIcon name="edit" />{{ t("peers.renameShort") }}
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenuPortal>
      </DropdownMenuRoot>
    </div>

    <ul class="settings-device-endpoints" :aria-label="group.label">
      <li
        v-for="ep in group.endpoints"
        :key="ep.id"
        class="settings-device-endpoint"
        :class="{ 'is-active': ep.device.isCurrent }"
        :aria-current="ep.device.isCurrent ? 'true' : undefined"
      >
        <button
          type="button"
          class="settings-device-endpoint-select"
          :class="{
            'is-static': !ep.device.canSwitch,
            'is-offline': !ep.device.isCurrent && ep.device.liveStatus === 'offline',
          }"
          :disabled="busy"
          :title="formatEndpointTooltip(ep)"
          :aria-label="formatEndpointAriaLabel(group.label, ep)"
          @click="emit('select', ep.device)"
        >
          <AppIcon :name="ep.icon" class="settings-endpoint-icon" />
          <span class="status-badge settings-device-badge device-mode-label">
            {{ t(`peers.channel.${ep.mode}`) }}
          </span>
          <span class="settings-endpoint-address">{{ ep.address }}</span>
          <span
            v-if="ep.device.statusBadge && ep.device.statusBadge !== 'authorized'"
            class="status-badge settings-device-badge"
            :data-tone="peerStatusTone(ep.device.statusBadge)"
          >
            {{ t(`peers.${ep.device.statusBadge}`) }}
          </span>
        </button>
        <div class="settings-device-endpoint-actions">
          <AppSpinner v-if="activeSwitchingId === ep.id" class="entity-card-spinner" />
          <span
            v-else-if="ep.device.liveStatus === 'checking'"
            class="device-live-status"
            data-status="checking"
            aria-busy="true"
          >
            <AppSpinner class="device-status-spinner" />
          </span>
          <span
            v-else-if="ep.device.liveStatus"
            class="device-live-status"
            :data-status="ep.device.liveStatus"
            :title="t(`peers.liveStatus.${ep.device.liveStatus}`)"
            :aria-label="t(`peers.liveStatus.${ep.device.liveStatus}`)"
          >
            <span
              class="device-status-dot"
              :data-status="ep.device.liveStatus"
              aria-hidden="true"
            />
            <span class="device-live-status-label">
              {{ t(`peers.liveStatus.${ep.device.liveStatus}`) }}
            </span>
          </span>
          <DropdownMenuRoot v-if="ep.device.canRefresh || ep.device.canRemove" :modal="false">
            <DropdownMenuTrigger as-child>
              <button
                type="button"
                class="icon-button settings-device-more"
                :disabled="isEndpointMenuDisabled(ep.id)"
                :aria-label="formatEndpointAriaLabel(group.label, ep)"
                :title="t('peers.manageDevice', { name: ep.address })"
                @click.stop
              >
                <AppIcon name="more" />
              </button>
            </DropdownMenuTrigger>
            <DropdownMenuPortal>
              <DropdownMenuContent
                class="room-switcher-menu"
                :aria-label="formatEndpointAriaLabel(group.label, ep)"
                side="bottom"
                align="end"
                :side-offset="4"
                :collision-padding="12"
              >
                <DropdownMenuItem
                  v-if="ep.device.canRefresh"
                  class="room-menu-action"
                  @select="emit('refresh', ep.device)"
                >
                  <AppIcon name="refresh" />{{ t("gateways.refresh") }}
                </DropdownMenuItem>
                <DropdownMenuItem
                  v-if="ep.device.canRemove"
                  class="room-menu-action room-menu-danger"
                  :disabled="ep.device.removeDisabled"
                  @select="emit('removeDevice', ep.device, formatEndpointSummary(ep))"
                >
                  <AppIcon name="trash" />{{ t("peers.removeDevice") }}
                </DropdownMenuItem>
              </DropdownMenuContent>
            </DropdownMenuPortal>
          </DropdownMenuRoot>
        </div>
      </li>
    </ul>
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
  import { useI18n } from "vue-i18n";

  import AppIcon from "@/components/AppIcon.vue";
  import AppSpinner from "@/components/AppSpinner.vue";
  import type {
    SettingsDeviceEndpoint,
    SettingsDeviceGroup,
  } from "@/domains/settings/settingsDeviceGroups";
  import {
    hasDeviceRowMenu,
    peerStatusTone,
    type UnifiedDeviceRow,
  } from "@/domains/settings/unifiedDeviceTypes";

  const props = defineProps<{
    group: SettingsDeviceGroup;
    busy: boolean;
    activeSwitchingId: string | null;
  }>();

  const emit = defineEmits<{
    select: [device: UnifiedDeviceRow];
    refresh: [device: UnifiedDeviceRow];
    refreshGroup: [devices: UnifiedDeviceRow[]];
    rename: [device: UnifiedDeviceRow];
    removeDevice: [device: UnifiedDeviceRow, endpointSummary?: string];
  }>();

  const { t } = useI18n();

  function isEndpointMenuDisabled(endpointId: string): boolean {
    return props.activeSwitchingId === endpointId;
  }

  function showLocalTag(label: string): boolean {
    const trimmed = label.trim();
    return Boolean(trimmed) && trimmed !== t("peers.local") && trimmed !== t("peers.localTag");
  }

  function hasGroupHeaderMenu(group: Extract<SettingsDeviceGroup, { kind: "multi" }>): boolean {
    return group.primaryDevice.canRename || group.endpoints.some((ep) => ep.device.canRefresh);
  }

  function isGroupHeaderMenuDisabled(
    group: Extract<SettingsDeviceGroup, { kind: "multi" }>,
  ): boolean {
    return group.endpoints.some((ep) => props.activeSwitchingId === ep.id);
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
  .settings-device-icon {
    flex: none;
    width: 16px;
    height: 16px;
    color: hsl(var(--muted-foreground));
    transition: color 120ms ease;
  }
  .settings-device-card.is-active .settings-device-icon,
  .settings-device-endpoint.is-active .settings-endpoint-icon {
    color: hsl(var(--primary));
  }
  .settings-device-name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-body);
    line-height: 1.35;
    font-weight: 400;
    color: hsl(var(--foreground));
  }
  .settings-device-card.is-active .settings-device-name {
    color: hsl(var(--primary));
    font-weight: 500;
  }
  .settings-device-address {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-caption);
    line-height: 1.35;
    font-weight: 400;
    color: hsl(var(--muted-foreground));
  }
  .settings-device-card.is-active .settings-device-address {
    color: hsl(var(--primary) / 0.78);
  }
  .settings-device-badge {
    font-size: var(--font-size-caption);
    line-height: 1.3;
  }
  .settings-device-group-card {
    display: grid;
    gap: 4px;
    padding: 8px 8px 8px 10px;
  }
  .settings-device-group-card:hover {
    border-color: hsl(var(--border));
  }
  .settings-device-group-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    min-height: 30px;
    padding-left: 2px;
  }
  .settings-device-group-title {
    display: flex;
    align-items: center;
    gap: 10px;
    flex: 1 1 auto;
    min-width: 0;
  }
  .settings-device-more {
    width: 30px;
    height: 30px;
    color: hsl(var(--muted-foreground));
  }
  .settings-device-more :deep(svg) {
    width: 16px;
    height: 16px;
  }
  .settings-device-endpoints {
    display: grid;
    gap: 3px;
    margin: 0 0 0 10px;
    padding: 0 0 0 12px;
    list-style: none;
    border-left: 1px solid hsl(var(--border) / 0.75);
  }
  .settings-device-endpoint {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    padding: 2px 0 2px 6px;
    border-radius: var(--radius-sm);
    transition: background-color 120ms ease;
  }
  .settings-device-endpoint:hover:not(.is-active) {
    background: hsl(var(--muted) / 0.65);
  }
  .settings-device-endpoint.is-active {
    background: var(--selection-background);
  }
  .settings-device-endpoint-select {
    flex: 1 1 auto;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 32px;
    padding: 4px 2px;
    border: 0;
    border-radius: var(--radius-xs);
    background: transparent;
    color: hsl(var(--foreground));
    text-align: left;
    cursor: pointer;
    transition:
      opacity 120ms ease,
      color 120ms ease;
  }
  .settings-device-endpoint-select.is-static {
    cursor: default;
  }
  .settings-device-endpoint-select.is-offline {
    opacity: 0.62;
  }
  .settings-device-endpoint-select.is-offline:hover {
    opacity: 0.92;
  }
  .settings-device-endpoint-select:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: 1px;
  }
  .settings-endpoint-icon {
    flex: none;
    width: 15px;
    height: 15px;
    color: hsl(var(--muted-foreground));
    transition: color 120ms ease;
  }
  .settings-device-endpoint:hover:not(.is-active) .settings-endpoint-icon {
    color: hsl(var(--foreground));
  }
  .settings-endpoint-address {
    flex: 1 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-caption);
    line-height: 1.35;
    font-weight: 400;
  }
  .settings-device-endpoint.is-active .settings-endpoint-address {
    color: hsl(var(--primary));
    font-weight: 500;
  }
  .settings-device-endpoint-actions {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex: none;
  }
  .entity-card-spinner {
    width: 14px;
    height: 14px;
  }
  @media (hover: none), (pointer: coarse) {
    .settings-device-select {
      min-height: 44px;
    }
    .settings-device-endpoint-select {
      min-height: 40px;
    }
    .settings-device-more {
      width: 36px;
      height: 36px;
    }
  }
</style>
