<template>
  <MenubarRoot
    class="desktop-peer-menubar"
    :aria-label="t('peers.switcher')"
    @update:model-value="refreshMenu"
  >
    <MenubarMenu value="peers">
      <MenubarTrigger
        class="remote-instance-button"
        :disabled="connecting"
        :title="t('peers.switcher')"
        :aria-label="`${t('peers.switcher')} · ${activePeer?.label ?? t('peers.local')}`"
      >
        <AppIcon :name="activePeer ? 'monitor-cloud' : 'monitor'" class="remote-instance-icon" />
        <span class="remote-instance-id">{{ activePeer?.label ?? t("peers.local") }}</span>
        <span class="remote-instance-action">
          <span class="remote-instance-action-label">{{ t("peers.switcher") }}</span>
          <AppIcon name="chevron-down" class="peer-chevron" />
        </span>
      </MenubarTrigger>
      <MenubarPortal :disabled="inDrawer">
        <MenubarContent
          class="room-switcher-menu desktop-peer-menu"
          side="top"
          align="start"
          :side-offset="8"
          :collision-padding="12"
          :aria-label="t('peers.switcher')"
        >
          <MenubarItem
            class="room-menu-action"
            :aria-current="!activePeer || undefined"
            @select="chooseLocal"
          >
            <AppIcon name="monitor" /><span class="remote-instance-id">{{ t("peers.local") }}</span
            ><AppIcon v-if="!activePeer" name="check" />
          </MenubarItem>
          <MenubarItem
            v-for="peer in targets"
            :key="peer.targetId"
            class="room-menu-action"
            :aria-current="peer.targetId === activePeer?.targetId || undefined"
            @select="connect(peer)"
          >
            <AppIcon name="monitor-cloud" /><span class="remote-instance-id">{{ peer.label }}</span
            ><span class="peer-mode">{{ t(`remoteAccess.source.${peer.mode}`) }}</span
            ><AppIcon v-if="peer.targetId === activePeer?.targetId" name="check" />
          </MenubarItem>
          <MenubarSeparator class="peer-menu-separator" />
          <MenubarItem class="room-menu-action" @select="add"
            ><AppIcon name="plus" />{{ t("peers.add") }}</MenubarItem
          >
        </MenubarContent>
      </MenubarPortal>
    </MenubarMenu>
  </MenubarRoot>
</template>

<script setup lang="ts">
  import {
    MenubarRoot,
    MenubarMenu,
    MenubarTrigger,
    MenubarPortal,
    MenubarContent,
    MenubarItem,
    MenubarSeparator,
  } from "reka-ui";
  import { onScopeDispose, ref } from "vue";
  import { useI18n } from "vue-i18n";
  import AppIcon from "@/components/AppIcon.vue";
  import { describeApiError } from "@/services/api";
  import { activePeer } from "@/services/remoteContext";
  import { listPeers, checkPeerAccess, type RemotePeerTargetView } from "@/services/remotePeersApi";
  import { useToastsStore } from "@/stores/toasts";
  import { useDesktopPeerSwitcher } from "./desktopPeerSwitcher";

  defineProps<{ inDrawer?: boolean }>();
  const emit = defineEmits<{ select: [] }>();
  const { t } = useI18n();
  const { managing, openPairing, select } = useDesktopPeerSwitcher();
  const toasts = useToastsStore();
  const targets = ref<RemotePeerTargetView[]>([]);
  const connecting = ref(false);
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
      const peers = await listPeers(signal);
      if (!signal.aborted) {
        targets.value = peers;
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

  async function connect(peer: RemotePeerTargetView) {
    if (connecting.value) {
      return;
    }
    connecting.value = true;
    const { signal } = controller;
    try {
      const { state, target } = await checkPeerAccess(peer.targetId, signal);
      if (signal.aborted) {
        return;
      }
      if (state === "offline") {
        toasts.error({ key: "remote.offlineNotice", params: { instanceId: peer.label } });
        return;
      }
      emit("select");
      if (state === "authorized") {
        select(target);
      } else {
        openPairing(target, false);
      }
    } catch (error) {
      if (!signal.aborted) {
        toasts.error(describeApiError(error, "peers.failed"));
      }
    } finally {
      connecting.value = false;
    }
  }
</script>

<style scoped>
  .desktop-peer-menu {
    max-height: var(--reka-menubar-content-available-height);
  }
  .desktop-peer-menu svg {
    flex-shrink: 0;
  }
  .peer-chevron {
    transform: rotate(180deg);
  }
  .peer-mode {
    border-radius: 4px;
    padding: 1px 5px;
    color: hsl(var(--primary));
    background: hsl(var(--primary) / 0.1);
    font-size: var(--font-size-caption);
  }
  .peer-menu-separator {
    height: 1px;
    margin: 4px 0;
    background: hsl(var(--border));
  }
</style>
