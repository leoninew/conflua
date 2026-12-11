<template>
  <li
    class="entity-card"
    :class="{ 'is-active': device.isCurrent }"
    :aria-current="device.isCurrent ? 'true' : undefined"
  >
    <button
      type="button"
      class="entity-card-select"
      :class="{ 'is-static': !device.canSwitch }"
      :disabled="busy"
      :title="device.address"
      @click="emit('select', device)"
    >
      <AppIcon :name="device.icon" class="entity-card-icon" />
      <span class="entity-card-meta">
        <span class="entity-card-name-row">
          <span class="entity-card-name" :title="device.label">{{ device.label }}</span>
          <span
            v-if="device.statusBadge"
            class="status-badge"
            :data-tone="peerStatusTone(device.statusBadge)"
          >
            {{ t(`peers.${device.statusBadge}`) }}
          </span>
        </span>
        <span v-if="subtitleText" class="entity-card-subtitle" :title="subtitleText">{{
          subtitleText
        }}</span>
      </span>
    </button>
    <div class="entity-card-actions">
      <AppSpinner v-if="switching" class="entity-card-spinner" />
      <span
        v-else-if="device.liveStatus"
        class="device-live-status"
        :data-status="device.liveStatus"
      >
        {{ t(`peers.liveStatus.${device.liveStatus}`) }}
      </span>
      <DropdownMenuRoot v-if="hasDeviceRowMenu(device)" :modal="false">
        <DropdownMenuTrigger as-child>
          <button
            type="button"
            class="icon-button entity-card-more"
            :disabled="menuDisabled"
            :aria-label="t('peers.manageDevice', { name: device.label })"
            :title="t('peers.manageDevice', { name: device.label })"
            @click.stop
          >
            <AppIcon name="more" />
          </button>
        </DropdownMenuTrigger>
        <DropdownMenuPortal>
          <DropdownMenuContent
            class="room-switcher-menu"
            :aria-label="t('peers.manageDevice', { name: device.label })"
            side="bottom"
            align="end"
            :side-offset="4"
            :collision-padding="12"
          >
            <DropdownMenuItem
              v-if="device.canRefresh"
              class="room-menu-action"
              @select="emit('refresh', device)"
            >
              <AppIcon name="refresh" />{{ t("gateways.refresh") }}
            </DropdownMenuItem>
            <DropdownMenuItem
              v-if="device.canRename"
              class="room-menu-action"
              @select="emit('rename', device)"
            >
              <AppIcon name="edit" />{{ t("peers.renameShort") }}
            </DropdownMenuItem>
            <DropdownMenuItem
              v-if="device.canRemove"
              class="room-menu-action room-menu-danger"
              :disabled="device.removeDisabled"
              @select="emit('removeDevice', device)"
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
  import { computed } from "vue";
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
  import {
    hasDeviceRowMenu,
    peerStatusTone,
    type UnifiedDeviceRow,
  } from "@/domains/settings/unifiedDeviceTypes";

  const props = defineProps<{
    device: UnifiedDeviceRow;
    busy: boolean;
    switching: boolean;
    menuDisabled: boolean;
  }>();

  const emit = defineEmits<{
    select: [device: UnifiedDeviceRow];
    refresh: [device: UnifiedDeviceRow];
    rename: [device: UnifiedDeviceRow];
    removeDevice: [device: UnifiedDeviceRow];
  }>();

  const { t } = useI18n();

  const subtitleText = computed(() => {
    if (props.device.isLocalSelf) {
      return t("peers.localTag");
    }
    const channel = props.device.channels[0];
    if (!channel) {
      return "";
    }
    const modeLabel = t(`peers.channel.${channel.mode}`);
    return channel.origin ? `${modeLabel} ${channel.origin}` : modeLabel;
  });
</script>

<style scoped>
  .entity-card-subtitle {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 400;
    color: hsl(var(--muted-foreground));
  }
  .entity-card-spinner {
    width: 14px;
    height: 14px;
  }
  .device-live-status {
    flex: none;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 400;
    white-space: nowrap;
    color: hsl(var(--muted-foreground));
  }
  .device-live-status[data-status="online"] {
    color: hsl(var(--success));
  }
</style>
