<template>
  <li
    class="entity-card remote-auth-card"
    :class="{ 'is-revoked': !isActive }"
    @contextmenu="onCardContextMenu"
    @keydown="onCardKeydown"
  >
    <AppTooltip>
      <div class="remote-auth-main" tabindex="0">
        <AppIcon
          :name="resolveGrantDeviceIcon(device.deviceLabel)"
          class="remote-auth-device-icon"
        />
        <div class="remote-auth-meta">
          <span class="entity-card-name">{{ device.deviceLabel }}</span>
          <span v-if="compactActivityText" class="entity-card-subtitle">
            {{ compactActivityText }}
          </span>
        </div>
      </div>
      <template #content>
        <div class="remote-auth-tooltip">
          <div class="remote-auth-tooltip-row">
            <span class="remote-auth-tooltip-key">{{ t("remoteAccess.authorizedAt") }}</span>
            <span class="remote-auth-tooltip-val">{{ formatTimestamp(device.createdAt) }}</span>
          </div>
          <div v-if="device.lastSeenAt" class="remote-auth-tooltip-row">
            <span class="remote-auth-tooltip-key">{{ t("remoteAccess.lastUsedColumn") }}</span>
            <span class="remote-auth-tooltip-val">{{ formatTimestamp(device.lastSeenAt) }}</span>
          </div>
          <div class="remote-auth-tooltip-row">
            <span class="remote-auth-tooltip-key">{{ t("remoteAccess.sourceColumn") }}</span>
            <span class="remote-auth-tooltip-val">{{ channelsSummary }}</span>
          </div>
          <div v-if="deviceTitle" class="remote-auth-tooltip-id">
            {{ deviceTitle }}
          </div>
        </div>
      </template>
    </AppTooltip>

    <div class="entity-card-actions remote-auth-actions">
      <div class="remote-auth-channels">
        <AppTooltip
          v-for="mode in device.accessModes"
          :key="mode"
          :text="t(`remoteAccess.source.${mode}`)"
        >
          <span class="remote-channel-badge" :aria-label="t(`remoteAccess.source.${mode}`)">
            <AppIcon :name="channelIcon(mode)" class="remote-channel-icon" />
            <span class="remote-channel-label">{{ t(`remoteAccess.source.${mode}`) }}</span>
          </span>
        </AppTooltip>
      </div>
      <DropdownMenuRoot v-if="isActive" v-model:open="menuOpen" :modal="false">
        <DropdownMenuTrigger as-child>
          <button
            type="button"
            class="icon-button entity-card-more"
            :disabled="busy"
            :aria-label="t('remoteAccess.manageDevice', { device: device.deviceLabel })"
            :title="t('remoteAccess.manageDevice', { device: device.deviceLabel })"
            @click.stop
          >
            <AppIcon name="more" />
          </button>
        </DropdownMenuTrigger>
        <DropdownMenuPortal>
          <DropdownMenuContent
            class="room-switcher-menu"
            :aria-label="t('remoteAccess.manageDevice', { device: device.deviceLabel })"
            side="bottom"
            align="end"
            :side-offset="4"
            :collision-padding="12"
          >
            <DropdownMenuItem
              class="room-menu-action room-menu-danger"
              :disabled="busy"
              @select="emit('requestRevoke', device)"
            >
              <AppIcon name="trash" />{{ t("remoteAccess.revoke") }}
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenuPortal>
      </DropdownMenuRoot>
      <span v-else class="remote-auth-revoked">
        {{ t(`remoteAccess.grantStatus.${device.status}`) }}
      </span>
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
  import { computed, onBeforeUnmount, ref } from "vue";
  import { useI18n } from "vue-i18n";

  import AppIcon from "@/components/AppIcon.vue";
  import AppTooltip from "@/components/AppTooltip.vue";
  import { peerModeIcon } from "@/domains/remote/peerMenuGroups";
  import {
    resolveGrantDeviceIcon,
    type AggregatedDeviceGrant,
    type RemoteAccessChannel,
  } from "@/domains/settings/remoteAuthGrants";
  import { buildAuthGrantCardMenuItems } from "@/domains/settings/settingsCardContextMenu";
  import {
    onContextMenuOpen,
    openContextMenuFromEvent,
    openContextMenuFromKeyboard,
  } from "@/services/contextMenu";
  import { formatCompactDateTime, formatDateTime } from "@/utils/time";

  const props = defineProps<{
    device: AggregatedDeviceGrant;
    busy: boolean;
  }>();

  const emit = defineEmits<{
    requestRevoke: [device: AggregatedDeviceGrant];
  }>();

  const { t } = useI18n();
  const menuOpen = ref(false);

  const stopContextMenuListener = onContextMenuOpen(() => {
    menuOpen.value = false;
  });

  onBeforeUnmount(() => {
    stopContextMenuListener();
  });

  const isActive = computed(() => props.device.status === "active");

  function buildCardContextMenuOptions() {
    const items = buildAuthGrantCardMenuItems({
      isActive: isActive.value,
      busy: props.busy,
      translate: t,
      onRevoke: () => {
        if (isActive.value && !props.busy) {
          emit("requestRevoke", props.device);
        }
      },
    });
    if (!items.length) {
      return null;
    }
    return {
      ariaLabel: t("remoteAccess.manageDevice", { device: props.device.deviceLabel }),
      items,
    };
  }

  function onCardContextMenu(event: MouseEvent): void {
    const options = buildCardContextMenuOptions();
    if (options) {
      openContextMenuFromEvent(event, options);
    }
  }

  function onCardKeydown(event: KeyboardEvent): void {
    const options = buildCardContextMenuOptions();
    if (options) {
      openContextMenuFromKeyboard(event, options);
    }
  }

  const deviceTitle = computed(() =>
    [props.device.fingerprint, props.device.clientDeviceId]
      .filter((part): part is string => typeof part === "string" && part.length > 0)
      .join(" · "),
  );

  const channelsSummary = computed(() =>
    props.device.accessModes.map((mode) => t(`remoteAccess.source.${mode}`)).join(" · "),
  );

  const compactActivityText = computed(() => {
    if (props.device.lastSeenAt) {
      return `${t("remoteAccess.lastUsedColumn")} ${formatCompactTimestamp(props.device.lastSeenAt)}`;
    }
    if (props.device.createdAt) {
      return `${t("remoteAccess.authorizedAt")} ${formatCompactTimestamp(props.device.createdAt)}`;
    }
    return "";
  });

  function channelIcon(mode: RemoteAccessChannel): "network" | "globe" {
    return peerModeIcon(mode) === "network" ? "network" : "globe";
  }

  function formatTimestamp(value: string | null): string {
    if (!value) {
      return "";
    }
    const parsed = Date.parse(value);
    return Number.isNaN(parsed) ? value : formatDateTime(value);
  }

  function formatCompactTimestamp(value: string | null): string {
    if (!value) {
      return "";
    }
    const parsed = Date.parse(value);
    return Number.isNaN(parsed) ? value : formatCompactDateTime(value);
  }
