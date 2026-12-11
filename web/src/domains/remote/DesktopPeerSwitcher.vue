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
  <MenubarRoot
    v-else
    class="desktop-peer-menubar"
    :class="{ 'is-rail': rail }"
    :aria-label="t('peers.switcher')"
    @update:model-value="refreshMenu"
  >
    <MenubarMenu value="peers">
      <AppTooltip v-if="rail" :text="triggerTitle">
        <MenubarTrigger
          class="icon-button room-panel-restore desktop-peer-rail-trigger"
          :class="{ 'is-remote': Boolean(activePeer) }"
          :disabled="connecting"
          :aria-label="`${t('peers.switcher')} · ${activeDisplayName}`"
        >
          <AppIcon :name="activePeer ? 'monitor-cloud' : 'monitor'" />
        </MenubarTrigger>
      </AppTooltip>
      <MenubarTrigger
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
      </MenubarTrigger>
      <MenubarPortal :disabled="inDrawer">
        <MenubarContent
          class="room-switcher-menu desktop-peer-menu"
          :side="rail ? 'right' : 'top'"
          :align="rail ? 'end' : 'start'"
          :side-offset="8"
          :collision-padding="12"
          :aria-label="t('peers.switcher')"
        >
          <MenubarItem
            class="room-menu-action peer-menu-choice"
            :aria-current="!activePeer || undefined"
            :title="localDisplayName"
            @select="chooseLocal"
          >
            <AppIcon name="monitor" />
            <span class="remote-instance-id">{{ localDisplayName }}</span>
            <span class="remote-mode-badge is-local">{{ t("peers.localTag") }}</span>
            <span class="peer-menu-check" aria-hidden="true">
              <AppIcon v-if="!activePeer" name="check" />
            </span>
          </MenubarItem>
          <MenubarItem
            v-for="device in aggregatedDevices"
            :key="device.id"
            class="room-menu-action peer-menu-choice"
            :aria-current="device.isCurrent || undefined"
            :title="device.addressSummary"
            @select="connect(device)"
          >
            <AppIcon name="monitor-cloud" />
            <span class="remote-instance-id">{{ device.label }}</span>
            <span class="peer-menu-badges">
              <span
                v-for="mode in device.modes"
                :key="mode"
                class="remote-mode-badge"
                :class="{ 'is-active-channel': device.activeEndpoint?.mode === mode }"
                >{{ t(`peers.channel.${mode}`) }}</span
              >
            </span>
            <span class="peer-menu-check" aria-hidden="true">
              <AppIcon v-if="device.isCurrent" name="check" />
            </span>
          </MenubarItem>
          <MenubarSeparator class="peer-menu-separator" />
          <MenubarItem class="room-menu-action" @select="add">
            <AppIcon name="plus" />{{ t("peers.add") }}
          </MenubarItem>
          <MenubarItem class="room-menu-action" @select="manageHosts">
            <AppIcon name="settings" />{{ t("peers.manageHosts") }}
          </MenubarItem>
        </MenubarContent>
      </MenubarPortal>
    </MenubarMenu>
  </MenubarRoot>
</template>

<script setup lang="ts">
  import { ArrowLeftRight } from "@lucide/vue";
  import {
    MenubarContent,
    MenubarItem,
    MenubarMenu,
    MenubarPortal,
    MenubarRoot,
    MenubarSeparator,
    MenubarTrigger,
  } from "reka-ui";
  import { computed, onScopeDispose, ref } from "vue";
  import { useI18n } from "vue-i18n";
  import { useRouter } from "vue-router";

  import AppIcon from "@/components/AppIcon.vue";
  import AppTooltip from "@/components/AppTooltip.vue";
  import {
    aggregatePeerDevices,
    probePreferredPeerTarget,
    type AggregatedPeerDevice,
  } from "@/domains/remote/deviceDirectory";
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
  const { localLabel, managing, openPairing, select } = useDesktopPeerSwitcher();
  const toasts = useToastsStore();
  const targets = ref<RemotePeerTargetView[]>([]);
  const aggregatedDevices = computed(() =>
    aggregatePeerDevices(targets.value, activePeer.value?.targetId),
  );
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
  const controller = new AbortController();
  let listRequest: AbortController | undefined;
  onScopeDispose(() => {
    controller.abort();
    listRequest?.abort();
  });

  async function refreshMenu(open: boolean) {
    listRequest?.abort();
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
        const active = directory.targets.find(
          (item) => item.targetId === activePeer.value?.targetId,
        );
        if (active) {
          syncActiveDesktopPeer(active);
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
    managing.value = true;
  }

  function openConnectionsPage() {
    emit("select");
    void router.push({
      name: "connections",
    });
  }

  function manageHosts() {
    emit("select");
    void router.push({ name: "connections" });
  }

  async function connect(device: AggregatedPeerDevice) {
    if (connecting.value) {
      return;
    }
    connecting.value = true;
    const { signal } = controller;
    try {
      const outcome = await probePreferredPeerTarget(device.endpoints, checkPeerAccess, signal);
      if (signal.aborted) {
        return;
      }
      if (!outcome.preferred) {
        const allErrored =
          outcome.results.length > 0 && outcome.results.every((item) => item.state === "error");
        if (allErrored && outcome.firstError) {
          toasts.error(describeApiError(outcome.firstError, "peers.failed"));
        } else {
          toasts.error({ key: "remote.offlineNotice", params: { instanceId: device.label } });
        }
        return;
      }
      emit("select");
      if (outcome.preferred.state === "authorized") {
        select(outcome.preferred.endpoint);
      } else {
        openPairing(outcome.preferred.endpoint, false);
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
    min-width: min(300px, calc(100vw - 24px));
    max-width: min(420px, calc(100vw - 24px));
    max-height: var(--reka-menubar-content-available-height);
  }
  :global(.desktop-peer-menu svg) {
    flex-shrink: 0;
  }
  :global(.desktop-peer-menu .peer-menu-choice) {
    width: 100%;
    min-width: 0;
  }
  :global(.desktop-peer-menu .peer-menu-badges) {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    flex: none;
  }
  :global(.desktop-peer-menu .peer-menu-check) {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
    width: 16px;
    height: 16px;
    color: hsl(var(--primary));
  }
  :global(.desktop-peer-menu .peer-menu-check svg) {
    color: currentColor;
  }
  :global(.desktop-peer-menu .peer-menu-separator) {
    height: 1px;
    margin: 4px 0;
    background: hsl(var(--border));
  }
</style>
