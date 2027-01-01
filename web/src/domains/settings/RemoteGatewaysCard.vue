<template>
  <SettingsCard v-if="isPcLocal" :title="t('gateways.relayTitle')" :section-id="sectionId">
    <template #actions>
      <div v-if="bridge.snapshot.value" class="remote-header-actions">
        <button type="button" class="remote-text-link" :disabled="busy" @click="openAddDialog">
          <AppIcon name="plus" />
          <span>{{ t("gateways.relayAdd") }}</span>
        </button>
      </div>
    </template>

    <div class="remote-section">
      <AppLoading v-if="!bridge.snapshot.value">{{ t("common.loading") }}</AppLoading>
      <template v-else>
        <section id="settings-remote-gate" class="remote-subblock" tabindex="-1">
          <p v-if="!pcGateways.length" class="remote-empty-text">{{ t("gateways.relayEmpty") }}</p>
          <ul v-else class="entity-card-list" :aria-label="t('gateways.relayTitle')">
            <li
              v-for="gw in pcGateways"
              :key="gw.id"
              class="entity-card gateway-card"
              :class="{ 'is-active': isGatewayEnabled(gw) }"
              :data-gateway-id="gw.id"
              @contextmenu="onGatewayContextMenu($event, gw)"
              @keydown="onGatewayKeydown($event, gw)"
            >
              <div class="gateway-row">
                <div class="gateway-main">
                  <AppIcon name="globe" class="entity-card-icon" />
                  <span class="entity-card-meta">
                    <span class="entity-card-name-row">
                      <span class="entity-card-name" :title="gw.label">{{ gw.label }}</span>
                      <span
                        v-if="isGatewayEnabled(gw) && gatewayConnectionStatus(gw) !== 'connected'"
                        class="status-badge"
                        :data-tone="accessStatusTone(gatewayConnectionStatus(gw))"
                      >
                        {{ t(`remoteAccess.status.${gatewayConnectionStatus(gw)}`) }}
                      </span>
                    </span>
                    <span class="entity-card-subtitle" :title="gw.url">{{ gw.url }}</span>
                  </span>
                </div>
                <div class="entity-card-actions gateway-actions">
                  <span v-if="gatewayAccessUrl(gw)" class="gateway-inline-shortcuts">
                    <QrCodeHoverTooltip
                      :value="!busy ? gatewayAccessUrl(gw) : null"
                      :label="qrAriaLabel(gw)"
                    >
                      <button
                        type="button"
                        class="icon-button gateway-qr-trigger"
                        :disabled="busy"
                        :aria-label="qrAriaLabel(gw)"
                        @click="openQrDialog(gw)"
                      >
                        <AppIcon name="qr-code" />
                      </button>
                    </QrCodeHoverTooltip>
                    <button
                      type="button"
                      class="icon-button gateway-copy"
                      :disabled="busy"
                      :aria-label="
                        t(
                          copiedUrl === gatewayAccessUrl(gw)
                            ? 'remoteAccess.copied'
                            : 'remoteAccess.copy',
                        )
                      "
                      :title="
                        t(
                          copiedUrl === gatewayAccessUrl(gw)
                            ? 'remoteAccess.copied'
                            : 'remoteAccess.copy',
                        )
                      "
                      @click="copyAccessUrl(gatewayAccessUrl(gw))"
                    >
                      <AppIcon :name="copiedUrl === gatewayAccessUrl(gw) ? 'check' : 'copy'" />
                    </button>
                  </span>
                  <SwitchRoot
                    :model-value="isGatewayEnabled(gw)"
                    class="app-switch gateway-switch"
                    :disabled="busy"
                    :aria-label="t('gateways.toggleGateway', { name: gw.label || gw.url })"
                    @update:model-value="(next) => togglePcGateway(gw, Boolean(next))"
                  >
                    <SwitchThumb class="app-switch-thumb" />
                  </SwitchRoot>
                  <DropdownMenuRoot
                    :open="openMenuGatewayId === gw.id"
                    :modal="false"
                    @update:open="(open) => handleGatewayMenuOpenChange(gw.id, open)"
                  >
                    <DropdownMenuTrigger as-child>
                      <button
                        type="button"
                        class="icon-button entity-card-more gateway-more"
                        :disabled="busy"
                        :aria-label="t('gateways.relayManage', { name: gw.label })"
                        :title="t('gateways.relayManage', { name: gw.label })"
                      >
                        <AppIcon name="more" />
                      </button>
                    </DropdownMenuTrigger>
                    <DropdownMenuPortal>
                      <DropdownMenuContent
                        class="room-switcher-menu"
                        :aria-label="t('gateways.relayManage', { name: gw.label })"
                        side="bottom"
                        align="end"
                        :side-offset="4"
                        :collision-padding="12"
                      >
                        <DropdownMenuItem
                          v-if="isGatewayEnabled(gw)"
                          class="room-menu-action"
                          :disabled="busy"
                          @select="refreshPcGateway(gw)"
                        >
                          <AppIcon name="refresh" />{{ t("gateways.refresh") }}
                        </DropdownMenuItem>
                        <DropdownMenuItem
                          class="room-menu-action"
                          :disabled="busy"
                          @select="startRename({ id: gw.id, label: gw.label })"
                        >
                          <AppIcon name="edit" />{{ t("peers.renameShort") }}
                        </DropdownMenuItem>
                        <DropdownMenuItem
                          class="room-menu-action room-menu-danger"
                          :disabled="busy || isGatewayEnabled(gw)"
                          @select="startDelete({ id: gw.id, label: gw.label })"
                        >
                          <AppIcon name="trash" />{{ t("common.delete") }}
                        </DropdownMenuItem>
                      </DropdownMenuContent>
                    </DropdownMenuPortal>
                  </DropdownMenuRoot>
                </div>
              </div>
              <p v-if="gatewayLastError(gw)" class="field-error gateway-error" role="alert">
                {{ gatewayLastError(gw) }}
              </p>
            </li>
          </ul>
        </section>
      </template>
    </div>

    <p v-if="bridge.error.value || actionError" class="field-error" role="alert">
      {{ actionError || bridge.error.value }}
    </p>
  </SettingsCard>

  <AppDialog
    :open="addOpen"
    :title="t('gateways.relayAdd')"
    :busy="addBusy"
    @close="closeAddDialog"
  >
    <form class="setup-form" novalidate @submit.prevent="submitAdd">
      <div class="setup-field">
        <label for="add-gateway-url">{{ t("gateways.relayUrlLabel") }}</label>
        <AppInput
          id="add-gateway-url"
          v-model="addUrlDraft"
          :placeholder="t('gateways.pcUrlPlaceholder')"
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
        <label for="add-gateway-label">{{ t("gateways.relayOptionalName") }}</label>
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
        <label for="rename-gateway-input">{{ t("gateways.relayName") }}</label>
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
      <p>
        {{ deletingTarget ? t("gateways.relayDeleteConfirm", { name: deletingTarget.label }) : "" }}
      </p>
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

  <AppDialog
    :open="Boolean(qrTarget)"
    :title="qrDialogTitle"
    :busy="false"
    content-class="gateway-qr-dialog"
    @close="closeQrDialog"
  >
    <div v-if="qrTarget" class="gateway-qr-dialog-body">
      <div class="gateway-qr-frame">
        <QrCodeSvg :value="qrTarget.url" :label="qrDialogTitle" :size="200" />
      </div>
      <p class="gateway-qr-hint">{{ t("remoteAccess.qrHint") }}</p>
      <code class="gateway-qr-url">{{ qrTarget.url }}</code>
      <footer class="dialog-actions">
        <AppButton variant="secondary" @click="closeQrDialog">
          {{ t("common.close") }}
        </AppButton>
        <AppButton variant="primary" @click="copyAccessUrl(qrTarget.url)">
          {{ t(copiedUrl === qrTarget.url ? "remoteAccess.copied" : "remoteAccess.copy") }}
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
    SwitchRoot,
    SwitchThumb,
  } from "reka-ui";
  import { computed, onBeforeUnmount, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";

  import AppButton from "@/components/AppButton.vue";
  import AppDialog from "@/components/AppDialog.vue";
  import AppIcon from "@/components/AppIcon.vue";
  import AppInput from "@/components/AppInput.vue";
  import AppLoading from "@/components/AppLoading.vue";
  import QrCodeHoverTooltip from "@/components/QrCodeHoverTooltip.vue";
  import QrCodeSvg from "@/components/QrCodeSvg.vue";
  import { accessStatusTone } from "@/domains/settings/accessStatusTone";
  import {
    gatewayPreflightErrorKey,
    probeGatewayReachability,
  } from "@/domains/settings/gatewayPreflight";
  import { normalizePcGatewayUrl } from "@/domains/settings/relayOrigin";
  import SettingsCard from "@/domains/settings/SettingsCard.vue";
  import { buildGatewayCardMenuItems } from "@/domains/settings/settingsCardContextMenu";
  import { normalizeEndpointOrigin } from "@/domains/settings/unifiedDeviceTypes";
  import { useAsyncCardAction, useTimedCopy } from "@/domains/settings/useSettingsCardHelpers";
  import {
    onContextMenuOpen,
    openContextMenuFromEvent,
    openContextMenuFromKeyboard,
  } from "@/services/contextMenu";
  import {
    useRemoteAccessBridge,
    type RemoteConnectionStatus,
    type RemoteGatewayItem,
  } from "@/services/remoteAccessBridge";
  import { useToastsStore } from "@/stores/toasts";

  interface RelayTargetRef {
    id: string;
    label: string;
  }

  withDefaults(
    defineProps<{
      sectionId?: string;
    }>(),
    {
      sectionId: "settings-remote-gateways",
    },
  );
  const { t } = useI18n();
  const bridge = useRemoteAccessBridge();
  const toasts = useToastsStore();

  const isPcLocal = computed(() => bridge.available.value);

  const { busy, actionError, run } = useAsyncCardAction();
  const { copiedValue: copiedUrl, copy: copyTimedValue } = useTimedCopy();

  const pcGateways = computed<readonly RemoteGatewayItem[]>(
    () => bridge.snapshot.value?.gateways ?? [],
  );

  const addOpen = ref(false);
  const addUrlDraft = ref("");
  const addLabelDraft = ref("");
  const addBusy = ref(false);
  const addError = ref<string | null>(null);

  const renamingTarget = ref<RelayTargetRef | null>(null);
  const renameDraft = ref("");
  const renameBusy = ref(false);
  const renameError = ref<string | null>(null);

  const deletingTarget = ref<RelayTargetRef | null>(null);
  const deleteBusy = ref(false);
  const deleteError = ref<string | null>(null);

  const qrTargetId = ref<string | null>(null);
  const openMenuGatewayId = ref<string | null>(null);

  const stopContextMenuListener = onContextMenuOpen(() => {
    openMenuGatewayId.value = null;
  });

  onBeforeUnmount(() => {
    stopContextMenuListener();
  });

  function handleGatewayMenuOpenChange(id: string, open: boolean): void {
    if (open) {
      openMenuGatewayId.value = id;
    } else if (openMenuGatewayId.value === id) {
      openMenuGatewayId.value = null;
    }
  }

  function buildGatewayContextMenuOptions(gw: RemoteGatewayItem) {
    return {
      ariaLabel: t("gateways.relayManage", { name: gw.label }),
      items: buildGatewayCardMenuItems({
        enabled: isGatewayEnabled(gw),
        busy: busy.value,
        translate: t,
        onRefresh: () => refreshPcGateway(gw),
        onRename: () => {
          if (!busy.value) {
            startRename({ id: gw.id, label: gw.label });
          }
        },
        onDelete: () => {
          if (!busy.value && !isGatewayEnabled(gw)) {
            startDelete({ id: gw.id, label: gw.label });
          }
        },
      }),
    };
  }

  function onGatewayContextMenu(event: MouseEvent, gw: RemoteGatewayItem): void {
    openContextMenuFromEvent(event, buildGatewayContextMenuOptions(gw));
  }

  function onGatewayKeydown(event: KeyboardEvent, gw: RemoteGatewayItem): void {
    openContextMenuFromKeyboard(event, buildGatewayContextMenuOptions(gw));
  }

  const hasPerGatewayFields = computed(() =>
    pcGateways.value.some(
      (item) =>
        typeof item.enabled === "boolean" ||
        item.connectionStatus !== undefined ||
        item.lastError !== undefined,
    ),
  );

  function matchesLegacyActiveGateway(gw: RemoteGatewayItem): boolean {
    const config = bridge.snapshot.value?.config;
    if (!config?.enabled || !config.gateUrl) {
      return false;
    }
    return (
      config.gateUrl === gw.url ||
      normalizeEndpointOrigin(config.gateUrl) === normalizeEndpointOrigin(gw.url)
    );
  }

  function isGatewayEnabled(gw: RemoteGatewayItem): boolean {
    if (typeof gw.enabled === "boolean") {
      return gw.enabled;
    }
    return matchesLegacyActiveGateway(gw);
  }

  function gatewayConnectionStatus(gw: RemoteGatewayItem): RemoteConnectionStatus {
    if (gw.connectionStatus !== undefined) {
      return gw.connectionStatus;
    }
    if (!isGatewayEnabled(gw)) {
      return "disabled";
    }
    return bridge.snapshot.value?.connectionStatus ?? "disconnected";
  }

  function gatewayLastError(gw: RemoteGatewayItem): string | null {
    if (gw.lastError !== undefined) {
      return gw.lastError?.trim() || null;
    }
    if (!hasPerGatewayFields.value && isGatewayEnabled(gw)) {
      return bridge.snapshot.value?.lastError?.trim() || null;
    }
    return null;
  }

  function buildGateAccessUrl(baseUrl: string, serverDeviceId: string): string {
    return `${normalizeEndpointOrigin(baseUrl)}/remote/pair?device=${encodeURIComponent(serverDeviceId)}`;
  }

  function gatewayAccessUrl(gw: RemoteGatewayItem): string | null {
    if (!isGatewayEnabled(gw)) {
      return null;
    }
    const direct = gw.pairingUrl?.trim();
    if (direct) {
      return direct;
    }
    const config = bridge.snapshot.value?.config;
    if (!config) {
      return null;
    }
    const base = normalizeEndpointOrigin(gw.url);
    if (config.gateUrl && normalizeEndpointOrigin(config.gateUrl) === base && config.pairingUrl) {
      return config.pairingUrl.trim() || null;
    }
    return config.serverDeviceId.trim()
      ? buildGateAccessUrl(base, config.serverDeviceId.trim())
      : null;
  }

  function qrAriaLabel(gw: Pick<RemoteGatewayItem, "label">): string {
    return t("remoteAccess.qrAriaLabel", {
      channel: gw.label || t("gateways.relayTitle"),
    });
  }

  const qrTarget = computed<{ id: string; label: string; url: string } | null>(() => {
    if (!qrTargetId.value) {
      return null;
    }
    const gw = pcGateways.value.find((item) => item.id === qrTargetId.value);
    if (!gw) {
      return null;
    }
    const url = gatewayAccessUrl(gw);
    if (!url) {
      return null;
    }
    return {
      id: gw.id,
      label: gw.label,
      url,
    };
  });

  const qrDialogTitle = computed(() =>
    qrTarget.value ? qrAriaLabel({ label: qrTarget.value.label }) : "",
  );

  watch(qrTarget, (next) => {
    if (!next && qrTargetId.value !== null) {
      qrTargetId.value = null;
    }
  });

  function openQrDialog(gw: RemoteGatewayItem): void {
    if (busy.value || !gatewayAccessUrl(gw)) {
      return;
    }
    qrTargetId.value = gw.id;
  }

  function closeQrDialog(): void {
    qrTargetId.value = null;
  }

  async function copyAccessUrl(url: string | null): Promise<void> {
    if (!url) {
      return;
    }
    try {
      await copyTimedValue(url);
      toasts.success({ key: "remoteAccess.copied" });
    } catch {
      toasts.error({ key: "remoteAccess.copyFailed" });
    }
  }

  function togglePcGateway(gw: RemoteGatewayItem, enabled: boolean): void {
    if (busy.value) {
      return;
    }
    void run(() => bridge.setGatewayEnabled(gw.id, enabled));
  }

  function refreshPcGateway(gw: RemoteGatewayItem): void {
    if (busy.value) {
      return;
    }
    void run(() => bridge.selectGateway(gw.id));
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
    if (addBusy.value || !isPcLocal.value) {
      return;
    }
    addError.value = null;
    const label = addLabelDraft.value.trim();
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
      toasts.success({ key: "gateways.relayAdded" });
    } catch (caught) {
      addError.value = caught instanceof Error ? caught.message : String(caught);
    } finally {
      addBusy.value = false;
    }
  }

  function startRename(target: RelayTargetRef): void {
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
      renameError.value = t("gateways.relayRequiredName");
      return;
    }
    if (nextLabel === target.label) {
      closeRename();
      return;
    }
    renameBusy.value = true;
    renameError.value = null;
    try {
      await bridge.updateGateway(target.id, { label: nextLabel });
      renamingTarget.value = null;
      toasts.success({ key: "gateways.relayRenamed" });
    } catch (caught) {
      renameError.value = caught instanceof Error ? caught.message : String(caught);
    } finally {
      renameBusy.value = false;
    }
  }

  function startDelete(target: RelayTargetRef): void {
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
      await bridge.deleteGateway(target.id);
      deletingTarget.value = null;
      toasts.success({ key: "gateways.relayDeleted" });
    } catch (caught) {
      deleteError.value = caught instanceof Error ? caught.message : String(caught);
    } finally {
      deleteBusy.value = false;
    }
  }

  defineExpose({
    qrTarget,
    openQrDialog,
    closeQrDialog,
    togglePcGateway,
    refreshPcGateway,
    copyAccessUrl,
  });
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
  .remote-section .field-error {
    margin: 0;
  }
  .remote-header-actions {
    display: inline-flex;
    align-items: center;
    gap: 16px;
  }
  .gateway-card {
    display: grid;
    gap: 6px;
    padding: 8px 8px 8px 12px;
  }
  .gateway-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    min-width: 0;
    min-height: 40px;
  }
  .gateway-main {
    display: flex;
    align-items: center;
    gap: 10px;
    flex: 1 1 auto;
    min-width: 0;
  }
  .gateway-actions {
    flex-wrap: nowrap;
    gap: 6px;
  }
  .gateway-inline-shortcuts {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    flex: none;
  }
  .gateway-qr-trigger,
  .gateway-copy {
    width: 30px;
    height: 30px;
    color: hsl(var(--muted-foreground));
  }
  .gateway-qr-trigger :deep(svg),
  .gateway-copy :deep(svg) {
    width: 16px;
    height: 16px;
  }
  .gateway-error {
    margin: 0;
    padding-left: 26px;
  }
  :global(.app-dialog.gateway-qr-dialog) {
    width: min(360px, calc(100vw - 32px));
  }
  .gateway-qr-dialog-body {
    display: grid;
    gap: 12px;
  }
  .gateway-qr-frame {
    justify-self: center;
    padding: 12px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-md);
    background: #ffffff;
  }
  .gateway-qr-hint {
    margin: 0;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    text-align: center;
  }
  .gateway-qr-url {
    display: block;
    padding: 8px 10px;
    border-radius: var(--radius-sm);
    background: hsl(var(--muted));
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    word-break: break-all;
    user-select: all;
  }
  @media (max-width: 480px) {
    .gateway-row {
      flex-wrap: wrap;
    }
    .gateway-actions {
      margin-left: auto;
    }
  }
  @media (hover: none), (pointer: coarse) {
    .gateway-actions {
      gap: 8px;
    }
    .gateway-switch::after {
      content: "";
      position: absolute;
      inset: -8px -2px;
    }
    .gateway-qr-trigger,
    .gateway-copy,
    .gateway-more {
      width: 36px;
      height: 36px;
    }
  }
</style>