</script>

<style scoped>
  .remote-auth-card {
    gap: 12px;
    padding: 8px 8px 8px 12px;
  }
  .remote-auth-card:hover {
    border-color: hsl(var(--border));
  }
  .remote-auth-main {
    flex: 1 1 auto;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 40px;
    padding: 0;
    border-radius: var(--radius-xs);
    outline: none;
    transition: opacity 120ms ease;
  }
  .remote-auth-main:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: 2px;
  }
  .remote-auth-card.is-revoked .remote-auth-main,
  .remote-auth-card.is-revoked .remote-auth-channels {
    opacity: 0.58;
  }
  .remote-auth-card.is-revoked:hover .remote-auth-main,
  .remote-auth-card.is-revoked:hover .remote-auth-channels {
    opacity: 0.85;
  }
  .remote-auth-device-icon {
    flex: none;
    width: 16px;
    height: 16px;
    color: hsl(var(--muted-foreground));
  }
  .remote-auth-meta {
    flex: 1 1 auto;
    min-width: 0;
    display: grid;
    gap: 2px;
  }
  .remote-auth-actions {
    gap: 8px;
  }
  .remote-auth-channels {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex: none;
    transition: opacity 120ms ease;
  }
  .remote-auth-revoked {
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    white-space: nowrap;
  }
</style>
