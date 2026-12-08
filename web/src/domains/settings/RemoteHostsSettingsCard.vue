<template>
  <SettingsCard
    v-if="!isLocalHostManager"
    :title="t('peers.gateOriginTitle')"
    section-id="settings-remote-gate-origin"
  >
    <div class="gate-origin-body">
      <p class="remote-hosts-description">
        {{
          androidInline
            ? t("peers.gateOriginAndroidDescription")
            : remote.accessMode.value === "lan"
              ? t("peers.gateOriginWebLanDescription")
              : t("peers.gateOriginWebGateDescription")
        }}
      </p>
      <form class="gate-origin-form" novalidate @submit.prevent="saveOrNavigateGateOrigin(false)">
        <div class="gate-origin-input-row">
          <AppInput
            id="client-gate-origin-input"
            v-model="gateOriginInput"
            :placeholder="defaultGateOriginPlaceholder"
            :clear-label="t('remoteAccess.clear')"
            :invalid="Boolean(gateOriginError)"
            :disabled="gateOriginBusy"
            autocomplete="off"
            autocapitalize="off"
            spellcheck="false"
            @input="gateOriginError = null"
          />
          <div class="gate-origin-actions">
            <template v-if="androidInline">
              <AppButton type="submit" variant="secondary" :disabled="gateOriginBusy">
                {{ t("peers.save") }}
              </AppButton>
              <AppButton
                type="button"
                variant="primary"
                :disabled="gateOriginBusy"
                @click="saveOrNavigateGateOrigin(true)"
              >
                {{ t("peers.enterGate") }}
              </AppButton>
              <button
                v-if="canResetDefaultGateOrigin"
                type="button"
                class="remote-text-link"
                :disabled="gateOriginBusy"
                @click="resetDefaultGateOrigin"
              >
                {{ t("peers.restoreDefaultGate") }}
              </button>
            </template>
            <AppButton
              v-else
              type="submit"
              variant="secondary"
              :disabled="gateOriginBusy || !gateOriginInput.trim()"
            >
              {{ t("peers.openGateOrigin") }}
            </AppButton>
          </div>
        </div>
        <p v-if="gateOriginError" class="field-error" role="alert">
          {{ gateOriginError }}
        </p>
      </form>
    </div>
  </SettingsCard>

  <SettingsCard :title="t('peers.hostsTitle')" :section-id="sectionId">
    <template #titleSuffix>
      <span v-if="!loading && unifiedHosts.length > 0" class="hosts-count-badge">
        {{ t("peers.hostsCount", { count: unifiedHosts.length }) }}
      </span>
    </template>
    <template #actions>
      <AppButton
        v-if="isLocalHostManager || androidInline || !androidShellMode"
        variant="primary"
        :disabled="loading"
        @click="openAddHost"
      >
        <template #icon><AppIcon name="plus" /></template>
        {{ t("peers.add") }}
      </AppButton>
      <AppButton
        v-else-if="canOpenAndroidServerSwitcher()"
        variant="secondary"
        @click="openAndroidHostManager('manage')"
      >
        {{ t("peers.manageAndSwitchHosts") }}
      </AppButton>
    </template>

    <div class="remote-hosts-body">
      <p class="remote-hosts-description">
        {{ isLocalHostManager ? t("peers.hostsDescription") : t("peers.clientHostsDescription") }}
      </p>

      <AppLoading v-if="loading && unifiedHosts.length === 0">{{ t("common.loading") }}</AppLoading>
      <div v-else-if="loadError" class="remote-hosts-error" role="alert">
        <p class="field-error">{{ translateMessage(loadError) }}</p>
        <button type="button" class="remote-text-link" @click="loadPeers">
          {{ t("common.retry") }}
        </button>
      </div>
      <p v-else-if="unifiedHosts.length === 0" class="remote-hosts-empty">
        {{ t("peers.noSavedHosts") }}
      </p>
      <table v-else class="remote-hosts-table" :aria-label="t('peers.hostsTitle')">
        <thead>
          <tr>
            <th scope="col">{{ t("peers.name") }}</th>
            <th scope="col">{{ t("peers.connection") }}</th>
            <th scope="col">{{ t("peers.addressColumn") }}</th>
            <th v-if="isLocalHostManager" scope="col">{{ t("settings.status") }}</th>
            <th scope="col" class="remote-hosts-actions-col">{{ t("remoteAccess.actions") }}</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="host in unifiedHosts" :key="host.id">
            <td class="remote-host-name-cell">
              <span class="remote-host-name" :title="host.label">{{ host.label }}</span>
              <span v-if="host.isCurrent" class="host-current-badge">
                {{ t("remote.currentBadge") }}
              </span>
            </td>
            <td>
              <span class="host-mode-badge">{{ t(`remoteAccess.source.${host.mode}`) }}</span>
            </td>
            <td :data-label="t('peers.addressColumn')" class="remote-host-address-cell">
              <span class="remote-host-address" :title="host.address">{{ host.address }}</span>
            </td>
            <td v-if="isLocalHostManager" :data-label="t('settings.status')">
              <span v-if="host.peer" class="host-status-badge" :data-status="host.peer.status">
                {{ t(`peers.${host.peer.status}`) }}
              </span>
            </td>
            <td class="remote-hosts-actions-col">
              <div class="remote-host-row-actions">
                <button
                  v-if="host.canSwitch"
                  type="button"
                  class="remote-text-link"
                  :disabled="switchingHostId === host.id"
                  @click="switchToHost(host)"
                >
                  {{ t("remote.switchAction") }}
                </button>
                <button
                  v-if="host.peer && host.peer.status !== 'authorized'"
                  type="button"
                  class="remote-text-link"
                  @click="peerSwitcher.openPairing(host.peer, false)"
                >
                  {{ t("peers.rePair") }}
                </button>
                <button
                  v-if="host.canRename"
                  type="button"
                  class="remote-text-link"
                  @click="startRename(host)"
                >
                  {{ t("peers.renameShort") }}
                </button>
                <button
                  v-if="host.canRemove"
                  type="button"
                  class="remote-text-link remote-text-link-danger"
                  :disabled="host.removeDisabled"
                  :title="host.removeDisabled ? t('peers.cannotRemoveActive') : undefined"
                  @click="startRemove(host)"
                >
                  {{ t("peers.removeShort") }}
                </button>
              </div>
            </td>
          </tr>
        </tbody>
      </table>
      <p v-if="hostActionError" class="field-error" role="alert">{{ hostActionError }}</p>
    </div>
  </SettingsCard>

  <AppDialog
    :open="Boolean(renamingHost)"
    :title="renamingHost ? t('peers.rename', { name: renamingHost.label }) : ''"
    :busy="renaming"
    @close="closeRename"
  >
    <form class="setup-form" novalidate @submit.prevent="commitRename">
      <div class="setup-field">
        <label for="rename-peer-input">{{ t("peers.name") }}</label>
        <AppInput
          id="rename-peer-input"
          v-model="renameDraft"
          :disabled="renaming"
          :invalid="Boolean(renameError)"
          :clear-label="t('remoteAccess.clear')"
          autocomplete="off"
          @input="renameError = null"
        />
        <p v-if="renameError" class="field-error" role="alert">
          {{ translateMessage(renameError) }}
        </p>
      </div>
      <footer class="dialog-actions">
        <AppButton variant="secondary" :disabled="renaming" @click="closeRename">
          {{ t("common.cancel") }}
        </AppButton>
        <AppButton
          type="submit"
          variant="primary"
          :loading="renaming"
          :loading-label="t('settings.saving')"
        >
          {{ t("peers.save") }}
        </AppButton>
      </footer>
    </form>
  </AppDialog>

  <AppDialog
    :open="Boolean(removingHost)"
    :title="removingHost ? t('peers.remove', { name: removingHost.label }) : ''"
    :busy="removingBusy"
    @close="closeRemove"
  >
    <div class="setup-form">
      <p>{{ removingHost ? t("peers.deleteConfirm", { name: removingHost.label }) : "" }}</p>
      <p v-if="removeError" class="field-error" role="alert">{{ removeError }}</p>
      <footer class="dialog-actions">
        <AppButton variant="secondary" :disabled="removingBusy" @click="closeRemove">
          {{ t("common.cancel") }}
        </AppButton>
        <AppButton
          variant="warning"
          :loading="removingBusy"
          :loading-label="t('forms.deleting')"
          @click="confirmRemove"
        >
          {{ t("peers.removeShort") }}
        </AppButton>
      </footer>
    </div>
  </AppDialog>

  <AppDialog
    :open="clientAddOpen"
    :title="t('peers.add')"
    :busy="clientAddBusy"
    @close="closeClientAdd"
  >
    <form class="setup-form" novalidate @submit.prevent="submitClientAdd">
      <div class="setup-field">
        <label for="client-add-host-input">{{ t("peers.clientAddInputLabel") }}</label>
        <AppInput
          id="client-add-host-input"
          v-model="clientAddInput"
          :placeholder="t('peers.clientAddInputPlaceholder')"
          :disabled="clientAddBusy"
          :invalid="Boolean(clientAddError)"
          :clear-label="t('remoteAccess.clear')"
          autocomplete="off"
          autocapitalize="off"
          spellcheck="false"
          @input="clientAddError = null"
        />
        <p class="remote-hosts-description">
          {{
            androidInline
              ? t("peers.clientAddAndroidHint", {
                  gateOrigin: shellInfo?.gateOrigin || defaultGateOriginPlaceholder,
                })
              : t("peers.clientAddWebHint")
          }}
        </p>
      </div>
      <div class="setup-field">
        <label for="client-add-host-label">{{ t("peers.optionalName") }}</label>
        <AppInput
          id="client-add-host-label"
          v-model="clientAddLabel"
          :disabled="clientAddBusy"
          :clear-label="t('remoteAccess.clear')"
          autocomplete="off"
        />
      </div>
      <p v-if="clientAddError" class="field-error" role="alert">{{ clientAddError }}</p>
      <footer class="dialog-actions">
        <AppButton variant="secondary" :disabled="clientAddBusy" @click="closeClientAdd">
          {{ t("common.cancel") }}
        </AppButton>
        <AppButton
          type="submit"
          variant="primary"
          :loading="clientAddBusy"
          :loading-label="t('remote.connectingInstance')"
        >
          {{ t("peers.saveAndConnect") }}
        </AppButton>
      </footer>
    </form>
  </AppDialog>
