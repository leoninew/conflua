<template>
  <div class="connections-page">
    <div v-if="errorBanner" class="connections-alert" role="alert">
      <span class="connections-alert-message">{{ errorBanner.message }}</span>
      <div class="connections-alert-actions">
        <button
          v-if="errorBanner.canRetry"
          type="button"
          class="connections-alert-retry"
          :disabled="retrying"
          @click="retryFailedConnection"
        >
          {{ retrying ? t("remote.connectingInstance") : t("remote.retryAccess") }}
        </button>
        <button
          type="button"
          class="icon-button connections-alert-close"
          :aria-label="t('common.closeNotification')"
          :title="t('common.closeNotification')"
          @click="dismissErrorBanner"
        >
          <AppIcon name="close" />
        </button>
      </div>
    </div>
    <RemoteHostsSettingsCard standalone section-id="connections-devices" />
  </div>
</template>

<script setup lang="ts">
  import { computed, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";
  import { useRoute, useRouter } from "vue-router";

  import AppIcon from "@/components/AppIcon.vue";
  import {
    SUPPORTED_CONNECTION_ERRORS,
    formatConnectionErrorBannerText,
    probeGateConnectionRetry,
    resolveFailedGateDeviceLabel,
    resolveSupportedConnectionErrorCode,
  } from "@/domains/remote/connectionsError";
  import { resolveLanDeviceLabel } from "@/domains/remote/remoteDeviceLabel";
  import {
    buildAuthorizedTarget,
    syncCurrentEndpointToAndroid,
    verifyRemoteAccess,
  } from "@/domains/remote/remoteNavigation";
  import RemoteHostsSettingsCard from "@/domains/settings/RemoteHostsSettingsCard.vue";
  import {
    isValidInstanceId,
    markAuthorized,
    markUnpaired,
    notifyRemoteRevoked,
    useRemoteContext,
  } from "@/services/remoteContext";
  import { useToastsStore } from "@/stores/toasts";

  const { t } = useI18n();
  const route = useRoute();
  const router = useRouter();
  const remote = useRemoteContext();
  const toasts = useToastsStore();

  const retrying = ref(false);
  const dismissedSignature = ref<string | null>(null);

  const activeErrorCode = computed(() =>
    resolveSupportedConnectionErrorCode(route.query.error, remote.lastErrorCode.value),
  );

  const failedInstance = computed(() => {
    const raw =
      typeof route.query.failedInstance === "string" ? route.query.failedInstance.trim() : "";
    return raw || undefined;
  });

  const errorSignature = computed(() =>
    activeErrorCode.value ? `${activeErrorCode.value}|${failedInstance.value ?? ""}` : null,
  );

  watch(errorSignature, (next, prev) => {
    if (next !== prev) {
      dismissedSignature.value = null;
    }
  });

  const failedDeviceLabel = computed(() => {
    if (remote.accessMode.value === "lan") {
      return resolveLanDeviceLabel({
        lanLabel: remote.lanLabel.value,
        hostname: typeof window !== "undefined" ? window.location.hostname : "",
        instanceId: failedInstance.value ?? remote.instanceId.value,
        fallback: t("remoteAccess.lanTitle"),
      });
    }
    return resolveFailedGateDeviceLabel(failedInstance.value, remote.knownInstances.value);
  });

  const errorBanner = computed(() => {
    const code = activeErrorCode.value;
    if (!code || (errorSignature.value && dismissedSignature.value === errorSignature.value)) {
      return undefined;
    }
    const label =
      code !== "invalid_instance_routing" &&
      (failedInstance.value || remote.accessMode.value === "lan")
        ? failedDeviceLabel.value
        : undefined;
    const canRetry =
      code !== "invalid_instance_routing" &&
      (isValidInstanceId(failedInstance.value) || remote.accessMode.value === "lan");
    return {
      code,
      canRetry,
      message: formatConnectionErrorBannerText(t, code, label),
    };
  });

  async function dismissErrorBanner(): Promise<void> {
    dismissedSignature.value = errorSignature.value;
    remote.setErrorCode(undefined);
    if ("error" in route.query || "failedInstance" in route.query) {
      const nextQuery = { ...route.query };
      delete nextQuery.error;
      delete nextQuery.failedInstance;
      await router.replace({ name: "connections", query: nextQuery });
    }
  }

  function showRetryFailureToast(code: string, deviceLabel?: string): void {
    if (code === "instance_not_found" && deviceLabel) {
      toasts.error({
        key: "remote.instanceNotFoundNotice",
        params: { instanceId: deviceLabel },
      });
      return;
    }
    if (code === "instance_offline" && deviceLabel) {
      toasts.error({
        key: "remote.offlineNotice",
        params: { instanceId: deviceLabel },
      });
      return;
    }
    toasts.error({ key: `errors.${code}` });
  }

  async function updateBannerError(code: string, instanceId?: string): Promise<void> {
    remote.setErrorCode(code);
    dismissedSignature.value = null;
    await router.replace({
      name: "connections",
      query: {
        ...route.query,
        error: code,
        ...(instanceId ? { failedInstance: instanceId } : {}),
      },
    });
  }

  async function retryFailedConnection(): Promise<void> {
    if (retrying.value) {
      return;
    }
    retrying.value = true;
    try {
      if (remote.accessMode.value === "lan") {
        const lanId = failedInstance.value || remote.instanceId.value || "";
        const access = lanId ? await verifyRemoteAccess(lanId) : "unpaired";
        if (access === "authorized") {
          await router.push({ name: "room" });
          return;
        }
        if (access === "unpaired" || access === "revoked") {
          await router.push({ name: "remote-pair" });
          return;
        }
        const nextCode =
          access === "not_found"
            ? "instance_not_found"
            : remote.lastErrorCode.value &&
                SUPPORTED_CONNECTION_ERRORS.has(remote.lastErrorCode.value)
              ? remote.lastErrorCode.value
              : "instance_offline";
        await updateBannerError(nextCode, lanId || undefined);
        showRetryFailureToast(nextCode, failedDeviceLabel.value);
        return;
      }

      const id = failedInstance.value;
      if (!isValidInstanceId(id)) {
        return;
      }

      const probe = await probeGateConnectionRetry(id);
      if (probe.outcome === "failed") {
        await updateBannerError(probe.errorCode, id);
        showRetryFailureToast(probe.errorCode, failedDeviceLabel.value);
        return;
      }

      remote.enableRemoteMode(id);
      remote.selectInstance(id);
      const knownLabel = remote.knownInstances.value.find((item) => item.instanceId === id)?.label;
      if (probe.outcome === "authorized") {
        markAuthorized(id);
        syncCurrentEndpointToAndroid("authorized", {
          mode: "gate",
          instanceId: id,
          label: knownLabel,
        });
        await router.push(buildAuthorizedTarget(id));
        return;
      }
      if (probe.outcome === "revoked") {
        notifyRemoteRevoked("grant_revoked", { instanceId: id });
        syncCurrentEndpointToAndroid("revoked", {
          mode: "gate",
          instanceId: id,
          label: knownLabel,
        });
      } else {
        markUnpaired();
        syncCurrentEndpointToAndroid("unpaired", {
          mode: "gate",
          instanceId: id,
          label: knownLabel,
        });
      }
      await router.push({
        name: "remote-pair",
        query: { instance: id },
      });
    } finally {
      retrying.value = false;
    }
  }
</script>

<style scoped>
  .connections-page {
    width: min(100%, 640px);
    margin: 0 auto;
    padding: 16px 16px 48px;
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
  }
  .connections-alert {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    margin-bottom: 12px;
    padding: 10px 12px;
    border: 1px solid hsl(var(--destructive) / 0.35);
    border-radius: var(--radius-sm);
    background: hsl(var(--destructive) / 0.08);
    color: hsl(var(--destructive));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  .connections-alert-message {
    flex: 1 1 auto;
    min-width: 0;
  }
  .connections-alert-actions {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: 6px;
  }
  .connections-alert-retry {
    padding: 4px 10px;
    border: 1px solid hsl(var(--destructive) / 0.45);
    border-radius: var(--radius-sm);
    background: hsl(var(--background));
    color: hsl(var(--destructive));
    font: inherit;
    font-size: var(--font-size-caption);
    font-weight: 500;
    white-space: nowrap;
    cursor: pointer;
  }
  .connections-alert-retry:hover:not(:disabled) {
    background: hsl(var(--destructive) / 0.12);
  }
  .connections-alert-retry:disabled {
    opacity: 0.6;
    cursor: wait;
  }
  .connections-alert-close {
    width: 24px;
    height: 24px;
    color: hsl(var(--destructive));
  }
  .connections-alert-close :deep(svg) {
    width: 14px;
    height: 14px;
  }
  .connections-page > :deep(.settings-section:first-of-type) {
    border-top: 0;
  }
  .connections-page > :deep(.settings-section:first-of-type .settings-card-header) {
    padding-top: 4px;
  }
  @media (max-width: 720px) {
    .connections-page {
      padding: 16px max(14px, env(safe-area-inset-right)) calc(28px + env(safe-area-inset-bottom))
        max(14px, env(safe-area-inset-left));
    }
    .connections-alert {
      flex-wrap: wrap;
    }
  }
</style>
