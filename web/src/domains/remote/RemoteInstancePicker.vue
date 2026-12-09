<template>
  <div class="remote-picker-body" :class="{ 'is-dialog': mode === 'dialog' }">
    <div v-if="errorBanner" class="remote-alert" role="alert">
      <span>{{ errorBanner }}</span>
    </div>

    <div class="remote-section remote-section-known">
      <h2 class="remote-section-title">{{ t("remote.knownInstances") }}</h2>
      <ul v-if="remote.knownInstances.value.length" class="remote-instance-list">
        <li
          v-for="item in remote.knownInstances.value"
          :key="item.instanceId"
          class="remote-instance-item"
          :class="{ 'is-current': isCurrentInstance(item.instanceId) }"
        >
          <button
            type="button"
            class="remote-instance-select"
            :disabled="connecting"
            @click="connectTo(item.instanceId)"
          >
            <span class="remote-instance-main">
              <span class="remote-instance-name">{{ item.label || item.instanceId }}</span>
              <span v-if="item.label" class="remote-instance-code">{{ item.instanceId }}</span>
            </span>
            <span class="remote-instance-meta">
              {{ t("remote.lastUsed", { time: formatDateTime(item.lastUsedAt) }) }}
            </span>
          </button>
          <DropdownMenuRoot :modal="false">
            <DropdownMenuTrigger as-child>
              <button
                type="button"
                class="icon-button remote-instance-more"
                :aria-label="t('peers.manageDevice', { name: item.label || item.instanceId })"
                :title="t('peers.manageDevice', { name: item.label || item.instanceId })"
                :disabled="connecting"
                @click.stop
              >
                <AppIcon name="more" />
              </button>
            </DropdownMenuTrigger>
            <DropdownMenuPortal>
              <DropdownMenuContent
                class="room-switcher-menu"
                :aria-label="t('peers.manageDevice', { name: item.label || item.instanceId })"
                side="bottom"
                align="end"
                :side-offset="4"
                :collision-padding="12"
              >
                <DropdownMenuItem class="room-menu-action" @select="startRename(item)">
                  <AppIcon name="edit" />{{ t("peers.renameShort") }}
                </DropdownMenuItem>
                <DropdownMenuItem
                  class="room-menu-action room-menu-danger"
                  :disabled="mode === 'dialog' && isCurrentInstance(item.instanceId)"
                  @select="startRemove(item)"
                >
                  <AppIcon name="trash" />{{ t("peers.removeShort") }}
                </DropdownMenuItem>
              </DropdownMenuContent>
            </DropdownMenuPortal>
          </DropdownMenuRoot>
        </li>
      </ul>
      <p v-else class="remote-empty">{{ t("remote.noKnownInstances") }}</p>
    </div>

    <form class="remote-form" @submit.prevent="connectManual">
      <label class="remote-field-label" :for="inputId">
        {{ mode === "dialog" ? t("remote.connectOtherInstance") : t("remote.instanceIdLabel") }}
      </label>
      <div class="remote-input-row">
        <AppInput
          :id="inputId"
          v-model="manualInput"
          :clear-label="t('remote.clearInstanceId')"
          :placeholder="t('remote.instanceIdPlaceholder')"
          :invalid="Boolean(validationError)"
          :disabled="connecting"
          autocomplete="off"
          autocapitalize="off"
          spellcheck="false"
          @input="validationError = undefined"
        />
        <AppButton
          type="submit"
          :loading="connecting"
          :loading-label="t('remote.connectingInstance')"
        >
          {{ t("remote.connectInstance") }}
        </AppButton>
      </div>
      <p v-if="validationError" class="remote-field-error" role="alert">
        {{ validationError }}
      </p>
      <p v-else class="remote-field-hint">{{ t("remote.instanceIdHint") }}</p>
    </form>
  </div>

  <AppDialog
    :open="Boolean(renamingItem)"
    :title="
      renamingItem ? t('peers.rename', { name: renamingItem.label || renamingItem.instanceId }) : ''
    "
    :busy="false"
    @close="closeRename"
  >
    <form class="setup-form" novalidate @submit.prevent="commitRename">
      <div class="setup-field">
        <label for="remote-picker-rename-input">{{ t("peers.name") }}</label>
        <AppInput
          id="remote-picker-rename-input"
          v-model="renameDraft"
          :invalid="Boolean(renameError)"
          :clear-label="t('remoteAccess.clear')"
          autocomplete="off"
          @input="renameError = undefined"
        />
        <p v-if="renameError" class="field-error" role="alert">{{ renameError }}</p>
      </div>
      <footer class="dialog-actions">
        <AppButton variant="secondary" @click="closeRename">
          {{ t("common.cancel") }}
        </AppButton>
        <AppButton type="submit" variant="primary">
          {{ t("peers.save") }}
        </AppButton>
      </footer>
    </form>
  </AppDialog>

  <AppDialog
    :open="Boolean(removingItem)"
    :title="
      removingItem ? t('peers.remove', { name: removingItem.label || removingItem.instanceId }) : ''
    "
    :busy="false"
    @close="closeRemove"
  >
    <div class="setup-form">
      <p>
        {{
          removingItem
            ? t("peers.deleteConfirm", { name: removingItem.label || removingItem.instanceId })
            : ""
        }}
      </p>
      <footer class="dialog-actions">
        <AppButton variant="secondary" @click="closeRemove">
          {{ t("common.cancel") }}
        </AppButton>
        <AppButton variant="warning" @click="confirmRemove">
          {{ t("peers.removeShort") }}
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
  import { useRoute, useRouter } from "vue-router";

  import AppButton from "@/components/AppButton.vue";
  import AppDialog from "@/components/AppDialog.vue";
  import AppIcon from "@/components/AppIcon.vue";
  import AppInput from "@/components/AppInput.vue";
  import { extractGateInstanceId } from "@/domains/remote/desktopPeerAddress";
  import {
    buildAuthorizedTarget,
    sanitizeRedirectTarget,
    verifyRemoteAccess,
  } from "@/domains/remote/remoteNavigation";
  import { useRemoteContext, type RemoteInstanceRecord } from "@/services/remoteContext";
  import { useToastsStore } from "@/stores/toasts";
  import { formatDateTime } from "@/utils/time";

  const props = withDefaults(
    defineProps<{
      mode?: "page" | "dialog";
    }>(),
    { mode: "page" },
  );
  const emit = defineEmits<{
    close: [];
    busyChange: [busy: boolean];
  }>();

  const { t } = useI18n();
  const route = useRoute();
  const router = useRouter();
  const remote = useRemoteContext();
  const toasts = useToastsStore();

  const inputId = computed(() =>
    props.mode === "dialog" ? "remote-dialog-instance-id" : "remote-instance-id",
  );
  const manualInput = ref(
    props.mode === "dialog"
      ? ""
      : typeof route.query.instance === "string"
        ? route.query.instance
        : (remote.instanceId.value ?? ""),
  );
  const validationError = ref<string>();
  const connecting = ref(false);
  const renamingItem = ref<RemoteInstanceRecord | null>(null);
  const renameDraft = ref("");
  const renameError = ref<string>();
  const removingItem = ref<RemoteInstanceRecord | null>(null);
  let activeController: AbortController | undefined;

  watch(connecting, (value) => {
    emit("busyChange", value);
  });

  const errorBanner = computed(() => {
    const code =
      (props.mode === "page" && typeof route.query.error === "string"
        ? route.query.error
        : undefined) ?? remote.lastErrorCode.value;
    if (!code) {
      return undefined;
    }
    return code === "invalid_instance_routing" ? t("errors.invalid_instance_routing") : undefined;
  });

  function isCurrentInstance(instanceId: string): boolean {
    return instanceId === remote.instanceId.value;
  }

  async function connectTo(rawId: string): Promise<void> {
    const normalized = extractGateInstanceId(rawId);
    if (!normalized) {
      validationError.value = t("remote.instanceIdInvalid");
      return;
    }
    validationError.value = undefined;
    if (
      props.mode === "dialog" &&
      normalized === remote.instanceId.value &&
      remote.authState.value === "authorized"
    ) {
      emit("close");
      return;
    }

    activeController?.abort();
    const controller = new AbortController();
    activeController = controller;
    connecting.value = true;
    try {
      remote.enableRemoteMode(normalized);
      remote.selectInstance(normalized);
      const access = await verifyRemoteAccess(normalized, controller.signal);
      if (controller.signal.aborted) {
        return;
      }
      const redirect =
        props.mode === "page" ? sanitizeRedirectTarget(route.query.redirect) : undefined;
      if (access === "authorized") {
        await router.push(buildAuthorizedTarget(normalized, redirect));
      } else {
        await router.push({
          name: "remote-pair",
          query: {
            instance: normalized,
            ...(redirect ? { redirect } : {}),
          },
        });
      }
      emit("close");
    } finally {
      if (activeController === controller) {
        activeController = undefined;
        connecting.value = false;
      }
    }
  }

  function connectManual(): void {
    void connectTo(manualInput.value);
  }

  function startRename(item: RemoteInstanceRecord): void {
    renamingItem.value = item;
    renameDraft.value = item.label || item.instanceId;
    renameError.value = undefined;
  }

  function closeRename(): void {
    renamingItem.value = null;
    renameError.value = undefined;
  }

  function commitRename(): void {
    const target = renamingItem.value;
    if (!target) {
      return;
    }
    const nextLabel = renameDraft.value.trim();
    if (!nextLabel) {
      renameError.value = t("peers.requiredName");
      return;
    }
    remote.rememberInstance(target.instanceId, nextLabel);
    renamingItem.value = null;
    renameError.value = undefined;
    toasts.success({ key: "peers.renamed" });
  }

  function startRemove(item: RemoteInstanceRecord): void {
    if (props.mode === "dialog" && isCurrentInstance(item.instanceId)) {
      return;
    }
    removingItem.value = item;
  }

  function closeRemove(): void {
    removingItem.value = null;
  }

  function confirmRemove(): void {
    const target = removingItem.value;
    if (!target) {
      return;
    }
    remote.forgetInstance(target.instanceId);
    removingItem.value = null;
  }

  onBeforeUnmount(() => {
    activeController?.abort();
    activeController = undefined;
  });
