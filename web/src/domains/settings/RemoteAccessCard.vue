<template>
  <div class="remote-access" tabindex="-1">
    <SettingsCard :title="t('gateways.title')" :section-id="sectionId">
      <template #titleSuffix>
        <span v-if="gatewayCount > 0" class="gateways-count-badge">
          {{ t("gateways.count", { count: gatewayCount }) }}
        </span>
      </template>
      <template #actions>
        <AppButton
          v-if="(isPcLocal && bridge.snapshot.value) || androidInline"
          variant="primary"
          :disabled="busy"
          @click="openAddDialog"
        >
          <template #icon><AppIcon name="plus" /></template>
          {{ t("gateways.add") }}
        </AppButton>
        <AppButton
          v-else-if="androidLegacy"
          variant="secondary"
          @click="openAndroidGatewayManager('list')"
        >
          {{ t("gateways.openNativeManager") }}
        </AppButton>
      </template>

      <div v-if="isPcLocal" class="remote-section remote-inbound-stack">
        <AppLoading v-if="!bridge.snapshot.value">{{ t("common.loading") }}</AppLoading>
        <template v-else>
          <section id="settings-remote-gate" class="remote-subblock" tabindex="-1">
            <p class="remote-section-desc">{{ t("gateways.pcDescription") }}</p>
            <p v-if="!pcGateways.length" class="remote-empty-text">{{ t("gateways.empty") }}</p>
            <table v-else class="gateways-table" :aria-label="t('gateways.title')">
              <thead>
                <tr>
                  <th scope="col">{{ t("gateways.name") }}</th>
                  <th scope="col">{{ t("gateways.addressColumn") }}</th>
                  <th scope="col" class="gateways-actions-col">{{ t("remoteAccess.actions") }}</th>
                </tr>
              </thead>
              <tbody>
                <tr
                  v-for="gw in pcGateways"
                  :key="gw.id"
                  :class="{ 'is-active-gateway': isPcGatewayActive(gw) }"
                >
                  <td class="gateway-name-cell">
                    <span class="gateway-name" :title="gw.label">{{ gw.label }}</span>
                    <span
                      v-if="isPcGatewayActive(gw)"
                      class="access-status-badge"
                      :data-status="bridge.snapshot.value.connectionStatus"
                    >
                      {{ t(`remoteAccess.status.${bridge.snapshot.value.connectionStatus}`) }}
                    </span>
                  </td>
                  <td :data-label="t('gateways.addressColumn')" class="gateway-address-cell">
                    <span class="gateway-address" :title="gw.url">{{ gw.url }}</span>
                  </td>
                  <td class="gateways-actions-col">
                    <div class="gateway-row-actions">
                      <RemoteLinkActions
                        v-if="isPcGatewayActive(gw) && gateUrlForPairing"
                        :url="gateUrlForPairing"
                        :copied="copied === gateUrlForPairing"
                        @copy="copyLink(gateUrlForPairing)"
                      />
                      <button
                        v-if="isPcGatewayActive(gw)"
                        type="button"
                        class="remote-text-link"
                        :disabled="busy"
                        @click="disablePcGateway"
                      >
                        {{ t("gateways.disable") }}
                      </button>
                      <button
                        v-else
                        type="button"
                        class="remote-text-link"
                        :disabled="busy"
                        @click="selectPcGateway(gw)"
                      >
                        {{ t("gateways.enable") }}
                      </button>
                      <DropdownMenuRoot :modal="false">
                        <DropdownMenuTrigger as-child>
                          <button
                            type="button"
                            class="icon-button gateway-more-button"
                            :disabled="busy"
                            :aria-label="t('gateways.manage', { name: gw.label })"
                            :title="t('gateways.manage', { name: gw.label })"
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
                  </td>
                </tr>
              </tbody>
            </table>
            <p v-if="bridge.snapshot.value.lastError" class="field-error" role="alert">
              {{ bridge.snapshot.value.lastError }}
            </p>
          </section>

          <hr v-if="lan" class="remote-subblock-divider" />

          <section v-if="lan" id="settings-remote-lan" class="remote-subblock" tabindex="-1">
            <header class="remote-subblock-header">
              <div class="remote-subblock-title-row">
                <h3>{{ t("remoteAccess.lanTitle") }}</h3>
                <span class="access-status-badge" :data-status="lan.status">
                  {{ t(`remoteAccess.status.${lan.status}`) }}
                </span>
              </div>
              <button
                type="button"
                class="remote-text-link"
                :disabled="busy || refreshingAdapters"
                @click="refreshAdapters"
              >
                {{ t("remoteAccess.refreshAdapters") }}
              </button>
            </header>
            <form class="lan-controls-row" novalidate @submit.prevent="flushPortSave">
              <AppSelect
                id="remote-lan-host"
                :label="t('remoteAccess.lanHost')"
                :placeholder="t('remoteAccess.selectHost')"
                :model-value="lan.enabled && lan.selectedHost ? lan.selectedHost : NO_HOST"
                :options="hostOptions"
                :disabled="busy || !lan.addresses.length"
                @update:model-value="chooseHost"
              />
              <div class="setup-field">
                <label for="remote-lan-port">{{ t("remoteAccess.lanPort") }}</label>
                <div class="lan-port-row">
                  <AppInput
                    id="remote-lan-port"
                    v-model="lanPort"
                    inputmode="numeric"
                    :disabled="busy"
                    :clear-label="t('remoteAccess.clear')"
                    :invalid="Boolean(errors.port)"
                    :aria-describedby="errors.port ? 'remote-port-error' : undefined"
                    @update:model-value="schedulePortSave"
                    @blur="flushPortSave"
                  />
                  <RemoteLinkActions
                    v-if="lanUrl"
                    :url="lanUrl"
                    :copied="copied === lanUrl"
                    @copy="copyLink(lanUrl)"
                  />
                </div>
              </div>
            </form>
            <p v-if="errors.port" id="remote-port-error" class="field-error" role="alert">
              {{ errors.port }}
            </p>
            <p v-if="lan.lastError" class="field-error" role="alert">{{ lan.lastError }}</p>
          </section>
        </template>
      </div>

      <div
        v-else-if="androidInline"
        id="settings-remote-gate-origin"
        class="remote-section"
        tabindex="-1"
      >
        <p class="remote-section-desc">{{ t("gateways.androidDescription") }}</p>
        <p v-if="!androidGateways.length" class="remote-empty-text">{{ t("gateways.empty") }}</p>
        <table v-else class="gateways-table" :aria-label="t('gateways.title')">
          <thead>
            <tr>
              <th scope="col">{{ t("gateways.name") }}</th>
              <th scope="col">{{ t("gateways.addressColumn") }}</th>
              <th scope="col" class="gateways-actions-col">{{ t("remoteAccess.actions") }}</th>
            </tr>
          </thead>
          <tbody>
            <tr
              v-for="gw in androidGateways"
              :key="gw.id"
              :class="{ 'is-active-gateway': isAndroidGatewayActive(gw) }"
              :aria-current="isAndroidGatewayActive(gw) ? 'true' : undefined"
            >
              <td class="gateway-name-cell">
                <span class="gateway-name" :title="gw.label">{{ gw.label }}</span>
              </td>
              <td :data-label="t('gateways.addressColumn')" class="gateway-address-cell">
                <span class="gateway-address" :title="gw.origin">{{ gw.origin }}</span>
              </td>
              <td class="gateways-actions-col">
                <div class="gateway-row-actions">
                  <button
                    v-if="!isAndroidGatewayActive(gw)"
                    type="button"
                    class="remote-text-link"
                    :disabled="busy || Boolean(pendingSwitch)"
                    @click="selectAndroidGatewayItem(gw)"
                  >
                    {{
                      pendingSwitch?.gatewayId === gw.id
                        ? t("gateways.switching")
                        : t("remote.switchAction")
                    }}
                  </button>
                  <DropdownMenuRoot :modal="false">
                    <DropdownMenuTrigger as-child>
                      <button
                        type="button"
                        class="icon-button gateway-more-button"
                        :disabled="busy || Boolean(pendingSwitch)"
                        :aria-label="t('gateways.manage', { name: gw.label })"
                        :title="t('gateways.manage', { name: gw.label })"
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
              </td>
            </tr>
          </tbody>
        </table>
      </div>

      <div
        v-else-if="androidLegacy"
        id="settings-remote-gate-origin"
        class="remote-section"
        tabindex="-1"
      >
        <p class="remote-section-desc">{{ t("gateways.androidLegacyDescription") }}</p>
        <div v-if="shellInfo?.activeGateway" class="gateway-current-row">
          <span class="gateway-name">{{ shellInfo.activeGateway.label }}</span>
          <span class="gateway-address">{{ shellInfo.activeGateway.origin }}</span>
        </div>
      </div>

      <div v-else id="settings-remote-gate-origin" class="remote-section" tabindex="-1">
        <p class="remote-section-desc">
          {{
            remote.accessMode.value === "lan"
              ? t("gateways.h5LanDescription")
              : t("gateways.h5GateDescription")
          }}
        </p>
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
    </SettingsCard>

    <p v-if="(isPcLocal && bridge.error.value) || actionError" class="field-error" role="alert">
      {{ actionError || bridge.error.value }}
    </p>
  </div>

  <AppDialog :open="addOpen" :title="t('gateways.add')" :busy="addBusy" @close="closeAddDialog">
    <form class="setup-form" novalidate @submit.prevent="submitAdd(true)">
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
        <p class="remote-section-desc">
          {{ androidInline ? t("gateways.androidUrlHint") : t("gateways.pcUrlHint") }}
        </p>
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
        <AppButton type="button" variant="secondary" :disabled="addBusy" @click="submitAdd(false)">
          {{ t("peers.save") }}
        </AppButton>
        <AppButton
          type="submit"
          variant="primary"
          :loading="addBusy"
          :loading-label="t('settings.saving')"
        >
          {{ t("gateways.saveAndUse") }}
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
  import { computed, onBeforeUnmount, reactive, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";

  import AppButton from "@/components/AppButton.vue";
  import AppDialog from "@/components/AppDialog.vue";
  import AppIcon from "@/components/AppIcon.vue";
  import AppInput from "@/components/AppInput.vue";
  import AppLoading from "@/components/AppLoading.vue";
  import AppSelect from "@/components/AppSelect.vue";
  import { probeGatewayReachability } from "@/domains/settings/gatewayPreflight";
  import {
    normalizeAndroidGatewayOrigin,
    normalizeHttpsGateOrigin,
    normalizePcGatewayUrl,
  } from "@/domains/settings/remoteHostValidation";
  import RemoteLinkActions from "@/domains/settings/RemoteLinkActions.vue";
  import SettingsCard from "@/domains/settings/SettingsCard.vue";
  import {
    addAndroidGateway,
    canManageAndroidGatewaysInline,
    canOpenAndroidGatewayManager,
    getAndroidShellInfo,
    isAndroidShell,
    openAndroidGatewayManager,
    removeAndroidGateway,
    renameAndroidGateway,
    selectAndroidGateway,
    subscribeAndroidGatewaySwitchResult,
    type AndroidGatewaySwitchResultDetail,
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

  const NO_HOST = "__none__";
  const DEFAULT_GATEWAY_URL = "https://conflua.preflite.cn";

  withDefaults(defineProps<{ sectionId?: string }>(), {
    sectionId: "settings-remote-gateways",
  });
  const { t } = useI18n();
  const bridge = useRemoteAccessBridge();
  const remote = useRemoteContext();
  const toasts = useToastsStore();

  const isPcLocal = computed(() => bridge.available.value);
  const androidInline = computed(() => !isPcLocal.value && canManageAndroidGatewaysInline());
  const androidLegacy = computed(
    () =>
      !isPcLocal.value &&
      !androidInline.value &&
      (isAndroidShell() || canOpenAndroidGatewayManager()),
  );
  const shellInfo = ref<AndroidShellInfo | null>(getAndroidShellInfo());

  const errors = reactive<Partial<Record<"port", string>>>({});
  const busy = ref(false);
  const refreshingAdapters = ref(false);
  const copied = ref("");
  const actionError = ref("");

  const lan = computed(() => bridge.snapshot.value?.lan);
  const lanPort = ref("");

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
  const gatewayCount = computed(() => {
    if (isPcLocal.value) {
      return pcGateways.value.length;
    }
    if (androidInline.value) {
      return androidGateways.value.length;
    }
    return 0;
  });

  const defaultGatewayPlaceholder = computed(
    () => shellInfo.value?.defaultGatewayOrigin || DEFAULT_GATEWAY_URL,
  );

  const h5GatewayInput = ref("");
  const h5GatewayError = ref<string | null>(null);
  const h5Switching = ref(false);

  interface PendingAndroidSwitch {
    requestId?: string;
    gatewayId?: string;
    source: "select" | "add";
  }

  const pendingSwitch = ref<PendingAndroidSwitch | null>(null);
  let pendingSwitchTimer: ReturnType<typeof setTimeout> | undefined;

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

  watch(
    () => lan.value?.port,
    (port) => {
      if (port !== undefined) {
        lanPort.value = String(port);
      }
    },
    { immediate: true },
  );

  const hostOptions = computed(() => [
    { value: NO_HOST, label: t("remoteAccess.selectHost") },
    ...(lan.value?.addresses ?? []).map(({ host, label }) => ({
      value: host,
      label: label && label !== host ? `${host} · ${label}` : host,
    })),
  ]);

  const lanUrl = computed(() => {
    if (!lan.value?.enabled || !lan.value.selectedHost || !lan.value.pairingUrl) {
      return null;
    }
    return lan.value.pairingUrl.replace(/\/+$/, "");
  });
  const gateUrlForPairing = computed(() => bridge.snapshot.value?.config.pairingUrl || null);

  let copiedTimer: ReturnType<typeof setTimeout> | undefined;
  let portSaveTimer: ReturnType<typeof setTimeout> | undefined;
  let portSavePending = false;

  function clearPendingSwitch(): void {
    pendingSwitch.value = null;
    if (pendingSwitchTimer !== undefined) {
      clearTimeout(pendingSwitchTimer);
      pendingSwitchTimer = undefined;
    }
  }

  function startPendingSwitch(next: PendingAndroidSwitch): void {
    clearPendingSwitch();
    pendingSwitch.value = next;
    pendingSwitchTimer = setTimeout(() => {
      const current = pendingSwitch.value;
      clearPendingSwitch();
      if (current?.source === "add") {
        addBusy.value = false;
        addError.value = t("gateways.unreachable");
      } else if (current) {
        actionError.value = t("gateways.unreachable");
      }
    }, 12000);
  }

  function handleAndroidSwitchResult(detail: AndroidGatewaySwitchResultDetail): void {
    const current = pendingSwitch.value;
    if (current?.requestId && detail.requestId && current.requestId !== detail.requestId) {
      return;
    }
    if (detail.shellInfo) {
      applyShellInfo(detail.shellInfo);
    }
    clearPendingSwitch();
    if (detail.ok) {
      if (current?.source === "add") {
        addBusy.value = false;
        addOpen.value = false;
        toasts.success({ key: "gateways.added" });
      }
      return;
    }
    const errorKey = mapAndroidErrorKey(detail.error);
    const message = detail.message || t(errorKey);
    if (current?.source === "add") {
      addBusy.value = false;
      addError.value = message;
    } else {
      actionError.value = message;
    }
    toasts.error({ key: errorKey });
  }

  const unsubscribeAndroidSwitch = subscribeAndroidGatewaySwitchResult(handleAndroidSwitchResult);

  onBeforeUnmount(() => {
    unsubscribeAndroidSwitch();
    clearPendingSwitch();
    if (portSavePending) {
      flushPortSave();
    }
    clearTimeout(portSaveTimer);
    if (copiedTimer) {
      clearTimeout(copiedTimer);
    }
  });

  function isPcGatewayActive(gw: RemoteGatewayItem): boolean {
    const config = bridge.snapshot.value?.config;
    return Boolean(config?.enabled && config.gateUrl === gw.url);
  }

  function isAndroidGatewayActive(gw: AndroidShellGatewayItem): boolean {
    return shellInfo.value?.activeGateway?.id === gw.id;
  }

  function applyShellInfo(next?: AndroidShellInfo | null): void {
    shellInfo.value = next ?? getAndroidShellInfo();
  }

  function mapAndroidErrorKey(code: string | undefined): string {
    if (code === "cannot_remove_active") {
      return "gateways.cannotDeleteActive";
    }
    if (code === "pairing_link_not_allowed" || code === "instance_not_allowed") {
      return "gateways.instanceNotAllowed";
    }
    if (code === "invalid_gateway_address") {
      return "gateways.invalidAndroidOrigin";
    }
    if (
      code === "gateway_unreachable" ||
      code === "gateway_timeout" ||
      code === "gateway_ssl_error" ||
      code === "gateway_http_error" ||
      code === "unreachable" ||
      code === "timeout" ||
      code === "network_error"
    ) {
      return "gateways.unreachable";
    }
    return "gateways.failed";
  }

  function mapAndroidError(code: string | undefined): string {
    return t(mapAndroidErrorKey(code));
  }

  async function refreshAdapters(): Promise<void> {
    if (refreshingAdapters.value) {
      return;
    }
    refreshingAdapters.value = true;
    try {
      await bridge.refresh(true);
    } finally {
      refreshingAdapters.value = false;
    }
  }

  async function run(action: () => Promise<void>) {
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
      if (portSavePending) {
        flushPortSave();
      }
    }
  }

  function selectPcGateway(gw: RemoteGatewayItem): void {
    void run(() => bridge.selectGateway(gw.id));
  }

  function disablePcGateway(): void {
    void run(() => bridge.setEnabled(false));
  }

  function selectAndroidGatewayItem(gw: AndroidShellGatewayItem): void {
    if (pendingSwitch.value) {
      return;
    }
    actionError.value = "";
    const result = selectAndroidGateway(gw.id);
    if (!result.ok) {
      actionError.value = result.message || mapAndroidError(result.error);
      return;
    }
    applyShellInfo(result.shellInfo);
    if (result.pending) {
      startPendingSwitch({
        requestId: result.requestId,
        gatewayId: gw.id,
        source: "select",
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
        h5GatewayError.value = t("gateways.unreachable");
        return;
      }
      window.location.assign(normalized);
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

  async function submitAdd(activate: boolean): Promise<void> {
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
        await bridge.addGateway({
          url: normalized,
          ...(label ? { label } : {}),
          activate,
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
        const result = addAndroidGateway(validated.origin, label, activate);
        if (!result.ok) {
          addError.value = result.message || mapAndroidError(result.error);
          return;
        }
        applyShellInfo(result.shellInfo);
        if (result.pending) {
          keepBusyForProbe = true;
          startPendingSwitch({
            requestId: result.requestId,
            gatewayId: result.gateway?.id,
            source: "add",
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

  function schedulePortSave() {
    delete errors.port;
    portSavePending = true;
    clearTimeout(portSaveTimer);
    portSaveTimer = setTimeout(flushPortSave, 700);
  }

  function flushPortSave() {
    clearTimeout(portSaveTimer);
    savePort();
  }

  function savePort() {
    if (busy.value) {
      return;
    }
    portSavePending = false;
    delete errors.port;
    const trimmed = lanPort.value.trim();
    const port = Number(trimmed);
    if (!/^\d+$/.test(trimmed) || port < 1024 || port > 65535) {
      errors.port = t("remoteAccess.invalidPort");
      return;
    }
    if (port === lan.value?.port) {
      if (lanPort.value !== String(port)) {
        lanPort.value = String(port);
      }
      return;
    }
    void run(async () => {
      await bridge.saveLanConfig({ port });
      lanPort.value = String(lan.value?.port ?? port);
    });
  }

  function chooseHost(host: string) {
    if (host === NO_HOST) {
      void run(() => bridge.saveLanConfig({ host: "", enabled: false }));
      return;
    }
    void run(() => bridge.saveLanConfig({ host, enabled: true }));
  }

  function copyLink(url: string) {
    void run(async () => {
      try {
        await copyText(url);
      } catch {
        throw new Error(t("remoteAccess.copyFailed"));
      }
      copied.value = url;
      if (copiedTimer) {
        clearTimeout(copiedTimer);
      }
      copiedTimer = setTimeout(() => {
        copied.value = "";
      }, 1500);
    });
  }
</script>

<style scoped>
  .remote-access {
    --remote-control-width: 22rem;
    outline: none;
  }
  .gateways-count-badge {
    display: inline-flex;
    align-items: center;
    padding: 1px 6px;
    border-radius: 4px;
    background: hsl(var(--muted));
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 500;
  }
  .remote-section {
    display: grid;
    gap: 12px;
  }
  .remote-section-desc,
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
  .remote-subblock-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px;
  }
  .remote-subblock-title-row {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .remote-subblock-header h3 {
    margin: 0;
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 600;
  }
  .remote-subblock-divider {
    margin: 2px 0;
    border: 0;
    border-top: 1px solid hsl(var(--border));
  }
  .gateways-table {
    width: 100%;
    border-collapse: collapse;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  .gateways-table th,
  .gateways-table td {
    padding: 9px 8px;
    text-align: left;
    vertical-align: middle;
  }
  .gateways-table th:first-child,
  .gateways-table td:first-child {
    padding-inline-start: 0;
  }
  .gateways-table th:last-child,
  .gateways-table td:last-child {
    padding-inline-end: 0;
  }
  .gateways-table th {
    color: hsl(var(--muted-foreground));
    font-weight: 400;
  }
  .gateways-table tbody tr {
    border-top: 1px solid hsl(var(--border));
  }
  .gateways-table tbody tr:hover {
    background: hsl(var(--muted) / 0.45);
  }
  .gateways-table tbody tr.is-active-gateway {
    background: var(--selection-background);
  }
  .gateways-table tbody tr.is-active-gateway .gateway-name {
    color: hsl(var(--primary));
  }
  .gateway-name-cell {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
    min-width: 0;
  }
  .gateway-name {
    font-weight: 500;
    color: hsl(var(--foreground));
    overflow-wrap: anywhere;
  }
  .gateway-address {
    color: hsl(var(--muted-foreground));
    font-family: ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;
    overflow-wrap: anywhere;
  }
  .gateway-more-button {
    width: 28px;
    height: 28px;
    color: hsl(var(--muted-foreground));
  }
  .gateway-more-button :deep(svg) {
    width: 16px;
    height: 16px;
  }
  .gateways-actions-col {
    text-align: right !important;
    white-space: nowrap;
  }
  .gateway-row-actions {
    display: inline-flex;
    align-items: center;
    justify-content: flex-end;
    flex-wrap: wrap;
    gap: 10px;
  }
  .gateway-footer-actions {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .gateway-current-row {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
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
  .access-status-badge {
    display: inline-flex;
    align-items: center;
    padding: 1px 6px;
    border-radius: 4px;
    background: hsl(var(--muted));
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    line-height: var(--line-height-micro);
    font-weight: 500;
  }
  .access-status-badge[data-status="listening"],
  .access-status-badge[data-status="connected"] {
    background: hsl(var(--success) / 0.14);
    color: hsl(var(--success));
  }
  .access-status-badge[data-status="connecting"] {
    background: hsl(var(--warning) / 0.16);
    color: hsl(var(--warning));
  }
  .access-status-badge[data-status="error"],
  .access-status-badge[data-status="auth_error"] {
    background: hsl(var(--destructive) / 0.12);
    color: hsl(var(--destructive));
  }
  .lan-controls-row {
    display: grid;
    grid-template-columns: minmax(0, var(--remote-control-width)) auto;
    justify-content: start;
    align-items: start;
    gap: 12px;
  }
  .lan-port-row {
    display: grid;
    grid-template-columns: 7.5rem auto;
    justify-content: start;
    align-items: center;
    gap: 12px;
  }
  .remote-section .field-error {
    margin: 0;
  }
  .remote-text-link {
    display: inline-flex;
    align-items: center;
    padding: 2px 6px;
    margin-inline: -6px;
    border: 0;
    border-radius: 4px;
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
  .remote-text-link-danger {
    color: hsl(var(--destructive));
  }
  .remote-text-link-danger:hover:not(:disabled) {
    background: hsl(var(--destructive) / 0.1);
  }
  @media (hover: none), (pointer: coarse) {
    .remote-text-link {
      min-height: 38px;
      padding: 6px 8px;
      margin-inline: -8px;
    }
  }
  @media (max-width: 720px) {
    .lan-controls-row {
      grid-template-columns: minmax(0, 1fr);
    }
    .lan-port-row {
      grid-template-columns: minmax(0, 7.5rem) auto;
    }
    .gateways-table,
    .gateways-table tbody {
      display: block;
      width: 100%;
    }
    .gateways-table thead {
      display: none;
    }
    .gateways-table tbody tr {
      display: grid;
      grid-template-columns: minmax(0, 1fr);
      gap: 6px;
      padding: 12px 0;
    }
    .gateways-table td {
      display: block;
      padding: 0;
    }
    .gateways-table td:nth-child(1) {
      display: flex;
    }
    .gateways-table td[data-label]::before {
      content: attr(data-label) ": ";
      color: hsl(var(--muted-foreground));
    }
    .gateways-actions-col {
      text-align: left !important;
      padding-top: 2px;
    }
    .gateway-row-actions {
      justify-content: flex-start;
      gap: 14px;
    }
  }
</style>
