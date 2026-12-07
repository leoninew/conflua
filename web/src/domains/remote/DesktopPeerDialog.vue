<template>
  <AppDialog open :busy="mutating" :title="dialogTitle" @close="emit('close')">
    <form v-if="action" class="peer-form" novalidate @submit.prevent="save">
      <template v-if="action === 'add'">
        <AppSelect
          id="peer-mode"
          v-model="mode"
          :disabled="busy"
          :label="t('peers.connection')"
          :placeholder="t('peers.connection')"
          :options="modes"
        />
        <label
          >{{ t("peers.address")
          }}<AppInput
            v-model="address"
            :disabled="busy"
            :invalid="submitted && !validAddress"
            :clear-label="t('remoteAccess.clear')"
            :placeholder="
              mode === 'gate' ? 'https://gate.example.com' : 'http://192.168.1.10:8000'
            "
        /></label>
        <p v-if="submitted && !validAddress" role="alert">{{ t("peers.invalidAddress") }}</p>
        <label v-if="mode === 'gate'"
          >{{ t("remote.instanceIdLabel")
          }}<AppInput
            v-model="instance"
            :disabled="busy"
            :invalid="submitted && !validInstance"
            :clear-label="t('remote.clearInstanceId')"
        /></label>
        <p v-if="submitted && !validInstance" role="alert">{{ t("remote.instanceIdInvalid") }}</p>
      </template>
      <label v-if="action !== 'delete'"
        >{{ action === "add" ? t("peers.optionalName") : t("peers.name")
        }}<AppInput
          v-model="label"
          :disabled="busy"
          :invalid="submitted && action === 'rename' && !label.trim()"
          :clear-label="t('remoteAccess.clear')"
      /></label>
      <p v-if="submitted && action === 'rename' && !label.trim()" role="alert">
        {{ t("peers.requiredName") }}
      </p>
      <p v-if="action === 'delete'">{{ t("peers.deleteConfirm", { name: edited?.label }) }}</p>
      <div class="dialog-actions">
        <AppButton variant="secondary" :disabled="mutating" @click="cancel">{{
          t("common.cancel")
        }}</AppButton>
        <AppButton
          type="submit"
          :disabled="busy"
          :variant="action === 'delete' ? 'warning' : 'primary'"
          >{{ t(action === "delete" ? "common.delete" : "peers.save") }}</AppButton
        >
      </div>
    </form>
    <div class="peer-list">
      <AppButton v-if="!action" variant="secondary" :disabled="busy" @click="edit('add')"
        ><template #icon><AppIcon name="plus" /></template>{{ t("peers.add") }}</AppButton
      >
      <article v-for="peer in targets" :key="peer.targetId" class="peer-row">
        <div class="peer-choice">
          <strong>{{ peer.label }}</strong>
          <span class="peer-source">{{ t(`remoteAccess.source.${peer.mode}`) }}</span>
          <small
            >{{ t(`peers.${peer.status}`)
            }}<template v-if="peer.targetId === activePeerId">
              · {{ t("remote.currentBadge") }}</template
            ></small
          >
          <span class="peer-origin">{{ peer.baseUrl }} {{ peer.instanceId }}</span>
        </div>
        <button
          type="button"
          class="icon-button"
          :aria-label="t('peers.rename', { name: peer.label })"
          :disabled="busy"
          @click="edit('rename', peer)"
        >
          <AppIcon name="edit" />
        </button>
        <button
          type="button"
          class="icon-button"
          :aria-label="t('peers.remove', { name: peer.label })"
          :disabled="busy"
          @click="edit('delete', peer)"
        >
          <AppIcon name="trash" />
        </button>
      </article>
    </div>
    <p v-if="busy" role="status">{{ t("common.loading") }}</p>
    <p v-if="error" role="alert">{{ translateMessage(error) }}</p>
    <AppButton v-if="listFailed" variant="secondary" @click="load">{{
      t("common.retry")
    }}</AppButton>
  </AppDialog>
</template>

