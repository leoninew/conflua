<template>
  <AppTooltip v-if="visible && (rail || headerIcon)" :text="buttonTitle">
    <button
      type="button"
      class="icon-button"
      :class="
        headerIcon ? 'remote-header-host-button' : 'room-panel-restore remote-rail-host-button'
      "
      :disabled="!canInteract"
      :aria-label="buttonAriaLabel"
      @click="handleAction"
    >
      <AppIcon name="monitor-cloud" />
    </button>
  </AppTooltip>
  <button
    v-else-if="visible"
    type="button"
    class="remote-instance-button"
    :disabled="!canInteract"
    :aria-label="buttonAriaLabel"
    :title="buttonTitle"
    @click="handleAction"
  >
    <AppIcon name="monitor-cloud" class="remote-instance-icon" />
    <span class="remote-instance-id">{{ displayLabel }}</span>
    <span class="remote-instance-mode-tag">{{ modeTag }}</span>
    <span v-if="canInteract" class="remote-instance-action">
      <span class="remote-instance-action-label">{{ actionLabel }}</span>
      <ArrowLeftRight
        v-if="canSwitchDevice || useAndroidGatewayFallback"
        :size="14"
        :stroke-width="1.8"
        aria-hidden="true"
      />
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
  import { openInstanceSwitcher } from "@/domains/remote/instanceSwitcher";
  import {
    resolveGateDeviceLabel,
    resolveLanDeviceLabel,
  } from "@/domains/remote/remoteDeviceLabel";
  import {
    canOpenAndroidGatewayManager,
    getAndroidShellInfo,
    isAndroidShell,
    openAndroidGatewayManager,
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
  const modeTag = computed(() => t(`remoteAccess.source.${effectiveMode.value}`));
  const displayLabel = computed(() => {
    if (effectiveMode.value === "lan") {
      return resolveLanDeviceLabel({
        lanLabel: remote.lanLabel.value,
        gatewayLabel: shellInfo.value?.activeGateway?.label,
        hostname: typeof window !== "undefined" ? window.location.hostname : "",
        fallback: t("remoteAccess.lanTitle"),
      });
    }
    return resolveGateDeviceLabel({
      knownInstances: remote.knownInstances.value,
      instanceId: remote.instanceId.value,
      fallback: t("remote.selectInstance"),
    });
  });
  const canSwitchDevice = computed(() => effectiveMode.value === "gate");
  const useAndroidGatewayFallback = computed(
    () => effectiveMode.value === "lan" && !props.sessionReady && canOpenAndroidGatewayManager(),
  );
  const canInteract = computed(
    () =>
      props.headerIcon ||
      canSwitchDevice.value ||
      props.sessionReady ||
      useAndroidGatewayFallback.value,
  );
  const actionLabel = computed(() => {
    if (canSwitchDevice.value) {
      return t("remote.switchAction");
    }
    if (useAndroidGatewayFallback.value) {
      return t("gateways.switchAction");
    }
    return t("peers.manageHostsShort");
  });
  const buttonTitle = computed(() =>
    props.headerIcon ? t("peers.connectionsTitle") : `${displayLabel.value} (${modeTag.value})`,
  );
  const buttonAriaLabel = computed(() => {
    if (props.headerIcon) {
      return t("peers.connectionsTitle");
    }
    if (canSwitchDevice.value) {
      return `${t("remote.currentInstance", { instanceId: displayLabel.value })} · ${t("peers.switcher")}`;
    }
    if (useAndroidGatewayFallback.value) {
      return `${t("remote.currentInstance", { instanceId: displayLabel.value })} · ${t("gateways.switchAction")}`;
    }
    return `${t("remote.currentInstance", { instanceId: displayLabel.value })} · ${t("peers.manageHosts")}`;
  });

  function handleAction(): void {
    if (!canInteract.value) {
      return;
    }
    emit("select");
    if (props.headerIcon) {
      void router.push({
        name: "connections",
        state: { fromAppHeader: true },
      });
      return;
    }
    if (effectiveMode.value === "gate") {
      openInstanceSwitcher();
      return;
    }
    if (useAndroidGatewayFallback.value) {
      openAndroidGatewayManager("list");
      return;
    }
    void router.push({
      name: "connections",
      state: { fromAppHeader: true },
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
  .remote-instance-mode-tag {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
    min-width: 40px;
    padding: 1px 5px;
    border-radius: 4px;
    background: hsl(var(--primary) / 0.1);
    color: hsl(var(--primary));
    font-size: var(--font-size-micro);
    line-height: var(--line-height-micro);
    font-weight: 500;
    white-space: nowrap;
  }
</style>
