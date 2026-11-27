<template>
  <AppDialog
    :open="target !== undefined"
    :title="t('forms.removeTitle', { kind })"
    :busy="saving"
    @close="$emit('close')"
  >
    <div class="setup-form">
      <p v-if="groupRemovalPartial" role="status">{{ t("groups.deleted") }}</p>
      <div
        v-else-if="
          (target?.kind === 'group' && groupHasContents) ||
          (target?.kind === 'member' && !memberDeleted)
        "
        class="node-delete-content"
      >
        <p v-if="target.kind === 'group'" :id="groupDeleteDetailsId" class="node-delete-details">
          {{ t("forms.removeGroupConfirm", { name: target.node.name }) }}
        </p>
        <p v-else class="node-delete-details">
          {{ t("forms.removeConfirm", { kind, name: target.node.name }) }}
        </p>
        <AppCheckbox
          v-if="showGroupContentsCheck"
          v-model="confirmContents"
          class="node-delete-check"
          :disabled="saving"
          :aria-describedby="groupDeleteDetailsId"
        >
          {{ t("forms.confirmGroupContents") }}
        </AppCheckbox>
        <AppCheckbox
          v-if="target.kind === 'member' && sessionId"
          v-model="closeSession"
          class="node-delete-check"
          :disabled="saving || locked"
        >
          {{ t("forms.closeSession") }}
        </AppCheckbox>
      </div>
      <p v-else-if="!memberDeleted">
        {{ t("forms.removeConfirm", { kind, name: target?.node.name ?? "" }) }}
        <template v-if="target?.kind === 'room' || target?.kind === 'channel'">
          {{ t(`forms.remove${target.kind[0].toUpperCase()}${target.kind.slice(1)}`) }}
        </template>
      </p>
      <p v-else role="status">{{ t("notice.memberDeleted") }}</p>
      <p v-if="checking" role="status">{{ t("common.loading") }}</p>
      <p v-if="checkError" class="field-error" role="alert">{{ translateMessage(checkError) }}</p>
      <div v-if="blockingBindings.length" class="text-sm">
        <p>{{ t("forms.sessionBindings") }}</p>
        <ul class="grid max-h-32 gap-1 overflow-y-auto break-all">
          <li
            v-for="binding in blockingBindings"
            :key="`${binding.roomId}:${binding.channelId}:${binding.memberId}`"
          >
            {{ t("forms.sessionBinding", binding) }}
          </li>
        </ul>
      </div>
      <p v-if="error" class="field-error" role="alert">
        {{ translateMessage(error) }}
      </p>
      <SessionLookup
        v-if="recoverySessionId"
        :key="recoverySessionId"
        :session-id="recoverySessionId"
      />
      <ul v-if="groupRemovalPartial" class="grid max-h-48 gap-3 overflow-y-auto text-sm">
        <li v-for="failure in groupRemovalPartial.sessionCloseFailures" :key="failure.sessionId">
          <SessionLookup :session-id="failure.sessionId" />
          <p v-if="failure.bindings.length">{{ t("forms.sessionBindings") }}</p>
          <p v-else-if="failure.status === 'unknown'">{{ t("errors.sessionCloseUnknown") }}</p>
          <p v-else>{{ t("errors.sessionCloseFailed") }}</p>
          <ul v-if="failure.bindings.length" class="break-all">
            <li
              v-for="binding in failure.bindings"
              :key="`${binding.roomId}:${binding.channelId}:${binding.memberId}`"
            >
              {{ t("forms.sessionBinding", binding) }}
            </li>
          </ul>
        </li>
      </ul>
      <footer class="dialog-actions">
        <AppButton variant="secondary" :disabled="saving" @click="$emit('close')">{{
          t(locked ? "common.close" : "common.cancel")
        }}</AppButton>
        <AppButton
          v-if="!locked"
          class="delete-confirm"
          :loading="saving"
          :loading-label="t('forms.deleting')"
          :disabled="confirmBlocked"
          @click="confirmDelete"
        >
          {{ confirmLabel }}
        </AppButton>
      </footer>
    </div>
  </AppDialog>
</template>

