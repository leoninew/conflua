<template>
  <AppTooltip v-if="visible && (rail || headerIcon)" :text="buttonTitle">
    <button
      type="button"
      class="icon-button"
      :class="
        headerIcon ? 'remote-header-host-button' : 'room-panel-restore remote-rail-host-button'
      "
      :aria-label="buttonAriaLabel"
      @click="handleAction"
    >
      <AppIcon :name="activeIcon" />
    </button>
  </AppTooltip>
  <button
    v-else-if="visible"
    type="button"
    class="remote-instance-button is-remote"
    :aria-label="buttonAriaLabel"
    :title="buttonTitle"
    @click="handleAction"
  >
    <AppIcon :name="activeIcon" class="remote-instance-icon" />
    <span class="remote-instance-id">{{ displayLabel }}</span>
    <span class="remote-instance-action">
      <span class="remote-instance-action-label">{{ actionLabel }}</span>
      <ArrowLeftRight v-if="canSwitchDevice" :size="14" :stroke-width="1.8" aria-hidden="true" />
      <AppIcon v-else name="chevron" />
    </span>
  </button>
</template>

<script setup lang="ts">
  import { ArrowLeftRight } from "@lucide/vue";
  import { computed } from "vue";
  import { useI18n } from "vue-i18n";
  import { useRouter } from "vue-router";

  import AppIcon from "@/components/AppIcon.vue";
  import AppTooltip from "@/components/AppTooltip.vue";
  import { peerModeIcon } from "@/domains/remote/peerMenuGroups";
  import {
    resolveGateDeviceLabel,
    resolveLanDeviceLabel,
  } from "@/domains/remote/remoteDeviceLabel";
  import {
    canOpenAndroidLocalHub,
    getAndroidShellInfo,
    isAndroidShell,
    openAndroidConnections,
  } from "@/services/capacitorShell";
  import { useRemoteContext } from "@/services/remoteContext";

  const props = withDefaults(
    defineProps<{ rail?: boolean; headerIcon?: boolean; sessionReady?: boolean }>(),
    {
      rail: false,
      headerIcon: false,
      sessionReady: true,
    },
  );
  const emit = defineEmits<{ select: [] }>();
  const { t } = useI18n();
  const router = useRouter();
  const remote = useRemoteContext();

  const shellInfo = computed(() => getAndroidShellInfo());
  const visible = computed(() => remote.accessMode.value !== "local" || isAndroidShell());
  const effectiveMode = computed<"lan" | "gate">(() =>
    remote.accessMode.value === "lan" ? "lan" : "gate",
  );
  const activeIcon = computed(() => peerModeIcon(effectiveMode.value));
  const modeTag = computed(() => t(`remoteAccess.source.${effectiveMode.value}`));
  const displayLabel = computed(() => {
    const androidDevice = shellInfo.value?.devices?.find(
      (device) =>
        (shellInfo.value?.activeDeviceId && device.id === shellInfo.value.activeDeviceId) ||
        (remote.serverDeviceId.value && device.serverDeviceId === remote.serverDeviceId.value),
    );
    if (androidDevice?.label) {
      return androidDevice.label;
    }
    if (effectiveMode.value === "lan") {
      return resolveLanDeviceLabel({
        lanLabel: remote.lanLabel.value,
        hostname: typeof window !== "undefined" ? window.location.hostname : "",
        fallback: t("remoteAccess.lanTitle"),
      });
    }
    return resolveGateDeviceLabel({
      knownInstances: remote.knownInstances.value,
      serverDeviceId: remote.serverDeviceId.value,
      fallback: t("remote.selectInstance"),
    });
  });
  const canSwitchDevice = computed(() => effectiveMode.value === "gate");
  const actionLabel = computed(() =>
    canSwitchDevice.value ? t("remote.switchAction") : t("peers.manageHostsShort"),
  );
  const buttonTitle = computed(() =>
    props.headerIcon ? t("peers.connectionsTitle") : `${displayLabel.value} (${modeTag.value})`,
  );
  const buttonAriaLabel = computed(() => {
    if (props.headerIcon) {
      return t("peers.connectionsTitle");
    }
    if (canSwitchDevice.value) {
      return `${t("remote.currentInstance", { serverDeviceId: displayLabel.value })} · ${t("peers.switcher")}`;
    }
    return `${t("remote.currentInstance", { serverDeviceId: displayLabel.value })} · ${t("peers.manageHosts")}`;
  });

  function handleAction(): void {
    emit("select");
    if (canOpenAndroidLocalHub() && openAndroidConnections()) {
      return;
    }
    void router.push({
      name: "connections",
    });
  }
</script>

<style scoped>
  .remote-rail-host-button {
    color: hsl(var(--primary));
  }
  .remote-header-host-button {
    flex: none;
    width: 32px;
    height: 32px;
  }
  .remote-header-host-button :deep(svg) {
    width: 20px;
    height: 20px;
  }
</style>