<script setup lang="ts">
  import { computed, onMounted, onScopeDispose, ref } from "vue";
  import { useI18n } from "vue-i18n";
  import AppButton from "@/components/AppButton.vue";
  import AppDialog from "@/components/AppDialog.vue";
  import AppIcon from "@/components/AppIcon.vue";
  import AppInput from "@/components/AppInput.vue";
  import AppSelect from "@/components/AppSelect.vue";
  import { translateMessage, type MessageDescriptor } from "@/i18n";
  import { describeApiError } from "@/services/api";
  import {
    activePeer,
    activePeerId,
    isValidInstanceId,
    selectDesktopPeer,
  } from "@/services/remoteContext";
  import {
    createPeer,
    deletePeer,
    listPeers,
    renamePeer,
    type RemotePeerTargetView,
  } from "@/services/remotePeersApi";

  const emit = defineEmits<{
    close: [];
    select: [target: RemotePeerTargetView | undefined];
    pair: [target: RemotePeerTargetView];
  }>();
  const { t } = useI18n();
  const targets = ref<RemotePeerTargetView[]>([]);
  const edited = ref<RemotePeerTargetView>();
  const action = ref<"add" | "rename" | "delete" | undefined>("add");
  const modes = [
    { value: "lan", label: "LAN" },
    { value: "gate", label: "Gate" },
  ];
  const mode = ref<RemotePeerTargetView["mode"]>("lan");
  const address = ref("");
  const instance = ref("");
  const label = ref("");
  const submitted = ref(false);
  const busy = ref(false);
  const mutating = ref(false);
  const listFailed = ref(false);
  const error = ref<MessageDescriptor>();
  const controller = new AbortController();
  const { signal } = controller;
  const validInstance = computed(
    () => mode.value !== "gate" || isValidInstanceId(instance.value.trim()),
  );
  const dialogTitle = computed(() => {
    if (action.value === "rename" && edited.value) {
      return t("peers.rename", { name: edited.value.label });
    }
    if (action.value === "delete" && edited.value) {
      return t("peers.remove", { name: edited.value.label });
    }
    return t("peers.add");
  });
  const validAddress = computed(() => {
    try {
      const url = new URL(address.value.trim());
      return (
        /^https?:\/\/[^/?#\\\s@]+\/?$/i.test(address.value.trim()) &&
        (mode.value === "lan" || url.protocol === "https:")
      );
    } catch {
      return false;
    }
  });
  onMounted(load);
  onScopeDispose(() => controller.abort());

  async function load() {
    busy.value = true;
    listFailed.value = false;
    error.value = undefined;
    try {
      targets.value = await listPeers(signal);
    } catch (caught) {
      error.value = describeApiError(caught, "peers.failed");
      listFailed.value = true;
    } finally {
      busy.value = false;
    }
  }
  function edit(next: NonNullable<typeof action.value>, peer?: RemotePeerTargetView) {
    action.value = next;
    edited.value = peer;
    label.value = peer?.label ?? "";
    mode.value = "lan";
    address.value = "";
    instance.value = "";
    submitted.value = false;
    error.value = undefined;
  }
  function cancel() {
    if (action.value === "add") {
      emit("close");
      return;
    }
    action.value = undefined;
  }
  async function save() {
    submitted.value = true;
    if (
      busy.value ||
      (action.value === "add" && (!validAddress.value || !validInstance.value)) ||
      (action.value === "rename" && !label.value.trim())
    ) {
      return;
    }
    mutating.value = busy.value = true;
    error.value = undefined;
    try {
      if (action.value === "add") {
        const peer = await createPeer({
          mode: mode.value,
          baseUrl: address.value.trim(),
          label: label.value.trim(),
          ...(mode.value === "gate" ? { instanceId: instance.value.trim() } : {}),
        });
        if (!signal.aborted) {
          emit("pair", peer);
        }
      } else if (action.value === "rename" && edited.value) {
        const updated = await renamePeer(edited.value.targetId, label.value.trim());
        if (signal.aborted) {
          return;
        }
        targets.value = targets.value.map((peer) =>
          peer.targetId === updated.targetId ? updated : peer,
        );
        if (activePeer.value?.targetId === updated.targetId) {
          selectDesktopPeer({ ...activePeer.value, label: updated.label });
        }
      } else if (action.value === "delete" && edited.value) {
        const id = edited.value.targetId;
        await deletePeer(id);
        if (signal.aborted) {
          return;
        }
        targets.value = targets.value.filter((peer) => peer.targetId !== id);
        if (activePeerId.value === id) {
          emit("select", undefined);
        }
      }
      action.value = undefined;
    } catch (caught) {
      error.value = describeApiError(caught, "peers.failed");
    } finally {
      mutating.value = busy.value = false;
    }
  }
</script>

<style scoped>
  .peer-list,
  .peer-form,
  label {
    display: grid;
    gap: 8px;
  }
  .peer-form {
    margin-bottom: 16px;
  }
  .peer-row {
    display: flex;
    align-items: center;
    gap: 4px;
    border-bottom: 1px solid hsl(var(--border));
    padding-block: 4px;
  }
  .peer-choice {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    text-align: start;
    padding: 6px;
    overflow-wrap: anywhere;
  }
  .peer-source {
    background: hsl(var(--primary) / 0.1);
    color: hsl(var(--primary));
    padding: 1px 5px;
    border-radius: 4px;
    font-size: var(--font-size-caption);
  }
  .peer-origin {
    width: 100%;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
  }
  [role="alert"] {
    color: hsl(var(--destructive));
  }
</style>