<script setup lang="ts">
  import { translateMessage } from "@/i18n";
  import type { MessageDescriptor } from "@/i18n";
  import { computed, ref, useId, watch } from "vue";
  import { useI18n } from "vue-i18n";

  import AppButton from "@/components/AppButton.vue";
  import AppCheckbox from "@/components/AppCheckbox.vue";
  import AppDialog from "@/components/AppDialog.vue";
  import SessionLookup from "@/domains/room/SessionLookup.vue";
  import { describeApiError } from "@/services/api";
  import type { GroupRemovalPartial, SessionBinding } from "@/services/api";
  import type { Channel } from "@/services/channelApi";
  import { fetchSessionBindings } from "@/services/roomApi";
  import type { Member, MemberGroup, Room } from "@/services/roomApi";

  export type DeleteTarget =
    | { kind: "room"; node: Room }
    | { kind: "channel"; node: Channel }
    | { kind: "member"; node: Member }
    | { kind: "group"; node: MemberGroup };

  export type DeleteOptions = { closeSession: boolean };

  const props = defineProps<{
    target?: DeleteTarget;
    saving: boolean;
    error: MessageDescriptor | null;
    roomId?: string;
    channelId?: string;
    locked?: boolean;
    memberDeleted?: boolean;
    sessionBindings?: SessionBinding[];
    recoverySessionId?: string;
    groupHasContents?: boolean;
    groupRemovalPartial?: GroupRemovalPartial;
  }>();
  const emit = defineEmits<{ close: []; confirm: [options: DeleteOptions] }>();
  const { t } = useI18n();
  const closeSession = ref(true);
  const confirmContents = ref(false);
  const groupDeleteDetailsId = useId();
  const checking = ref(false);
  const checkError = ref<MessageDescriptor>();
  const previewBindings = ref<SessionBinding[]>([]);
  const sessionId = computed(() =>
    props.target?.kind === "member" ? props.target.node.sessionId : null,
  );
  const blockingBindings = computed(() => {
    const target = props.target;
    return props.memberDeleted
      ? (props.sessionBindings ?? [])
      : previewBindings.value.filter(
          (binding) =>
            !(
              binding.roomId === props.roomId &&
              binding.channelId === props.channelId &&
              binding.memberId === target?.node.id
            ),
        );
  });

  watch(
    () => props.target,
    async (_target, _previous, onCleanup) => {
      const id = sessionId.value;
      const controller = new AbortController();
      onCleanup(() => controller.abort());
      closeSession.value = true;
      confirmContents.value = false;
      checking.value = !!id;
      checkError.value = undefined;
      previewBindings.value = [];
      if (!id) {
        return;
      }
      try {
        const bindings = await fetchSessionBindings(id, controller.signal);
        if (!controller.signal.aborted) {
          previewBindings.value = bindings;
        }
      } catch (caught) {
        if (!controller.signal.aborted) {
          checkError.value = describeApiError(caught, "errors.sessionBindingsLoad");
        }
      } finally {
        if (!controller.signal.aborted) {
          checking.value = false;
        }
      }
    },
    { immediate: true },
  );
  const kind = computed(() =>
    props.target
      ? t(`forms.kind${props.target.kind[0].toUpperCase()}${props.target.kind.slice(1)}`)
      : "",
  );
  const showGroupContentsCheck = computed(
    () => props.target?.kind === "group" && Boolean(props.groupHasContents) && !props.locked,
  );
  const confirmBlocked = computed(() =>
    props.target?.kind === "group"
      ? Boolean(props.groupHasContents) && !confirmContents.value
      : !!sessionId.value &&
        closeSession.value &&
        (checking.value || !!checkError.value || !!blockingBindings.value.length),
  );
  const confirmLabel = computed(() =>
    props.target?.kind === "group"
      ? t("forms.removeTitle", { kind: kind.value })
      : t(sessionId.value && closeSession.value ? "forms.deleteAndClose" : "forms.confirmDelete"),
  );

  function confirmDelete(): void {
    if (confirmBlocked.value) {
      return;
    }
    emit("confirm", { closeSession: !!sessionId.value && closeSession.value });
  }
</script>

<style scoped>
  .node-delete-content {
    display: grid;
    gap: 14px;
    align-content: start;
    min-height: 0;
    overflow-y: auto;
    padding: 4px;
    margin: -4px;
  }

  .node-delete-details {
    overflow-wrap: anywhere;
  }

  .node-delete-content :deep(.node-delete-check),
  .node-delete-content :deep(.node-delete-check[data-state="checked"]) {
    justify-self: start;
    gap: 8px;
    min-height: 28px;
    padding: 0;
    border-color: transparent;
    background: transparent;
    color: hsl(var(--foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    text-align: start;
  }

  .node-delete-content :deep(.node-delete-check:focus-visible) {
    outline: 2px solid hsl(var(--primary));
    outline-offset: 2px;
  }
</style>
