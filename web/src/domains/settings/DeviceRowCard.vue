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
          <span v-if="device.isLocalSelf" class="remote-mode-badge is-local">{{
            t("peers.localTag")
          }}</span>
          <template v-else>
            <span
              v-for="channel in device.channels"
              :key="channel.id"
              class="remote-mode-badge"
              :class="{ 'is-active-channel': channel.active }"
              :title="channel.title"
            >
              {{ t(`peers.channel.${channel.mode}`) }}
            </span>
          </template>
          <span
            v-if="device.statusBadge"
            class="status-badge"
            :data-tone="peerStatusTone(device.statusBadge)"
          >
            {{ t(`peers.${device.statusBadge}`) }}
          </span>
        </span>
      </span>
    </button>
    <div class="entity-card-actions">
      <AppSpinner v-if="switching" class="entity-card-spinner" />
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
              @select="emit('refresh')"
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

  defineProps<{
    device: UnifiedDeviceRow;
    busy: boolean;
    switching: boolean;
    menuDisabled: boolean;
  }>();

  const emit = defineEmits<{
    select: [device: UnifiedDeviceRow];
    refresh: [];
    rename: [device: UnifiedDeviceRow];
    removeDevice: [device: UnifiedDeviceRow];
  }>();

  const { t } = useI18n();
</script>

<style scoped>
  .entity-card-spinner {
    width: 14px;
    height: 14px;
  }
</style>
