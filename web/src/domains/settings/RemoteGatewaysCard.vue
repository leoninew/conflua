<template>
  <SettingsCard :title="t('gateways.title')" :section-id="sectionId">
    <template #actions>
      <div
        v-if="(isPcLocal && bridge.snapshot.value) || androidInline"
        class="remote-header-actions"
      >
        <button type="button" class="remote-text-link" :disabled="busy" @click="openAddDialog">
          <AppIcon name="plus" />
          <span>{{ t("gateways.add") }}</span>
        </button>
        <button
          type="button"
          class="remote-text-link"
          :disabled="busy || !activeAccessUrl"
          @click="copyAccessUrl(activeAccessUrl)"
        >
          {{
            t(
              copiedUrl && copiedUrl === activeAccessUrl
                ? "remoteAccess.copied"
                : "remoteAccess.copy",
            )
          }}
        </button>
      </div>
    </template>

    <div v-if="isPcLocal" class="remote-section">
      <AppLoading v-if="!bridge.snapshot.value">{{ t("common.loading") }}</AppLoading>
      <template v-else>
        <section id="settings-remote-gate" class="remote-subblock" tabindex="-1">
          <p v-if="!pcGateways.length" class="remote-empty-text">{{ t("gateways.empty") }}</p>
          <ul v-else class="entity-card-list" :aria-label="t('gateways.title')">
            <li
              v-for="gw in pcGateways"
              :key="gw.id"
              class="entity-card"
              :class="{ 'is-active': isPcGatewayActive(gw) }"
            >
              <button
                type="button"
                class="entity-card-select"
                :class="{ 'is-static': isPcGatewayActive(gw) }"
                :disabled="busy"
                :title="gw.url"
                :aria-current="isPcGatewayActive(gw) ? 'true' : undefined"
                @click="!isPcGatewayActive(gw) && selectPcGateway(gw)"
              >
                <AppIcon name="globe" class="entity-card-icon" />
                <span class="entity-card-meta">
                  <span class="entity-card-name-row">
                    <span class="entity-card-name" :title="gw.label">{{ gw.label }}</span>
                    <span
                      v-if="isPcGatewayActive(gw)"
                      class="status-badge"
                      :data-tone="accessStatusTone(bridge.snapshot.value.connectionStatus)"
                    >
                      {{ t(`remoteAccess.status.${bridge.snapshot.value.connectionStatus}`) }}
                    </span>
                  </span>
                </span>
              </button>
              <div class="entity-card-actions">
                <DropdownMenuRoot :modal="false">
                  <DropdownMenuTrigger as-child>
                    <button
                      type="button"
                      class="icon-button entity-card-more"
                      :disabled="busy"
                      :aria-label="t('gateways.manage', { name: gw.label })"
                      :title="t('gateways.manage', { name: gw.label })"
                      @click.stop
                    >
                      <AppIcon name="more" />
                    </button>
                  </DropdownMenuTrigger>
                  <DropdownMenuPortal>
                    <DropdownMenuContent
                      class="room-switcher-menu"
                      :aria-label="t('gateways.manage', { name: gw.label })"
                      side="bottom"
                      align="end"
                      :side-offset="4"
                      :collision-padding="12"
                    >
                      <DropdownMenuItem
                        v-if="isPcGatewayActive(gw)"
                        class="room-menu-action"
                        :disabled="busy"
                        @select="selectPcGateway(gw)"
                      >
                        <AppIcon name="refresh" />{{ t("gateways.refresh") }}
                      </DropdownMenuItem>
                      <DropdownMenuItem
                        v-if="isPcGatewayActive(gw)"
                        class="room-menu-action"
                        :disabled="busy"
                        @select="disablePcGateway"
                      >
                        <AppIcon name="close" />{{ t("gateways.disable") }}
                      </DropdownMenuItem>
                      <DropdownMenuItem
                        class="room-menu-action"
                        :disabled="busy"
                        @select="startRename({ id: gw.id, label: gw.label, source: 'pc' })"
                      >
                        <AppIcon name="edit" />{{ t("peers.renameShort") }}
                      </DropdownMenuItem>
                      <DropdownMenuItem
                        class="room-menu-action room-menu-danger"
                        :disabled="busy || isPcGatewayActive(gw)"
                        @select="startDelete({ id: gw.id, label: gw.label, source: 'pc' })"
                      >
                        <AppIcon name="trash" />{{ t("common.delete") }}
                      </DropdownMenuItem>
                    </DropdownMenuContent>
                  </DropdownMenuPortal>
                </DropdownMenuRoot>
              </div>
            </li>
          </ul>
          <p v-if="bridge.snapshot.value.lastError" class="field-error" role="alert">
            {{ bridge.snapshot.value.lastError }}
          </p>
        </section>
      </template>
    </div>

    <div
      v-else-if="androidInline"
      id="settings-remote-gate-origin"
      class="remote-section"
      tabindex="-1"
    >
      <p v-if="!androidGateways.length" class="remote-empty-text">{{ t("gateways.empty") }}</p>
      <ul v-else class="entity-card-list" :aria-label="t('gateways.title')">
        <li
          v-for="gw in androidGateways"
          :key="gw.id"
          class="entity-card"
          :class="{ 'is-active': isAndroidGatewayActive(gw) }"
        >
          <button
            type="button"
            class="entity-card-select"
            :class="{ 'is-static': isAndroidGatewayActive(gw) }"
            :disabled="busy || Boolean(pendingSwitch)"
            :title="gw.origin"
            :aria-current="isAndroidGatewayActive(gw) ? 'true' : undefined"
            @click="handleAndroidGatewayRowClick(gw)"
          >
            <AppIcon
              :name="gw.origin.startsWith('http://') ? 'monitor-cloud' : 'globe'"
              class="entity-card-icon"
            />
            <span class="entity-card-meta">
              <span class="entity-card-name-row">
                <span class="entity-card-name" :title="gw.label">{{ gw.label }}</span>
              </span>
            </span>
          </button>
          <div class="entity-card-actions">
            <span
              v-if="pendingSwitch?.gatewayId === gw.id"
              class="gateway-switching-indicator"
              role="status"
            >
              <AppSpinner class="gateway-switching-spinner" />
              <span>{{ t("gateways.switching") }}</span>
            </span>
            <DropdownMenuRoot :modal="false">
              <DropdownMenuTrigger as-child>
                <button
                  type="button"
                  class="icon-button entity-card-more"
                  :disabled="busy || Boolean(pendingSwitch)"
                  :aria-label="t('gateways.manage', { name: gw.label })"
                  :title="t('gateways.manage', { name: gw.label })"
                  @click.stop
                >
                  <AppIcon name="more" />
                </button>
              </DropdownMenuTrigger>
              <DropdownMenuPortal>
                <DropdownMenuContent
                  class="room-switcher-menu"
                  :aria-label="t('gateways.manage', { name: gw.label })"
                  side="bottom"
                  align="end"
                  :side-offset="4"
                  :collision-padding="12"
                >
                  <DropdownMenuItem
                    v-if="isAndroidGatewayActive(gw)"
                    class="room-menu-action"
                    :disabled="busy || Boolean(pendingSwitch)"
                    @select="refreshAndroidGateway"
                  >
                    <AppIcon name="refresh" />{{ t("gateways.refresh") }}
                  </DropdownMenuItem>
                  <DropdownMenuItem
                    class="room-menu-action"
                    :disabled="busy || Boolean(pendingSwitch)"
                    @select="startRename({ id: gw.id, label: gw.label, source: 'android' })"
                  >
                    <AppIcon name="edit" />{{ t("peers.renameShort") }}
                  </DropdownMenuItem>
                  <DropdownMenuItem
                    class="room-menu-action room-menu-danger"
                    :disabled="busy || Boolean(pendingSwitch) || isAndroidGatewayActive(gw)"
                    @select="startDelete({ id: gw.id, label: gw.label, source: 'android' })"
                  >
                    <AppIcon name="trash" />{{ t("common.delete") }}
                  </DropdownMenuItem>
                </DropdownMenuContent>
              </DropdownMenuPortal>
            </DropdownMenuRoot>
          </div>
        </li>
      </ul>
    </div>

    <div v-else id="settings-remote-gate-origin" class="remote-section" tabindex="-1">
      <form class="gate-origin-form" novalidate @submit.prevent="navigateH5Gateway">
        <div class="gate-origin-input-row">
          <AppInput
            id="client-gate-origin-input"
            v-model="h5GatewayInput"
            :placeholder="defaultGatewayPlaceholder"
            :disabled="h5Switching"
            :clear-label="t('remoteAccess.clear')"
            :invalid="Boolean(h5GatewayError)"
            autocomplete="off"
            autocapitalize="off"
            spellcheck="false"
            @input="h5GatewayError = null"
          />
          <AppButton
            type="submit"
            variant="secondary"
            :disabled="!h5GatewayInput.trim() || h5Switching"
            :loading="h5Switching"
            :loading-label="t('gateways.switching')"
          >
            {{ t("gateways.openOrigin") }}
          </AppButton>
        </div>
        <p v-if="h5GatewayError" class="field-error" role="alert">{{ h5GatewayError }}</p>
      </form>
    </div>

    <p v-if="(isPcLocal && bridge.error.value) || actionError" class="field-error" role="alert">
      {{ actionError || bridge.error.value }}
    </p>
  </SettingsCard>

  <AppDialog :open="addOpen" :title="t('gateways.add')" :busy="addBusy" @close="closeAddDialog">
    <form class="setup-form" novalidate @submit.prevent="submitAdd">
      <div class="setup-field">
        <label for="add-gateway-url">{{ t("gateways.urlLabel") }}</label>
        <AppInput
          id="add-gateway-url"
          v-model="addUrlDraft"
          :placeholder="
            androidInline ? t('gateways.androidUrlPlaceholder') : t('gateways.pcUrlPlaceholder')
          "
          :disabled="addBusy"
          :invalid="Boolean(addError)"
          :clear-label="t('remoteAccess.clear')"
          autocomplete="off"
          autocapitalize="off"
          spellcheck="false"
          @input="addError = null"
        />
      </div>
      <div class="setup-field">
        <label for="add-gateway-label">{{ t("gateways.optionalName") }}</label>
        <AppInput
          id="add-gateway-label"
          v-model="addLabelDraft"
          :disabled="addBusy"
          :clear-label="t('remoteAccess.clear')"
          autocomplete="off"
        />
      </div>
      <p v-if="addError" class="field-error" role="alert">{{ addError }}</p>
      <footer class="dialog-actions">
        <AppButton variant="secondary" :disabled="addBusy" @click="closeAddDialog">
          {{ t("common.cancel") }}
        </AppButton>
        <AppButton
          type="submit"
          variant="primary"
          :loading="addBusy"
          :loading-label="t('settings.saving')"
        >
          {{ t("peers.save") }}
        </AppButton>
      </footer>
    </form>
  </AppDialog>

  <AppDialog
    :open="Boolean(renamingTarget)"
    :title="renamingTarget ? t('gateways.renameTitle', { name: renamingTarget.label }) : ''"
    :busy="renameBusy"
    @close="closeRename"
  >
    <form class="setup-form" novalidate @submit.prevent="commitRename">
      <div class="setup-field">
        <label for="rename-gateway-input">{{ t("gateways.name") }}</label>
        <AppInput
          id="rename-gateway-input"
          v-model="renameDraft"
          :disabled="renameBusy"
          :invalid="Boolean(renameError)"
          :clear-label="t('remoteAccess.clear')"
          autocomplete="off"
          @input="renameError = null"
        />
        <p v-if="renameError" class="field-error" role="alert">{{ renameError }}</p>
      </div>
      <footer class="dialog-actions">
        <AppButton variant="secondary" :disabled="renameBusy" @click="closeRename">
          {{ t("common.cancel") }}
        </AppButton>
        <AppButton
          type="submit"
          variant="primary"
          :loading="renameBusy"
          :loading-label="t('settings.saving')"
        >
          {{ t("peers.save") }}
        </AppButton>
      </footer>
    </form>
  </AppDialog>

  <AppDialog
    :open="Boolean(deletingTarget)"
    :title="deletingTarget ? t('gateways.deleteTitle', { name: deletingTarget.label }) : ''"
    :busy="deleteBusy"
    @close="closeDelete"
  >
    <div class="setup-form">
      <p>{{ deletingTarget ? t("gateways.deleteConfirm", { name: deletingTarget.label }) : "" }}</p>
      <p v-if="deleteError" class="field-error" role="alert">{{ deleteError }}</p>
      <footer class="dialog-actions">
        <AppButton variant="secondary" :disabled="deleteBusy" @click="closeDelete">
          {{ t("common.cancel") }}
        </AppButton>
        <AppButton
          variant="warning"
          :loading="deleteBusy"
          :loading-label="t('forms.deleting')"
          @click="confirmDelete"
        >
          {{ t("common.delete") }}
        </AppButton>
      </footer>
    </div>
  </AppDialog>