</script>

<style scoped>
  .remote-picker-body {
    display: flex;
    flex-direction: column;
    gap: 20px;
  }
  .remote-picker-body:not(.is-dialog) .remote-form {
    order: 1;
  }
  .remote-picker-body:not(.is-dialog) .remote-section-known {
    order: 2;
  }
  .remote-picker-body.is-dialog {
    gap: 16px;
  }
  .remote-alert {
    padding: 10px 12px;
    border: 1px solid hsl(var(--destructive) / 0.3);
    border-radius: 6px;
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
  .remote-field-hint {
    margin: 0;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    color: hsl(var(--muted-foreground));
  }
  .remote-field-error {
    margin: 0;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    color: hsl(var(--destructive));
  }
  .remote-section {
    display: grid;
    gap: 10px;
  }
  .remote-section-title {
    margin: 0;
    font-size: var(--font-size-body);
    font-weight: 600;
  }
  .remote-instance-list {
    display: grid;
    gap: 8px;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .remote-instance-item {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 4px 6px 4px 4px;
    border: 1px solid hsl(var(--border));
    border-radius: 6px;
    background: hsl(var(--background));
    transition:
      border-color 150ms,
      background 150ms;
  }
  .remote-instance-item:hover {
    border-color: hsl(var(--muted-foreground) / 0.45);
  }
  .remote-instance-item.is-current {
    border-color: hsl(var(--primary) / 0.55);
    background: var(--selection-background);
  }
  .remote-instance-select {
    display: grid;
    gap: 2px;
    flex: 1 1 auto;
    min-width: 0;
    min-height: 44px;
    padding: 6px 8px;
    text-align: left;
    cursor: pointer;
  }
  .remote-instance-main {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
  }
  .remote-instance-name {
    font-weight: 500;
    overflow-wrap: anywhere;
  }
  .remote-instance-code {
    padding: 1px 6px;
    border-radius: 4px;
    background: hsl(var(--muted));
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
  }
  .remote-instance-meta {
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    color: hsl(var(--muted-foreground));
  }
  .remote-instance-more {
    flex: none;
    width: 32px;
    height: 32px;
    color: hsl(var(--muted-foreground));
  }
  .remote-instance-more :deep(svg) {
    width: 16px;
    height: 16px;
  }
  .remote-empty {
    margin: 0;
    color: hsl(var(--muted-foreground));
  }
  @media (max-width: 520px) {
    .remote-input-row {
      flex-direction: column;
    }
  }
</style>
