<template>
  <section class="remote-shell">
    <div class="remote-card">
      <header class="remote-card-header">
        <h1>{{ t("remote.pairingTitle") }}</h1>
        <p class="remote-subtitle">{{ t("remote.pairingSubtitle") }}</p>
      </header>

      <div class="remote-pair-body">
        <div class="remote-form">
          <label class="remote-field-label" for="remote-target-instance">
            {{ t("remote.targetInstance") }}
          </label>
          <AppInput
            id="remote-target-instance"
            :model-value="targetDeviceDisplay"
            :clear-label="t('remoteAccess.clear')"
            readonly
            aria-readonly="true"
            autocomplete="off"
            spellcheck="false"
            data-testid="pairing-target-device"
          />
        </div>

        <div
          v-if="phase === 'checking' || phase === 'claiming'"
          class="remote-status-box"
          role="status"
        >
          <AppSpinner />
          <span>{{
            phase === "claiming" ? t("remote.claimingAccess") : t("remote.checkingAccess")
          }}</span>
        </div>

        <template v-else-if="phase === 'pending' && ticket">
          <div class="remote-code-card">
            <div class="remote-code-label">{{ t("remote.confirmCodeLabel") }}</div>
            <div class="remote-code-value" data-testid="pairing-confirm-code">
              {{ ticket.confirmCode }}
            </div>
            <p class="remote-code-hint">{{ t("remote.confirmCodeHint") }}</p>
          </div>
          <div class="remote-status-box is-pending-row">
            <div class="remote-status-main" role="status">
              <AppSpinner />
              <span>{{ t("remote.waitingApproval") }}</span>
            </div>
            <AppButton variant="secondary" class="remote-cancel-button" @click="cancelPending">
              {{ t("remote.cancelPairing") }}
            </AppButton>
          </div>
        </template>

        <template v-else>
          <div v-if="noticeMessage" class="remote-notice" :data-tone="noticeTone" role="status">
            {{ noticeMessage }}
          </div>

          <div v-if="phase === 'offline' || phase === 'not_found'" class="remote-actions">
            <AppButton @click="refreshAccess(true)">
              {{ t("remote.retryAccess") }}
            </AppButton>
            <AppButton variant="secondary" @click="backToConnections">
              {{ t("clientSettings.backToConnections") }}
            </AppButton>
          </div>

          <form v-else class="remote-form" @submit.prevent="startPairing">
            <label class="remote-field-label" for="remote-device-label">
              {{ t("remote.deviceLabel") }}
            </label>
            <div class="remote-input-row">
              <AppInput
                id="remote-device-label"
                v-model="deviceLabel"
                :clear-label="t('remote.clearDeviceLabel')"
                :placeholder="t('remote.deviceLabelPlaceholder')"
                :disabled="submitting"
                maxlength="64"
                @update:model-value="deviceLabelTouched = true"
              />
              <AppButton
                type="submit"
                :loading="submitting"
                :loading-label="t('remote.requestingPairing')"
              >
                {{
                  phase === "rejected" || phase === "expired"
                    ? t("remote.requestAgain")
                    : t("remote.requestPairing")
                }}
              </AppButton>
            </div>
          </form>
        </template>
      </div>
    </div>
  </section>
</template>