</template>

<script setup lang="ts">
  import {
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuPortal,
    DropdownMenuRoot,
    DropdownMenuTrigger,
  } from "reka-ui";
  import { computed, onBeforeUnmount, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";

  import AppButton from "@/components/AppButton.vue";
  import AppDialog from "@/components/AppDialog.vue";
  import AppIcon from "@/components/AppIcon.vue";
  import AppInput from "@/components/AppInput.vue";
  import AppLoading from "@/components/AppLoading.vue";
  import AppSpinner from "@/components/AppSpinner.vue";
  import { accessStatusTone } from "@/domains/settings/accessStatusTone";
  import {
    gatewayPreflightErrorKey,
    probeGatewayReachability,
  } from "@/domains/settings/gatewayPreflight";
  import {
    normalizeAndroidGatewayOrigin,
    normalizeHttpsGateOrigin,
    normalizePcGatewayUrl,
    shouldStayOnConnectionsAfterGatewaySwitch,
  } from "@/domains/settings/remoteHostValidation";
  import SettingsCard from "@/domains/settings/SettingsCard.vue";
  import {
    mapAndroidGatewayErrorKey,
    useAndroidGatewaySwitch,
  } from "@/domains/settings/useAndroidGatewaySwitch";
  import {
    addAndroidGateway,
    canManageAndroidGatewaysInline,
    getAndroidShellInfo,
    reloadAndroidGateway,
    removeAndroidGateway,
    renameAndroidGateway,
    selectAndroidGateway,
    type AndroidShellGatewayItem,
    type AndroidShellInfo,
  } from "@/services/capacitorShell";
  import { useRemoteAccessBridge, type RemoteGatewayItem } from "@/services/remoteAccessBridge";
  import { useRemoteContext } from "@/services/remoteContext";
  import { useToastsStore } from "@/stores/toasts";
  import { copyText } from "@/utils/clipboard";

  interface GatewayTargetRef {
    id: string;
    label: string;
    source: "pc" | "android";
  }

  const DEFAULT_GATEWAY_URL = "https://conflua.preflite.cn";

  const props = withDefaults(
    defineProps<{
      sectionId?: string;
      stayOnConnectionsOnSwitch?: boolean;
    }>(),
    {
      sectionId: "settings-remote-gateways",
      stayOnConnectionsOnSwitch: false,
    },
  );
  const { t } = useI18n();
  const bridge = useRemoteAccessBridge();
  const remote = useRemoteContext();
  const toasts = useToastsStore();

  const isPcLocal = computed(() => bridge.available.value);
  const androidInline = computed(() => !isPcLocal.value && canManageAndroidGatewaysInline());
  const shellInfo = ref<AndroidShellInfo | null>(getAndroidShellInfo());

  const busy = ref(false);
  const actionError = ref("");

  const pcGateways = computed<readonly RemoteGatewayItem[]>(
    () => bridge.snapshot.value?.gateways ?? [],
  );
  const androidGateways = computed<AndroidShellGatewayItem[]>(() => {
    const info = shellInfo.value;
    if (!info) {
      return [];
    }
    if (info.gateways) {
      return info.gateways;
    }
    return info.activeGateway ? [info.activeGateway] : [];
  });

  const defaultGatewayPlaceholder = computed(
    () => shellInfo.value?.defaultGatewayOrigin || DEFAULT_GATEWAY_URL,
  );

  const h5GatewayInput = ref("");
  const h5GatewayError = ref<string | null>(null);
  const h5Switching = ref(false);

  const addOpen = ref(false);
  const addUrlDraft = ref("");
  const addLabelDraft = ref("");
  const addBusy = ref(false);
  const addError = ref<string | null>(null);

  const renamingTarget = ref<GatewayTargetRef | null>(null);
  const renameDraft = ref("");
  const renameBusy = ref(false);
  const renameError = ref<string | null>(null);

  const deletingTarget = ref<GatewayTargetRef | null>(null);
  const deleteBusy = ref(false);
  const deleteError = ref<string | null>(null);

  function applyShellInfo(next?: AndroidShellInfo | null): void {
    shellInfo.value = next ?? getAndroidShellInfo();
  }

  const androidSwitch = useAndroidGatewaySwitch<"select" | "add">({
    onSuccess(current, detail) {
      if (detail.shellInfo) {
        applyShellInfo(detail.shellInfo);
      }
      if (current.meta === "add") {
        addBusy.value = false;
        addOpen.value = false;
        toasts.success({ key: "gateways.added" });
      }
    },
    onError(current, errorKey, detail) {
      if (detail.shellInfo) {
        applyShellInfo(detail.shellInfo);
      }
      const message = detail.message || t(errorKey);
      if (current.meta === "add") {
        addBusy.value = false;
        addError.value = message;
      } else {
        actionError.value = message;
      }
      toasts.error({ key: errorKey });
    },
    onTimeout(current, errorKey) {
      const message = t(errorKey);
      if (current.meta === "add") {
        addBusy.value = false;
        addError.value = message;
      } else {
        actionError.value = message;
      }
      toasts.error({ key: errorKey });
    },
  });
  const pendingSwitch = androidSwitch.pending;

  watch(
    () => remote.accessMode.value,
    (mode) => {
      if (mode === "gate" && typeof window !== "undefined") {
        h5GatewayInput.value = window.location.origin;
      } else {
        h5GatewayInput.value = "";
      }
    },
    { immediate: true },
  );

  function isPcGatewayActive(gw: RemoteGatewayItem): boolean {
    const config = bridge.snapshot.value?.config;
    return Boolean(config?.enabled && config.gateUrl === gw.url);
  }

  function isAndroidGatewayActive(gw: AndroidShellGatewayItem): boolean {
    return shellInfo.value?.activeGateway?.id === gw.id;
  }

  function buildGateAccessUrl(baseUrl: string, instanceId: string): string {
    return `${baseUrl.replace(/\/+$/, "")}/remote/pair?instance=${encodeURIComponent(instanceId)}`;
  }

  function pcGatewayAccessUrl(gw: RemoteGatewayItem): string | null {
    const config = bridge.snapshot.value?.config;
    if (!config) {
      return null;
    }
    const base = gw.url.replace(/\/+$/, "");
    if (config.gateUrl.replace(/\/+$/, "") === base && config.pairingUrl) {
      return config.pairingUrl;
    }
    return config.instanceId ? buildGateAccessUrl(base, config.instanceId) : null;
  }

  function androidGatewayAccessUrl(gw: AndroidShellGatewayItem): string | null {
    if (!isAndroidGatewayActive(gw)) {
      return null;
    }
    const base = gw.origin.replace(/\/+$/, "");
    if (remote.accessMode.value === "gate" && remote.instanceId.value) {
      return buildGateAccessUrl(base, remote.instanceId.value);
    }
    if (remote.accessMode.value === "lan") {
      return base;
    }
    return null;
  }

  const activeAccessUrl = computed<string | null>(() => {
    if (isPcLocal.value) {
      const active = pcGateways.value.find((gw) => isPcGatewayActive(gw));
      return active ? pcGatewayAccessUrl(active) : null;
    }
    if (androidInline.value) {
      const active = androidGateways.value.find((gw) => isAndroidGatewayActive(gw));
      return active ? androidGatewayAccessUrl(active) : null;
    }
    return null;
  });

  const copiedUrl = ref("");
  let copiedTimer: ReturnType<typeof setTimeout> | undefined;

  onBeforeUnmount(() => {
    if (copiedTimer) {
      clearTimeout(copiedTimer);
    }
  });

  async function copyAccessUrl(url: string | null): Promise<void> {
    if (!url) {
      return;
    }
    try {
      await copyText(url);
      copiedUrl.value = url;
      if (copiedTimer) {
        clearTimeout(copiedTimer);
      }
      copiedTimer = setTimeout(() => {
        copiedUrl.value = "";
      }, 1500);
      toasts.success({ key: "remoteAccess.copied" });
    } catch {
      toasts.error({ key: "remoteAccess.copyFailed" });
    }
  }

  function mapAndroidError(code: string | undefined): string {
    return t(mapAndroidGatewayErrorKey(code));
  }

  async function run(action: () => Promise<void>): Promise<void> {
    if (busy.value) {
      return;
    }
    busy.value = true;
    actionError.value = "";
    try {
      await action();
    } catch (caught) {
      actionError.value = caught instanceof Error ? caught.message : String(caught);
    } finally {
      busy.value = false;
    }
  }

  function selectPcGateway(gw: RemoteGatewayItem): void {
    void run(() => bridge.selectGateway(gw.id));
  }

  function disablePcGateway(): void {
    void run(() => bridge.setEnabled(false));
  }

  function refreshAndroidGateway(): void {
    if (busy.value || pendingSwitch.value) {
      return;
    }
    reloadAndroidGateway();
  }

  function handleAndroidGatewayRowClick(gw: AndroidShellGatewayItem): void {
    if (isAndroidGatewayActive(gw) || busy.value || pendingSwitch.value) {
      return;
    }
    selectAndroidGatewayItem(gw);
  }

  function selectAndroidGatewayItem(gw: AndroidShellGatewayItem): void {
    if (pendingSwitch.value) {
      return;
    }
    actionError.value = "";
    const result = selectAndroidGateway(gw.id, {
      stayOnConnections: shouldStayOnConnectionsAfterGatewaySwitch(
        gw.origin,
        props.stayOnConnectionsOnSwitch,
      ),
    });
    if (!result.ok) {
      actionError.value = result.message || mapAndroidError(result.error);
      return;
    }
    applyShellInfo(result.shellInfo);
    if (result.pending) {
      androidSwitch.start({
        requestId: result.requestId,
        gatewayId: gw.id,
        meta: "select",
      });
    }
  }

  async function navigateH5Gateway(): Promise<void> {
    if (h5Switching.value) {
      return;
    }
    h5GatewayError.value = null;
    const normalized = normalizeHttpsGateOrigin(h5GatewayInput.value);
    if (!normalized) {
      h5GatewayError.value = t("gateways.invalidHttpsOrigin");
      return;
    }
    if (typeof window === "undefined") {
      return;
    }
    if (normalized === window.location.origin) {
      toasts.success({ key: "gateways.saved" });
      return;
    }
    h5Switching.value = true;
    try {
      const probe = await probeGatewayReachability(normalized);
      if (!probe.ok) {
        h5GatewayError.value = t(gatewayPreflightErrorKey(probe.reason));
        return;
      }
      const targetUrl = props.stayOnConnectionsOnSwitch ? `${normalized}/connections` : normalized;
      window.location.assign(targetUrl);
    } finally {
      h5Switching.value = false;
    }
  }

  function openAddDialog(): void {
    addUrlDraft.value = "";
    addLabelDraft.value = "";
    addError.value = null;
    addOpen.value = true;
  }

  function closeAddDialog(): void {
    if (addBusy.value) {
      return;
    }
    addOpen.value = false;
    addError.value = null;
  }

  async function submitAdd(): Promise<void> {
    if (addBusy.value) {
      return;
    }
    addError.value = null;
    const label = addLabelDraft.value.trim();

    if (isPcLocal.value) {
      const normalized = normalizePcGatewayUrl(addUrlDraft.value);
      if (!normalized) {
        addError.value = t("remoteAccess.invalidUrl");
        return;
      }
      addBusy.value = true;
      try {
        const probe = await probeGatewayReachability(normalized);
        if (!probe.ok) {
          addError.value = t(gatewayPreflightErrorKey(probe.reason));
          return;
        }
        await bridge.addGateway({
          url: normalized,
          ...(label ? { label } : {}),
          activate: false,
        });
        addOpen.value = false;
        toasts.success({ key: "gateways.added" });
      } catch (caught) {
        addError.value = caught instanceof Error ? caught.message : String(caught);
      } finally {
        addBusy.value = false;
      }
      return;
    }

    if (androidInline.value) {
      const validated = normalizeAndroidGatewayOrigin(addUrlDraft.value);
      if (!validated.ok) {
        addError.value =
          validated.reason === "instance_not_allowed"
            ? t("gateways.instanceNotAllowed")
            : t("gateways.invalidAndroidOrigin");
        return;
      }
      addBusy.value = true;
      let keepBusyForProbe = false;
      try {
        const result = addAndroidGateway(validated.origin, label, false);
        if (!result.ok) {
          addError.value = result.message || mapAndroidError(result.error);
          return;
        }
        applyShellInfo(result.shellInfo);
        if (result.pending) {
          keepBusyForProbe = true;
          androidSwitch.start({
            requestId: result.requestId,
            gatewayId: result.gateway?.id,
            meta: "add",
          });
          return;
        }
        addOpen.value = false;
        toasts.success({ key: "gateways.added" });
      } finally {
        if (!keepBusyForProbe) {
          addBusy.value = false;
        }
      }
    }
  }

  function startRename(target: GatewayTargetRef): void {
    renamingTarget.value = target;
    renameDraft.value = target.label;
    renameError.value = null;
  }

  function closeRename(): void {
    if (renameBusy.value) {
      return;
    }
    renamingTarget.value = null;
    renameError.value = null;
  }

  async function commitRename(): Promise<void> {
    const target = renamingTarget.value;
    if (!target || renameBusy.value) {
      return;
    }
    const nextLabel = renameDraft.value.trim();
    if (!nextLabel) {
      renameError.value = t("gateways.requiredName");
      return;
    }
    if (nextLabel === target.label) {
      closeRename();
      return;
    }
    renameBusy.value = true;
    renameError.value = null;
    try {
      if (target.source === "pc") {
        await bridge.updateGateway(target.id, { label: nextLabel });
      } else {
        const result = renameAndroidGateway(target.id, nextLabel);
        if (!result.ok) {
          renameError.value = mapAndroidError(result.error);
          return;
        }
        applyShellInfo(result.shellInfo);
      }
      renamingTarget.value = null;
      toasts.success({ key: "gateways.renamed" });
    } catch (caught) {
      renameError.value = caught instanceof Error ? caught.message : String(caught);
    } finally {
      renameBusy.value = false;
    }
  }

  function startDelete(target: GatewayTargetRef): void {
    deletingTarget.value = target;
    deleteError.value = null;
  }

  function closeDelete(): void {
    if (deleteBusy.value) {
      return;
    }
    deletingTarget.value = null;
    deleteError.value = null;
  }

  async function confirmDelete(): Promise<void> {
    const target = deletingTarget.value;
    if (!target || deleteBusy.value) {
      return;
    }
    deleteBusy.value = true;
    deleteError.value = null;
    try {
      if (target.source === "pc") {
        await bridge.deleteGateway(target.id);
      } else {
        const result = removeAndroidGateway(target.id);
        if (!result.ok) {
          deleteError.value = mapAndroidError(result.error);
          return;
        }
        applyShellInfo(result.shellInfo);
      }
      deletingTarget.value = null;
      toasts.success({ key: "gateways.deleted" });
    } catch (caught) {
      deleteError.value = caught instanceof Error ? caught.message : String(caught);
    } finally {
      deleteBusy.value = false;
    }
  }
</script>

<style scoped>
  .remote-section {
    display: grid;
    gap: 12px;
  }
  .remote-empty-text {
    margin: 0;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  .remote-subblock {
    display: grid;
    gap: 10px;
    scroll-margin-block-start: 16px;
    outline: none;
  }
  .gateway-switching-indicator {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    white-space: nowrap;
  }
  .gateway-switching-spinner {
    width: 13px;
    height: 13px;
  }
  .gate-origin-form {
    display: grid;
    gap: 6px;
    max-width: 36rem;
  }
  .gate-origin-input-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }
  .gate-origin-input-row > :first-child {
    flex: 1 1 240px;
    min-width: 0;
  }
  .remote-section .field-error {
    margin: 0;
  }
  .remote-header-actions {
    display: inline-flex;
    align-items: center;
    gap: 16px;
  }
  .remote-text-link {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 6px;
    margin-inline: -6px;
    border: 0;
    border-radius: var(--radius-xs);
    background: transparent;
    color: hsl(var(--primary));
    font: inherit;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 400;
    text-decoration: none;
    white-space: nowrap;
    cursor: pointer;
  }
  .remote-text-link :deep(svg) {
    width: 14px;
    height: 14px;
    flex: none;
  }
  .remote-text-link:hover:not(:disabled) {
    background: hsl(var(--primary) / 0.1);
  }
  .remote-text-link:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: 1px;
  }
  .remote-text-link:disabled {
    opacity: 0.4;
    cursor: not-allowed;
  }
  @media (hover: none), (pointer: coarse) {
    .remote-text-link {
      min-height: 38px;
      padding: 6px 8px;
      margin-inline: -8px;
    }
  }
</style>
