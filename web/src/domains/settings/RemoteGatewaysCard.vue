<template>
  <SettingsCard v-if="isPcLocal" :title="t('gateways.relayTitle')" :section-id="sectionId">
    <template #actions>
      <div v-if="bridge.snapshot.value" class="remote-header-actions">
        <button type="button" class="remote-text-link" :disabled="busy" @click="openAddDialog">
          <AppIcon name="plus" />
          <span>{{ t("gateways.relayAdd") }}</span>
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

    <div class="remote-section">
      <AppLoading v-if="!bridge.snapshot.value">{{ t("common.loading") }}</AppLoading>
      <template v-else>
        <section id="settings-remote-gate" class="remote-subblock" tabindex="-1">
          <p v-if="!pcGateways.length" class="remote-empty-text">{{ t("gateways.relayEmpty") }}</p>
          <ul v-else class="entity-card-list" :aria-label="t('gateways.relayTitle')">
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
                      :aria-label="t('gateways.relayManage', { name: gw.label })"
                      :title="t('gateways.relayManage', { name: gw.label })"
                      @click.stop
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
                        @select="startRename({ id: gw.id, label: gw.label })"
                      >
                        <AppIcon name="edit" />{{ t("peers.renameShort") }}
                      </DropdownMenuItem>
                      <DropdownMenuItem
                        class="room-menu-action room-menu-danger"
                        :disabled="busy || isPcGatewayActive(gw)"
                        @select="startDelete({ id: gw.id, label: gw.label })"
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
</template>

<script setup lang="ts">
  import {
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuPortal,
    DropdownMenuRoot,
    DropdownMenuTrigger,
  } from "reka-ui";
  import { computed, onBeforeUnmount, ref } from "vue";
  import { useI18n } from "vue-i18n";

  import AppButton from "@/components/AppButton.vue";
  import AppDialog from "@/components/AppDialog.vue";
  import AppIcon from "@/components/AppIcon.vue";
  import AppInput from "@/components/AppInput.vue";
  import AppLoading from "@/components/AppLoading.vue";
  import { accessStatusTone } from "@/domains/settings/accessStatusTone";
  import {
    gatewayPreflightErrorKey,
    probeGatewayReachability,
  } from "@/domains/settings/gatewayPreflight";
  import { normalizePcGatewayUrl } from "@/domains/settings/relayOrigin";
  import SettingsCard from "@/domains/settings/SettingsCard.vue";
  import { useRemoteAccessBridge, type RemoteGatewayItem } from "@/services/remoteAccessBridge";
  import { useToastsStore } from "@/stores/toasts";
  import { copyText } from "@/utils/clipboard";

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

  const busy = ref(false);
  const actionError = ref("");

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

  function isPcGatewayActive(gw: RemoteGatewayItem): boolean {
    const config = bridge.snapshot.value?.config;
    return Boolean(config?.enabled && config.gateUrl === gw.url);
  }

  function buildGateAccessUrl(baseUrl: string, serverDeviceId: string): string {
    return `${baseUrl.replace(/\/+$/, "")}/remote/pair?device=${encodeURIComponent(serverDeviceId)}`;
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
    return config.serverDeviceId ? buildGateAccessUrl(base, config.serverDeviceId) : null;
  }

  const activeAccessUrl = computed<string | null>(() => {
    if (!isPcLocal.value) {
      return null;
    }
    const active = pcGateways.value.find((gw) => isPcGatewayActive(gw));
    return active ? pcGatewayAccessUrl(active) : null;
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
