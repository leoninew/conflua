<template>
  <AppTooltip v-if="headerIcon" :text="t('peers.connectionsTitle')">
    <button
      type="button"
      class="icon-button desktop-peer-rail-trigger desktop-peer-header-trigger"
      :class="{ 'is-remote': Boolean(activePeer) }"
      :aria-label="t('peers.connectionsTitle')"
      @click="openConnectionsPage"
    >
      <AppIcon :name="activePeer ? 'monitor-cloud' : 'monitor'" />
    </button>
  </AppTooltip>
  <div v-else class="desktop-peer-menubar" :class="{ 'is-rail': rail }">
    <DropdownMenuRoot :modal="false" @update:open="refreshMenu">
      <AppTooltip v-if="rail" :text="triggerTitle">
        <DropdownMenuTrigger
          class="icon-button room-panel-restore desktop-peer-rail-trigger"
          :class="{ 'is-remote': Boolean(activePeer) }"
          :disabled="connecting"
          :aria-label="`${t('peers.switcher')} · ${activeDisplayName}`"
        >
          <AppIcon :name="activePeer ? 'monitor-cloud' : 'monitor'" />
        </DropdownMenuTrigger>
      </AppTooltip>
      <DropdownMenuTrigger
        v-else
        class="remote-instance-button"
        :class="{ 'is-remote': Boolean(activePeer) }"
        :disabled="connecting"
        :title="triggerTitle"
        :aria-label="`${t('peers.switcher')} · ${activeDisplayName}`"
      >
        <AppIcon :name="activePeer ? 'monitor-cloud' : 'monitor'" class="remote-instance-icon" />
        <span class="remote-instance-id">{{ activeDisplayName }}</span>
        <span
          v-if="activePeer || localLabel"
          class="remote-mode-badge"
          :class="{ 'is-local': !activePeer }"
          >{{ activeModeTag }}</span
        >
        <span class="remote-instance-action">
          <span class="remote-instance-action-label">{{ t("peers.switcher") }}</span>
          <ArrowLeftRight :size="14" :stroke-width="1.8" aria-hidden="true" />
        </span>
      </DropdownMenuTrigger>
      <DropdownMenuPortal :disabled="inDrawer">
        <DropdownMenuContent
          class="room-switcher-menu desktop-peer-menu"
          :side="rail ? 'right' : 'top'"
          :align="rail ? 'end' : 'start'"
          :side-offset="8"
          :collision-padding="12"
          :aria-label="t('peers.switcher')"
        >
          <div class="peer-menu-list">
            <DropdownMenuItem
              v-for="row in menuRows"
              :key="row.id"
              class="entity-card peer-menu-card"
              :class="{ 'is-active': row.isActive }"
              :aria-current="row.isActive || undefined"
              :title="row.title"
              @select="row.onSelect"
            >
              <AppIcon :name="row.icon" class="entity-card-icon" />
              <span class="entity-card-meta">
                <span class="entity-card-name-row">
                  <span class="entity-card-name">{{ row.label }}</span>
                  <span
                    v-if="row.statusBadge"
                    class="status-badge"
                    :data-tone="peerStatusTone(row.statusBadge)"
                  >
                    {{ t(`peers.${row.statusBadge}`) }}
                  </span>
                </span>
                <span class="entity-card-subtitle">{{ row.subtitle }}</span>
              </span>
              <span v-if="row.liveStatus" class="device-live-status" :data-status="row.liveStatus">
                {{ t(`peers.liveStatus.${row.liveStatus}`) }}
              </span>
            </DropdownMenuItem>
          </div>
          <DropdownMenuSeparator class="peer-menu-separator" />
          <DropdownMenuItem as-child @select="add">
            <AppButton variant="primary" class="peer-menu-add-btn">
              <template #icon><AppIcon name="plus" /></template>
              {{ t("peers.add") }}
            </AppButton>
          </DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenuPortal>
    </DropdownMenuRoot>
  </div>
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
  import { computed, onScopeDispose, ref } from "vue";
  import { useI18n } from "vue-i18n";
  import { useRouter } from "vue-router";

  import AppButton from "@/components/AppButton.vue";
  import AppIcon from "@/components/AppIcon.vue";
  import AppTooltip from "@/components/AppTooltip.vue";
  import { buildUnreachableToastMessage } from "@/domains/remote/connectionsError";
  import {
    formatEndpointTitle,
    normalizeEndpointOrigin,
    peerStatusTone,
    type DeviceLiveStatus,
  } from "@/domains/settings/unifiedDeviceTypes";
  import { describeApiError } from "@/services/api";
  import { activePeer, syncActiveDesktopPeer } from "@/services/remoteContext";
  import {
    checkPeerAccess,
    listPeerDirectory,
    type RemotePeerTargetView,
  } from "@/services/remotePeersApi";
  import { useToastsStore } from "@/stores/toasts";
  import { useDesktopPeerSwitcher } from "./desktopPeerSwitcher";

  defineProps<{ inDrawer?: boolean; rail?: boolean; headerIcon?: boolean }>();
  const emit = defineEmits<{ select: [] }>();
  const { t } = useI18n();
  const router = useRouter();
  const {
    localLabel,
    targets,
    liveStatuses,
    setLiveStatus,
    pruneLiveStatuses,
    probeTargetStatus,
    openAddDialog,
    openPairing,
    select,
  } = useDesktopPeerSwitcher();
  const toasts = useToastsStore();
  const connecting = ref(false);
  const localDisplayName = computed(() => localLabel.value || t("peers.local"));
  const activeDisplayName = computed(() => activePeer.value?.label ?? localDisplayName.value);
  const activeModeTag = computed(() =>
    activePeer.value ? t(`peers.channel.${activePeer.value.mode}`) : t("peers.localTag"),
  );
  const triggerTitle = computed(() => {
    if (activePeer.value) {
      return `${t("peers.switcher")} · ${activePeer.value.label} (${t(`peers.channel.${activePeer.value.mode}`)})`;
    }
    return localLabel.value
      ? `${t("peers.switcher")} · ${localLabel.value} (${t("peers.localTag")})`
      : t("peers.switcher");
  });

  interface PeerMenuRow {
    id: string;
    label: string;
    subtitle: string;
    icon: "monitor" | "monitor-cloud";
    isActive: boolean;
    title: string;
    liveStatus?: DeviceLiveStatus;
    statusBadge?: RemotePeerTargetView["status"];
    onSelect: () => void;
  }

  const menuRows = computed<PeerMenuRow[]>(() => {
    const localRow: PeerMenuRow = {
      id: "__local__",
      label: localDisplayName.value,
      subtitle: t("peers.localTag"),
      icon: "monitor",
      isActive: !activePeer.value,
      title: localDisplayName.value,
      onSelect: chooseLocal,
    };
    const remoteRows: PeerMenuRow[] = targets.value.map((target) => {
      const modeLabel = t(`peers.channel.${target.mode}`);
      const origin = normalizeEndpointOrigin(target.baseUrl);
      return {
        id: target.targetId,
        label: target.label,
        subtitle: origin ? `${modeLabel} ${origin}` : modeLabel,
        icon: "monitor-cloud",
        isActive: activePeer.value?.targetId === target.targetId,
        title: formatTargetAddress(target),
        liveStatus: liveStatuses.value[target.targetId],
        statusBadge: target.status !== "authorized" ? target.status : undefined,
        onSelect: () => void connect(target),
      };
    });
    return [localRow, ...remoteRows];
  });
  const controller = new AbortController();
  let listRequest: AbortController | undefined;
  let probeRequest: AbortController | undefined;
  onScopeDispose(() => {
    controller.abort();
    listRequest?.abort();
    probeRequest?.abort();
  });

  async function refreshMenu(open: boolean) {
    listRequest?.abort();
    probeRequest?.abort();
    if (!open) {
      return;
    }
    listRequest = new AbortController();
    const { signal } = listRequest;
    try {
      const directory = await listPeerDirectory(signal);
      if (!signal.aborted) {
        targets.value = directory.targets;
        localLabel.value = directory.localLabel;
        pruneLiveStatuses(directory.targets.map((item) => item.targetId));
        const active = directory.targets.find(
          (item) => item.targetId === activePeer.value?.targetId,
        );
        if (active) {
          syncActiveDesktopPeer(active);
        }
        probeRequest = new AbortController();
        const probeSignal = probeRequest.signal;
        for (const item of directory.targets) {
          void probeTargetStatus(item.targetId, probeSignal);
        }
      }
    } catch (error) {
      if (!signal.aborted) {
        targets.value = [];
        toasts.error(describeApiError(error, "peers.failed"));
      }
    }
  }

  function chooseLocal() {
    emit("select");
    select();
  }

  function add() {
    emit("select");
    openAddDialog({ navigateOnSuccess: true });
  }

  function openConnectionsPage() {
    emit("select");
    void router.push({ name: "preferences", hash: "#settings-remote-hosts" });
  }

  function formatTargetAddress(target: RemotePeerTargetView): string {
    return formatEndpointTitle(target.baseUrl, target.mode, target.serverDeviceId);
  }

  async function connect(target: RemotePeerTargetView) {
    if (connecting.value) {
      return;
    }
    connecting.value = true;
    const { signal } = controller;
    try {
      const { state, target: verified } = await checkPeerAccess(target.targetId, signal);
      if (signal.aborted) {
        return;
      }
      if (state === "offline") {
        setLiveStatus(target.targetId, "offline");
        toasts.error(buildUnreachableToastMessage(target.label));
        return;
      }
      setLiveStatus(target.targetId, "online");
      emit("select");
      if (state === "authorized") {
        select(verified);
      } else {
        openPairing(verified, false, { navigateOnSuccess: true });
      }
    } catch {
      if (!signal.aborted) {
        setLiveStatus(target.targetId, "offline");
        toasts.error(buildUnreachableToastMessage(target.label));
      }
    } finally {
      connecting.value = false;
    }
  }
