<template>
  <AppTooltip v-if="visible && rail" :text="buttonTitle">
    <button
      type="button"
      class="icon-button room-panel-restore remote-rail-host-button"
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
    :aria-label="buttonAriaLabel"
    :title="buttonTitle"
    @click="handleAction"
  >
    <AppIcon name="monitor-cloud" class="remote-instance-icon" />
    <span class="remote-instance-id">{{ displayLabel }}</span>
    <span class="remote-instance-mode-tag">{{ modeTag }}</span>
    <span class="remote-instance-action">
      <span class="remote-instance-action-label">{{ actionLabel }}</span>
      <ArrowLeftRight v-if="canSwitchHost" :size="14" :stroke-width="1.8" aria-hidden="true" />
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
    canOpenAndroidServerSwitcher,
    getAndroidShellInfo,
    isAndroidShell,
    openAndroidHostManager,
  } from "@/services/capacitorShell";
  import { useRemoteContext } from "@/services/remoteContext";

  defineProps<{ rail?: boolean }>();
  const emit = defineEmits<{ select: [] }>();
  const { t } = useI18n();
  const router = useRouter();
  const remote = useRemoteContext();

  const shellInfo = computed(() => getAndroidShellInfo());
  const visible = computed(() => remote.accessMode.value !== "local" || isAndroidShell());
  const effectiveMode = computed<"lan" | "gate">(() => {
    if (remote.accessMode.value === "lan" || remote.accessMode.value === "gate") {
      return remote.accessMode.value;
    }
    return shellInfo.value?.activeHost?.mode ?? "gate";
  });
  const modeTag = computed(() => t(`remoteAccess.source.${effectiveMode.value}`));
  const displayLabel = computed(() => {
    if (effectiveMode.value === "lan") {
      return (
        remote.lanLabel.value ||
        shellInfo.value?.activeHost?.label ||
        (typeof window !== "undefined" ? window.location.hostname : "") ||
        t("remoteAccess.lanTitle")
      );
    }
    const knownLabel = remote.knownInstances.value.find(
      (entry) => entry.instanceId === remote.instanceId.value,
    )?.label;
    return (
      shellInfo.value?.activeHost?.label ||
      knownLabel ||
      remote.instanceId.value ||
      t("remote.selectInstance")
    );
  });
  const canSwitchHost = computed(
    () => canOpenAndroidServerSwitcher() || effectiveMode.value === "gate",
  );
  const actionLabel = computed(() =>
    canSwitchHost.value ? t("remote.switchAction") : t("peers.manageHostsShort"),
  );
  const buttonTitle = computed(() => `${displayLabel.value} (${modeTag.value})`);
  const buttonAriaLabel = computed(() =>
    canSwitchHost.value
      ? `${t("remote.currentInstance", { instanceId: displayLabel.value })} · ${t("peers.switcher")}`
      : `${t("remote.currentInstance", { instanceId: displayLabel.value })} · ${t("peers.manageHosts")}`,
  );

  function handleAction(): void {
    emit("select");
    if (canOpenAndroidServerSwitcher()) {
      openAndroidHostManager("switch");
      return;
    }
    if (effectiveMode.value === "gate") {
      openInstanceSwitcher();
      return;
    }
    void router.push({
      name: "preferences",
      hash: "#settings-remote-hosts",
      state: { settingsFromMenu: true },
    });
  }
</script>

<style scoped>
  .remote-rail-host-button {
    color: hsl(var(--primary));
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