<script setup lang="ts">
  import { computed, onActivated, onBeforeUnmount, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";
  import { useRoute, useRouter } from "vue-router";

  import AppButton from "@/components/AppButton.vue";
  import AppInput from "@/components/AppInput.vue";
  import AppSpinner from "@/components/AppSpinner.vue";
  import {
    buildAuthorizedTarget,
    clearSilentAuthFailureCache,
    syncCurrentEndpointToAndroid,
    verifyRemoteAccess,
  } from "@/domains/remote/remoteNavigation";
  import { ApiClientError, describeApiError } from "@/services/api";
  import { translateMessage } from "@/i18n";
  import { canOpenAndroidLocalHub, openAndroidConnections } from "@/services/capacitorShell";
  import {
    claimPairing,
    createPairing,
    defaultDeviceLabel,
    fetchPairingStatus,
    type PairingTicket,
  } from "@/services/pairingApi";
  import {
    isValidServerDeviceId,
    markAuthorized,
    useRemoteContext,
  } from "@/services/remoteContext";
  import { usePreferencesStore } from "@/stores/preferences";

  type PairingPhase =
    | "checking"
    | "ready"
    | "revoked"
    | "pending"
    | "claiming"
    | "rejected"
    | "expired"
    | "offline"
    | "not_found";

  const POLL_INTERVAL_MS = 2000;

  const { t } = useI18n();
  const route = useRoute();
  const router = useRouter();
  const remote = useRemoteContext();
  const preferences = usePreferencesStore();
  const isLan = computed(() => remote.accessMode.value === "lan");

  const currentServerDeviceId = computed(() => {
    if (isLan.value) {
      return remote.serverDeviceId.value;
    }
    const fromQuery = typeof route.query.device === "string" ? route.query.device : undefined;
    return isValidServerDeviceId(fromQuery) ? fromQuery : remote.serverDeviceId.value;
  });

  const targetDeviceDisplay = computed(
    () => (isLan.value && remote.lanLabel.value) || currentServerDeviceId.value || "-",
  );

  const phase = ref<PairingPhase>("checking");
  const ticket = ref<PairingTicket>();
  const deviceLabel = ref(defaultDeviceLabel());
  const deviceLabelTouched = ref(false);
  const submitting = ref(false);
  const errorNotice = ref<string>();

  function syncDefaultDeviceLabel(): void {
    if (!deviceLabelTouched.value) {
      deviceLabel.value = defaultDeviceLabel();
    }
  }

  let pollTimer: ReturnType<typeof setTimeout> | undefined;
  let activeController: AbortController | undefined;
  let lifecycleVersion = 0;

  const noticeTone = computed<"warning" | "error" | "info">(() => {
    if (errorNotice.value || phase.value === "rejected" || phase.value === "not_found") {
      return "error";
    }
    if (phase.value === "revoked" || phase.value === "offline" || phase.value === "expired") {
      return "warning";
    }
    return "info";
  });

  const noticeMessage = computed(() => {
    if (errorNotice.value) {
      return errorNotice.value;
    }
    const id = currentServerDeviceId.value ?? "";
    switch (phase.value) {
      case "revoked":
        return t("remote.revokedNotice");
      case "offline":
        return t("remote.offlineNotice", { serverDeviceId: id });
      case "rejected":
        return t("remote.rejectedNotice");
      case "expired":
        return t("remote.expiredNotice");
      case "not_found":
        return t("remote.instanceNotFoundNotice", { serverDeviceId: id });
      case "ready":
        return t("remote.unpairedNotice", { serverDeviceId: id });
      default:
        return undefined;
    }
  });

  function stopWork(): void {
    lifecycleVersion++;
    if (pollTimer !== undefined) {
      clearTimeout(pollTimer);
      pollTimer = undefined;
    }
    activeController?.abort();
    activeController = undefined;
  }

  function applyErrorNotice(caught: unknown, fallbackKey: string): void {
    if (caught instanceof ApiClientError && caught.kind === "http_error") {
      if (caught.code === "pairing_rate_limited") {
        const seconds = caught.retryAfter ? Number.parseInt(caught.retryAfter, 10) : Number.NaN;
        errorNotice.value =
          Number.isFinite(seconds) && seconds > 0
            ? t("remote.rateLimitedWithRetry", { seconds })
            : t("remote.rateLimitedNotice");
        return;
      }
      if (caught.code === "pairing_expired") {
        phase.value = "expired";
        errorNotice.value = undefined;
        return;
      }
      if (caught.code === "device_offline") {
        phase.value = "offline";
        errorNotice.value = undefined;
        return;
      }
      if (caught.code === "device_not_found") {
        phase.value = "not_found";
        errorNotice.value = undefined;
        return;
      }
    }
    errorNotice.value = translateMessage(describeApiError(caught, fallbackKey));
  }

  async function completeClaim(id: string, requestId: string, version: number): Promise<void> {
    phase.value = "claiming";
    errorNotice.value = undefined;
    const controller = new AbortController();
    activeController = controller;
    try {
      await claimPairing(id, requestId, controller.signal);
      if (version !== lifecycleVersion || controller.signal.aborted) {
        return;
      }
      clearSilentAuthFailureCache();
      markAuthorized(id);
      syncCurrentEndpointToAndroid("authorized", { serverDeviceId: id });
      await router.replace(buildAuthorizedTarget(id, route.query.redirect));
    } catch (caught) {
      if (version !== lifecycleVersion || controller.signal.aborted) {
        return;
      }
      ticket.value = undefined;
      phase.value = "ready";
      applyErrorNotice(caught, "errors.save");
    } finally {
      if (activeController === controller) {
        activeController = undefined;
      }
    }
  }

  function schedulePoll(id: string, requestId: string, version: number): void {
    if (pollTimer !== undefined) {
      clearTimeout(pollTimer);
    }
    pollTimer = setTimeout(() => {
      pollTimer = undefined;
      void pollOnce(id, requestId, version);
    }, POLL_INTERVAL_MS);
  }

  async function pollOnce(id: string, requestId: string, version: number): Promise<void> {
    if (version !== lifecycleVersion) {
      return;
    }
    const controller = new AbortController();
    activeController = controller;
    try {
      const status = await fetchPairingStatus(id, requestId, controller.signal);
      if (version !== lifecycleVersion || controller.signal.aborted) {
        return;
      }
      ticket.value = status;
      if (status.status === "approved") {
        await completeClaim(id, requestId, version);
        return;
      }
      if (
        status.status === "rejected" ||
        status.status === "expired" ||
        status.status === "offline"
      ) {
        phase.value = status.status;
        ticket.value = undefined;
        return;
      }
      schedulePoll(id, requestId, version);
    } catch (caught) {
      if (version !== lifecycleVersion || controller.signal.aborted) {
        return;
      }
      if (
        caught instanceof ApiClientError &&
        caught.kind === "http_error" &&
        (caught.code === "pairing_expired" ||
          caught.code === "device_offline" ||
          caught.code === "device_not_found")
      ) {
        ticket.value = undefined;
        applyErrorNotice(caught, "errors.save");
        return;
      }
      schedulePoll(id, requestId, version);
    } finally {
      if (activeController === controller) {
        activeController = undefined;
      }
    }
  }

  async function refreshAccess(force = false): Promise<void> {
    const id = currentServerDeviceId.value;
    if (!id) {
      await router.replace({ name: "connections" });
      return;
    }
    stopWork();
    const version = lifecycleVersion;
    ticket.value = undefined;
    errorNotice.value = undefined;
    if (!force) {
      if (remote.authState.value === "revoked") {
        phase.value = "revoked";
        return;
      }
      if (remote.lastErrorCode.value === "device_not_found") {
        phase.value = "not_found";
        return;
      }
      if (remote.authState.value === "offline") {
        phase.value = "offline";
        return;
      }
    }
    phase.value = "checking";
    const controller = new AbortController();
    activeController = controller;
    const access = await verifyRemoteAccess(id, controller.signal);
    if (version !== lifecycleVersion || controller.signal.aborted) {
      return;
    }
    if (activeController === controller) {
      activeController = undefined;
    }
    if (access === "authorized") {
      await router.replace(buildAuthorizedTarget(id, route.query.redirect));
      return;
    }
    if (access === "revoked") {
      phase.value = "revoked";
      return;
    }
    if (access === "not_found" || remote.lastErrorCode.value === "device_not_found") {
      phase.value = "not_found";
      return;
    }
    if (access === "offline" || access === "error") {
      phase.value = "offline";
      if (
        access === "error" &&
        remote.lastErrorCode.value &&
        remote.lastErrorCode.value !== "device_offline"
      ) {
        const key = `errors.${remote.lastErrorCode.value}`;
        const translated = t(key);
        if (translated !== key) {
          errorNotice.value = translated;
        }
      }
      return;
    }
    phase.value = "ready";
  }

  async function startPairing(): Promise<void> {
    const id = currentServerDeviceId.value;
    if (!id || submitting.value) {
      return;
    }
    stopWork();
    const version = lifecycleVersion;
    const controller = new AbortController();
    activeController = controller;
    submitting.value = true;
    errorNotice.value = undefined;
    try {
      const created = await createPairing(
        id,
        { deviceLabel: deviceLabel.value },
        controller.signal,
      );
      if (version !== lifecycleVersion || controller.signal.aborted) {
        return;
      }
      ticket.value = created;
      if (created.status === "approved") {
        await completeClaim(id, created.requestId, version);
        return;
      }
      if (
        created.status === "rejected" ||
        created.status === "expired" ||
        created.status === "offline"
      ) {
        phase.value = created.status;
        ticket.value = undefined;
        return;
      }
      phase.value = "pending";
      schedulePoll(id, created.requestId, version);
    } catch (caught) {
      if (version !== lifecycleVersion || controller.signal.aborted) {
        return;
      }
      applyErrorNotice(caught, "errors.save");
    } finally {
      if (activeController === controller) {
        activeController = undefined;
      }
      submitting.value = false;
    }
  }

  function cancelPending(): void {
    stopWork();
    ticket.value = undefined;
    errorNotice.value = undefined;
    phase.value = "ready";
  }

  function backToConnections(): void {
    stopWork();
    if (canOpenAndroidLocalHub() && openAndroidConnections()) {
      return;
    }
    void router.push({ name: "connections" });
  }

  watch(
    () => preferences.clientPreferencesRevision,
    () => {
      syncDefaultDeviceLabel();
    },
  );

  watch(
    currentServerDeviceId,
    () => {
      syncDefaultDeviceLabel();
      void refreshAccess();
    },
    { immediate: true },
  );

  onActivated(() => {
    syncDefaultDeviceLabel();
  });

  onBeforeUnmount(() => {
    stopWork();
  });
</script>

<style scoped>
  .remote-shell {
    display: flex;
    justify-content: center;
    padding: 24px 16px 40px;
  }
  .remote-card {
    display: grid;
    gap: 20px;
    width: min(100%, 480px);
    padding: 24px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius);
    background: hsl(var(--card));
  }
  .remote-card-header h1 {
    margin: 0;
    font-size: var(--font-size-title);
    line-height: var(--line-height-title);
    font-weight: 600;
  }
  .remote-subtitle {
    margin: 6px 0 0;
    color: hsl(var(--muted-foreground));
  }
  .remote-pair-body {
    display: flex;
    flex-direction: column;
    gap: 20px;
  }
  .remote-status-box {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 12px;
    border-radius: 6px;
    background: hsl(var(--muted) / 0.6);
  }
  .remote-status-box.is-pending-row {
    justify-content: space-between;
    gap: 12px;
    padding: 10px 12px;
  }
  .remote-status-main {
    display: flex;
    align-items: center;
    gap: 10px;
    flex: 1 1 auto;
    min-width: 0;
  }
  .remote-cancel-button {
    flex: none;
    white-space: nowrap;
  }
  .remote-code-card {
    display: grid;
    gap: 8px;
    padding: 16px;
    border: 1px solid hsl(var(--primary) / 0.35);
    border-radius: 8px;
    background: var(--selection-background);
    text-align: center;
  }
  .remote-code-label {
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    color: hsl(var(--muted-foreground));
  }
  .remote-code-value {
    font-size: var(--font-size-code);
    line-height: 1.2;
    font-weight: 700;
    letter-spacing: 0.22em;
    font-variant-numeric: tabular-nums;
  }
  .remote-code-hint {
    margin: 0;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    color: hsl(var(--muted-foreground));
  }
  .remote-notice {
    padding: 10px 12px;
    border: 1px solid hsl(var(--border));
    border-radius: 6px;
    background: hsl(var(--muted) / 0.5);
  }
  .remote-notice[data-tone="warning"] {
    border-color: hsl(var(--warning) / 0.35);
    background: hsl(var(--warning) / 0.1);
    color: hsl(var(--warning));
  }
  .remote-notice[data-tone="error"] {
    border-color: hsl(var(--destructive) / 0.35);
    background: hsl(var(--destructive) / 0.08);
    color: hsl(var(--destructive));
  }
  .remote-form {
    display: grid;
    gap: 8px;
  }
  .remote-field-label {
    font-weight: 500;
  }
  .remote-input-row {
    display: flex;
    gap: 8px;
    align-items: stretch;
  }
  .remote-input-row > :first-child {
    flex: 1 1 auto;
    min-width: 0;
  }
  .remote-input-row > :last-child {
    flex-shrink: 0;
    white-space: nowrap;
  }
  .remote-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
  }
  @media (max-width: 520px) {
    .remote-input-row {
      flex-direction: column;
    }
  }
  @media (max-width: 480px) {
    .remote-card {
      padding: 18px 16px;
    }
  }
</style>