</script>

<style scoped>
  .desktop-peer-header-trigger {
    flex: none;
    width: 32px;
    height: 32px;
  }
  .desktop-peer-header-trigger :deep(svg) {
    width: 20px;
    height: 20px;
  }
  .desktop-peer-rail-trigger.is-remote {
    color: hsl(var(--primary));
  }
  :global(.room-switcher-menu.desktop-peer-menu) {
    width: min(312px, calc(100vw - 24px));
    min-width: min(280px, calc(100vw - 24px));
    max-width: min(352px, calc(100vw - 24px));
    max-height: var(--reka-dropdown-menu-content-available-height);
    padding: 8px;
    border-radius: var(--radius-md);
  }
  :global(.desktop-peer-menu svg) {
    flex-shrink: 0;
  }
  :global(.desktop-peer-menu .peer-menu-list) {
    display: grid;
    gap: 0;
    max-height: min(280px, 46vh);
    overflow-y: auto;
  }
  :global(.room-switcher-menu.desktop-peer-menu .peer-menu-card) {
    position: relative;
    width: 100%;
    min-width: 0;
    padding: 8px 10px;
    gap: 10px;
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    box-shadow: none;
    cursor: pointer;
    outline: none;
    text-align: left;
  }
  :global(.desktop-peer-menu .peer-menu-card + .peer-menu-card::before) {
    content: "";
    position: absolute;
    top: 0;
    left: 10px;
    right: 10px;
    height: 1px;
    background: hsl(var(--border) / 0.65);
    pointer-events: none;
    transition: opacity 120ms ease;
  }
  :global(.desktop-peer-menu .peer-menu-card.is-active::before),
  :global(.desktop-peer-menu .peer-menu-card:hover::before),
  :global(.desktop-peer-menu .peer-menu-card[data-highlighted]::before),
  :global(.desktop-peer-menu .peer-menu-card.is-active + .peer-menu-card::before),
  :global(.desktop-peer-menu .peer-menu-card:hover + .peer-menu-card::before),
  :global(.desktop-peer-menu .peer-menu-card[data-highlighted] + .peer-menu-card::before) {
    opacity: 0;
  }
  :global(.desktop-peer-menu .peer-menu-card .entity-card-icon) {
    width: 16px;
    height: 16px;
  }
  :global(.desktop-peer-menu .peer-menu-card .entity-card-meta) {
    gap: 2px;
  }
  :global(.desktop-peer-menu .peer-menu-card .entity-card-name) {
    font-size: var(--font-size-body);
    line-height: 1.35;
  }
  :global(.desktop-peer-menu .peer-menu-card .entity-card-subtitle),
  :global(.desktop-peer-menu .peer-menu-card .device-live-status) {
    font-size: var(--font-size-caption);
    line-height: 1.3;
  }
  :global(.desktop-peer-menu .peer-menu-card:hover:not(.is-active)),
  :global(.desktop-peer-menu .peer-menu-card[data-highlighted]:not(.is-active)) {
    background: hsl(var(--muted) / 0.75);
  }
  :global(.desktop-peer-menu .peer-menu-card.is-active) {
    background: var(--selection-background);
  }
  :global(.desktop-peer-menu .peer-menu-card.is-active:hover),
  :global(.desktop-peer-menu .peer-menu-card[data-highlighted].is-active) {
    background: color-mix(in srgb, hsl(var(--primary)) 16%, hsl(var(--card)));
  }
  :global(.desktop-peer-menu .peer-menu-separator) {
    height: 1px;
    margin: 8px 2px;
    background: hsl(var(--border) / 0.7);
  }
  :global(.desktop-peer-menu .peer-menu-add-btn) {
    width: 100%;
    min-height: 36px;
    padding: 7px 12px;
    outline: none;
  }
  :global(.desktop-peer-menu .peer-menu-add-btn[data-highlighted]) {
    filter: brightness(0.94);
  }
  @media (hover: none), (pointer: coarse) {
    :global(.desktop-peer-menu .peer-menu-card) {
      min-height: 48px;
      padding: 8px 10px;
    }
    :global(.desktop-peer-menu .peer-menu-add-btn) {
      min-height: 40px;
    }
  }
</style>