</template>

<script setup lang="ts">
  import { computed, onScopeDispose, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";
  import { useRouter } from "vue-router";

  import AppButton from "@/components/AppButton.vue";
  import AppDialog from "@/components/AppDialog.vue";
  import AppIcon from "@/components/AppIcon.vue";
  import AppInput from "@/components/AppInput.vue";
  import AppLoading from "@/components/AppLoading.vue";
  import { useDesktopPeerSwitcher } from "@/domains/remote/desktopPeerSwitcher";
  import { buildAuthorizedTarget, verifyRemoteAccess } from "@/domains/remote/remoteNavigation";
  import {
    normalizeHttpsGateOrigin,
    parseClientHostInput,
  } from "@/domains/settings/remoteHostValidation";
  import SettingsCard from "@/domains/settings/SettingsCard.vue";
  import { translateMessage, type MessageDescriptor } from "@/i18n";
  import { describeApiError } from "@/services/api";
  import {
    addAndroidHost,
    canManageAndroidHostsInline,
    canOpenAndroidServerSwitcher,
    getAndroidShellInfo,
    isAndroidShell,
    openAndroidHostManager,
    removeAndroidHost,
    renameAndroidHost,
    selectAndroidHost,
    setAndroidGateOrigin,
    type AndroidShellInfo,
  } from "@/services/capacitorShell";
  import { activePeer, useRemoteContext } from "@/services/remoteContext";
  import {
    listPeerDirectory,
    renamePeer,
    type RemotePeerTargetView,
  } from "@/services/remotePeersApi";
  import { useToastsStore } from "@/stores/toasts";

  interface UnifiedHostRow {
    id: string;
    label: string;
    mode: "lan" | "gate";
    address: string;
    isCurrent: boolean;
    canSwitch: boolean;
    canRename: boolean;
    canRemove: boolean;
    removeDisabled: boolean;
    source: "local-peer" | "android" | "web-gate" | "web-lan";
    peer?: RemotePeerTargetView;
    instanceId?: string;
  }

  defineProps<{ sectionId: string }>();
  const { t } = useI18n();
  const router = useRouter();
  const remote = useRemoteContext();
  const peerSwitcher = useDesktopPeerSwitcher();
  const toasts = useToastsStore();

  const isLocalHostManager = computed(() => peerSwitcher.available.value);
  const androidShellMode = computed(() => !isLocalHostManager.value && isAndroidShell());
  const androidInline = computed(() => !isLocalHostManager.value && canManageAndroidHostsInline());
  const shellInfo = ref<AndroidShellInfo | null>(getAndroidShellInfo());
  const defaultGateOriginPlaceholder = computed(
    () => shellInfo.value?.defaultGateOrigin || "https://conflua.preflite.cn",
  );

  const gateOriginInput = ref("");
  const gateOriginError = ref<string | null>(null);
  const gateOriginBusy = ref(false);

  const targets = ref<RemotePeerTargetView[]>([]);
  const loading = ref(false);
  const loadError = ref<MessageDescriptor | null>(null);
  const hostActionError = ref<string | null>(null);
  const switchingHostId = ref<string | null>(null);

  const renamingHost = ref<UnifiedHostRow | null>(null);
  const renameDraft = ref("");
  const renaming = ref(false);
  const renameError = ref<MessageDescriptor | null>(null);

  const removingHost = ref<UnifiedHostRow | null>(null);
  const removingBusy = ref(false);
  const removeError = ref<string | null>(null);

  const clientAddOpen = ref(false);
  const clientAddInput = ref("");
  const clientAddLabel = ref("");
  const clientAddBusy = ref(false);
  const clientAddError = ref<string | null>(null);

  let activeRequest: AbortController | undefined;

  function syncGateOriginDraft(): void {
    if (androidInline.value) {
      gateOriginInput.value =
        shellInfo.value?.gateOrigin || shellInfo.value?.defaultGateOrigin || "";
      return;
    }
    if (remote.accessMode.value === "gate" && typeof window !== "undefined") {
      gateOriginInput.value = window.location.origin;
    } else {
      gateOriginInput.value = "";
    }
  }

  watch([androidInline, () => remote.accessMode.value], syncGateOriginDraft, { immediate: true });

  const canResetDefaultGateOrigin = computed(() => {
    const current = shellInfo.value?.gateOrigin;
    const fallback = shellInfo.value?.defaultGateOrigin;
    return Boolean(androidInline.value && current && fallback && current !== fallback);
  });

  function formatPeerAddress(peer: RemotePeerTargetView): string {
    if (peer.mode === "gate" && peer.instanceId) {
      return `${peer.baseUrl} · ${peer.instanceId}`;
    }
    return peer.baseUrl;
  }

  const unifiedHosts = computed<UnifiedHostRow[]>(() => {
    if (isLocalHostManager.value) {
      return targets.value.map((peer) => ({
        id: peer.targetId,
        label: peer.label,
        mode: peer.mode,
        address: formatPeerAddress(peer),
        isCurrent: peer.targetId === activePeer.value?.targetId,
        canSwitch: false,
        canRename: true,
        canRemove: true,
        removeDisabled: false,
        source: "local-peer",
        peer,
      }));
    }

    if (androidInline.value) {
      const info = shellInfo.value;
      const activeId = info?.activeHost?.id;
      const items = info?.hosts ?? (info?.activeHost ? [info.activeHost] : []);
      return items.map((item) => {
        const isCurrent = item.id === activeId;
        return {
          id: item.id,
          label: item.label,
          mode: item.mode,
          address:
            item.mode === "gate" && item.instanceId
              ? `${item.origin} · ${item.instanceId}`
              : item.origin,
          isCurrent,
          canSwitch: !isCurrent,
          canRename: true,
          canRemove: true,
          removeDisabled: isCurrent,
          source: "android",
          instanceId: item.instanceId,
        };
      });
    }

    if (androidShellMode.value) {
      const active = shellInfo.value?.activeHost;
      if (!active) {
        return [];
      }
      return [
        {
          id: active.id,
          label: active.label,
          mode: active.mode,
          address:
            active.mode === "gate" && active.instanceId
              ? `${active.origin} · ${active.instanceId}`
              : active.origin,
          isCurrent: true,
          canSwitch: false,
          canRename: false,
          canRemove: false,
          removeDisabled: true,
          source: "android",
          instanceId: active.instanceId,
        },
      ];
    }

    const origin = typeof window !== "undefined" ? window.location.origin : "";
    if (remote.accessMode.value === "gate") {
      const records = remote.knownInstances.value;
      return records.map((item) => {
        const isCurrent = item.instanceId === remote.instanceId.value;
        return {
          id: item.instanceId,
          label: item.label || item.instanceId,
          mode: "gate",
          address: origin ? `${origin} · ${item.instanceId}` : item.instanceId,
          isCurrent,
          canSwitch: !isCurrent,
          canRename: true,
          canRemove: true,
          removeDisabled: isCurrent,
          source: "web-gate",
          instanceId: item.instanceId,
        };
      });
    }

    const lanLabel =
      remote.lanLabel.value ||
      (typeof window !== "undefined" ? window.location.hostname : "") ||
      t("remoteAccess.lanTitle");
    return [
      {
        id: remote.instanceId.value || "lan-current",
        label: lanLabel,
        mode: "lan",
        address: origin,
        isCurrent: true,
        canSwitch: false,
        canRename: false,
        canRemove: false,
        removeDisabled: true,
        source: "web-lan",
      },
    ];
  });

  function applyShellInfo(next?: AndroidShellInfo | null): void {
    shellInfo.value = next ?? getAndroidShellInfo();
    syncGateOriginDraft();
  }

  function mapAndroidError(code: string | undefined): string {
    if (code === "cannot_remove_active") {
      return t("peers.cannotRemoveActive");
    }
    return t("peers.failed");
  }

  function saveOrNavigateGateOrigin(connectNow: boolean): void {
    gateOriginError.value = null;
    const normalized = normalizeHttpsGateOrigin(gateOriginInput.value);
    if (!normalized) {
      gateOriginError.value = t("peers.invalidHttpsGateOrigin");
      return;
    }
    if (androidInline.value) {
      gateOriginBusy.value = true;
      try {
        const result = setAndroidGateOrigin(normalized, connectNow);
        if (!result.ok) {
          gateOriginError.value = mapAndroidError(result.error);
          return;
        }
        applyShellInfo(result.shellInfo);
        toasts.success({ key: "peers.gateOriginSaved" });
      } finally {
        gateOriginBusy.value = false;
      }
      return;
    }
    if (typeof window !== "undefined") {
      if (normalized === window.location.origin) {
        toasts.success({ key: "peers.gateOriginSaved" });
        return;
      }
      window.location.assign(normalized);
    }
  }

  function resetDefaultGateOrigin(): void {
    gateOriginError.value = null;
    gateOriginBusy.value = true;
    try {
      const result = setAndroidGateOrigin("", false);
      if (!result.ok) {
        gateOriginError.value = mapAndroidError(result.error);
        return;
      }
      applyShellInfo(result.shellInfo);
      toasts.success({ key: "peers.gateOriginRestored" });
    } finally {
      gateOriginBusy.value = false;
    }
  }

  async function loadPeers(): Promise<void> {
    if (!isLocalHostManager.value) {
      targets.value = [];
      if (androidShellMode.value) {
        applyShellInfo();
      }
      return;
    }
    activeRequest?.abort();
    const controller = new AbortController();
    activeRequest = controller;
    loading.value = true;
    loadError.value = null;
    try {
      const directory = await listPeerDirectory(controller.signal);
      if (!controller.signal.aborted) {
        targets.value = directory.targets;
        peerSwitcher.localLabel.value = directory.localLabel;
      }
    } catch (caught) {
      if (!controller.signal.aborted) {
        loadError.value = describeApiError(caught, "peers.failed");
      }
    } finally {
      if (activeRequest === controller) {
        loading.value = false;
      }
    }
  }

  function openAddHost(): void {
    if (isLocalHostManager.value) {
      peerSwitcher.managing.value = true;
      return;
    }
    clientAddInput.value = "";
    clientAddLabel.value = "";
    clientAddError.value = null;
    clientAddOpen.value = true;
  }

  function closeClientAdd(): void {
    if (clientAddBusy.value) {
      return;
    }
    clientAddOpen.value = false;
    clientAddError.value = null;
  }

  async function switchWebGateInstance(instanceId: string, label?: string): Promise<void> {
    switchingHostId.value = instanceId;
    hostActionError.value = null;
    try {
      remote.enableRemoteMode(instanceId);
      remote.selectInstance(instanceId, label);
      const access = await verifyRemoteAccess(instanceId);
      if (access === "authorized") {
        await router.push(buildAuthorizedTarget(instanceId));
      } else {
        await router.push({
          name: "remote-pair",
          query: { instance: instanceId },
        });
      }
    } finally {
      switchingHostId.value = null;
    }
  }

  async function switchToHost(host: UnifiedHostRow): Promise<void> {
    hostActionError.value = null;
    if (host.source === "android") {
      switchingHostId.value = host.id;
      try {
        const result = selectAndroidHost(host.id);
        if (!result.ok) {
          hostActionError.value = mapAndroidError(result.error);
          return;
        }
        applyShellInfo(result.shellInfo);
      } finally {
        switchingHostId.value = null;
      }
      return;
    }
    if (host.source === "web-gate" && host.instanceId) {
      await switchWebGateInstance(host.instanceId, host.label);
    }
  }

  async function submitClientAdd(): Promise<void> {
    if (clientAddBusy.value) {
      return;
    }
    clientAddError.value = null;
    const raw = clientAddInput.value.trim();
    const label = clientAddLabel.value.trim();
    const parsed = parseClientHostInput(raw);
    if (!parsed) {
      clientAddError.value = t("peers.clientAddInvalid");
      return;
    }

    if (androidInline.value) {
      clientAddBusy.value = true;
      try {
        const result = addAndroidHost(raw, label, true);
        if (!result.ok) {
          clientAddError.value = mapAndroidError(result.error);
          return;
        }
        applyShellInfo(result.shellInfo);
        clientAddOpen.value = false;
      } finally {
        clientAddBusy.value = false;
      }
      return;
    }

    clientAddBusy.value = true;
    try {
      if (parsed.kind === "lan") {
        if (typeof window !== "undefined") {
          window.location.assign(parsed.url);
        }
        return;
      }
      if (parsed.kind === "gate-link") {
        if (typeof window !== "undefined" && parsed.origin !== window.location.origin) {
          window.location.assign(parsed.url);
          return;
        }
        clientAddOpen.value = false;
        await switchWebGateInstance(parsed.instanceId, label || undefined);
        return;
      }
      if (remote.accessMode.value === "gate") {
        clientAddOpen.value = false;
        await switchWebGateInstance(parsed.instanceId, label || undefined);
        return;
      }
      const fallbackOrigin = normalizeHttpsGateOrigin(gateOriginInput.value);
      if (fallbackOrigin && typeof window !== "undefined") {
        window.location.assign(
          `${fallbackOrigin}/remote/pair?instance=${encodeURIComponent(parsed.instanceId)}`,
        );
        return;
      }
      clientAddError.value = t("peers.clientAddNeedsGateOrigin");
    } finally {
      clientAddBusy.value = false;
    }
  }

  function startRename(host: UnifiedHostRow): void {
    renamingHost.value = host;
    renameDraft.value = host.label;
    renameError.value = null;
  }

  function closeRename(): void {
    if (renaming.value) {
      return;
    }
    renamingHost.value = null;
    renameError.value = null;
  }

  async function commitRename(): Promise<void> {
    const target = renamingHost.value;
    if (!target || renaming.value) {
      return;
    }
    const nextLabel = renameDraft.value.trim();
    if (!nextLabel) {
      renameError.value = { key: "peers.requiredName" };
      return;
    }
    if (nextLabel === target.label) {
      closeRename();
      return;
    }
    renaming.value = true;
    renameError.value = null;
    try {
      if (target.source === "local-peer" && target.peer) {
        const updated = await renamePeer(target.peer.targetId, nextLabel);
        targets.value = targets.value.map((item) =>
          item.targetId === updated.targetId ? updated : item,
        );
        peerSwitcher.notifyPeersChanged();
      } else if (target.source === "android") {
        const result = renameAndroidHost(target.id, nextLabel);
        if (!result.ok) {
          renameError.value = { key: "peers.failed" };
          return;
        }
        applyShellInfo(result.shellInfo);
      } else if (target.source === "web-gate" && target.instanceId) {
        remote.rememberInstance(target.instanceId, nextLabel);
      }
      renamingHost.value = null;
      toasts.success({ key: "peers.renamed" });
    } catch (caught) {
      renameError.value = describeApiError(caught, "peers.failed");
    } finally {
      renaming.value = false;
    }
  }

  function startRemove(host: UnifiedHostRow): void {
    if (host.removeDisabled) {
      return;
    }
    if (host.source === "local-peer" && host.peer) {
      peerSwitcher.removing.value = host.peer;
      return;
    }
    removingHost.value = host;
    removeError.value = null;
  }

  function closeRemove(): void {
    if (removingBusy.value) {
      return;
    }
    removingHost.value = null;
    removeError.value = null;
  }

  function confirmRemove(): void {
    const target = removingHost.value;
    if (!target || removingBusy.value) {
      return;
    }
    removingBusy.value = true;
    removeError.value = null;
    try {
      if (target.source === "android") {
        const result = removeAndroidHost(target.id);
        if (!result.ok) {
          removeError.value = mapAndroidError(result.error);
          return;
        }
        applyShellInfo(result.shellInfo);
      } else if (target.source === "web-gate" && target.instanceId) {
        remote.forgetInstance(target.instanceId);
      }
      removingHost.value = null;
    } finally {
      removingBusy.value = false;
    }
  }

  watch(
    [isLocalHostManager, () => peerSwitcher.peersRevision.value],
    () => {
      void loadPeers();
    },
    { immediate: true },
  );

  onScopeDispose(() => {
    activeRequest?.abort();
  });
</script>

<style scoped>
  .gate-origin-body {
    display: grid;
    gap: 10px;
  }
  .gate-origin-form {
    display: grid;
    gap: 6px;
    max-width: 42rem;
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
  .gate-origin-actions {
    display: inline-flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }
  .hosts-count-badge {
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
  .remote-hosts-body {
    display: grid;
    gap: 10px;
  }
  .remote-hosts-description,
  .remote-hosts-empty {
    margin: 0;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  .remote-hosts-error {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }
  .remote-hosts-error .field-error {
    margin: 0;
  }
  .remote-hosts-table {
    width: 100%;
    border-collapse: collapse;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  .remote-hosts-table th,
  .remote-hosts-table td {
    padding: 9px 8px;
    text-align: left;
    vertical-align: middle;
  }
  .remote-hosts-table th:first-child,
  .remote-hosts-table td:first-child {
    padding-inline-start: 0;
  }
  .remote-hosts-table th:last-child,
  .remote-hosts-table td:last-child {
    padding-inline-end: 0;
  }
  .remote-hosts-table th {
    color: hsl(var(--muted-foreground));
    font-weight: 400;
  }
  .remote-hosts-table tbody tr {
    border-top: 1px solid hsl(var(--border));
  }
  .remote-hosts-table tbody tr:hover {
    background: hsl(var(--muted) / 0.45);
  }
  .remote-host-name-cell {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }
  .remote-host-name {
    font-weight: 500;
    color: hsl(var(--foreground));
    overflow-wrap: anywhere;
  }
  .remote-host-address {
    color: hsl(var(--muted-foreground));
    font-family: ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;
    overflow-wrap: anywhere;
  }
  .host-mode-badge {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 44px;
    padding: 1px 6px;
    border-radius: 4px;
    background: hsl(var(--primary) / 0.1);
    color: hsl(var(--primary));
    font-size: var(--font-size-micro);
    line-height: var(--line-height-micro);
    font-weight: 500;
    white-space: nowrap;
  }
  .host-current-badge {
    display: inline-flex;
    align-items: center;
    padding: 1px 5px;
    border-radius: 4px;
    background: hsl(var(--primary) / 0.14);
    color: hsl(var(--primary));
    font-size: var(--font-size-micro);
    line-height: var(--line-height-micro);
    font-weight: 500;
    white-space: nowrap;
  }
  .host-status-badge {
    display: inline-flex;
    align-items: center;
    padding: 1px 6px;
    border-radius: 4px;
    background: hsl(var(--muted));
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-micro);
    line-height: var(--line-height-micro);
    font-weight: 500;
    white-space: nowrap;
  }
  .host-status-badge[data-status="authorized"] {
    background: hsl(var(--success) / 0.14);
    color: hsl(var(--success));
  }
  .host-status-badge[data-status="revoked"] {
    background: hsl(var(--warning) / 0.16);
    color: hsl(var(--warning));
  }
  .remote-hosts-actions-col {
    text-align: right !important;
    white-space: nowrap;
  }
  .remote-host-row-actions {
    display: inline-flex;
    align-items: center;
    justify-content: flex-end;
    gap: 10px;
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
    cursor: pointer;
    white-space: nowrap;
  }
  .remote-text-link:hover:not(:disabled) {
    background: hsl(var(--primary) / 0.1);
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
  @media (max-width: 720px) {
    .remote-hosts-table,
    .remote-hosts-table tbody {
      display: block;
      width: 100%;
    }
    .remote-hosts-table thead {
      display: none;
    }
    .remote-hosts-table tbody tr {
      display: grid;
      grid-template-columns: minmax(0, 1fr) auto;
      gap: 6px 12px;
      padding: 12px 0;
    }
    .remote-hosts-table td {
      display: block;
      padding: 0;
    }
    .remote-hosts-table td:nth-child(1) {
      grid-column: 1;
      display: flex;
    }
    .remote-hosts-table td:nth-child(2) {
      grid-column: 2;
      justify-self: end;
    }
    .remote-hosts-table td[data-label] {
      grid-column: 1 / -1;
    }
    .remote-hosts-table td[data-label]::before {
      content: attr(data-label) ": ";
      color: hsl(var(--muted-foreground));
    }
    .remote-hosts-actions-col {
      grid-column: 1 / -1;
      text-align: left !important;
      padding-top: 2px;
    }
    .remote-host-row-actions {
      justify-content: flex-start;
      gap: 14px;
    }
  }
</style>
