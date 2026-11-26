<template>
  <AppDialog
    :open="target !== undefined"
    :title="t('forms.removeTitle', { kind })"
    :busy="saving"
    @close="$emit('close')"
  >
    <div class="setup-form">
      <p v-if="!memberDeleted">
        {{ t("forms.removeConfirm", { kind, name: target?.node.name ?? "" }) }}
        {{ target ? t(`forms.remove${target.kind[0].toUpperCase()}${target.kind.slice(1)}`) : "" }}
      </p>
      <p v-else role="status">{{ t("notice.memberDeleted") }}</p>
      <AppCheckbox
        v-if="sessionId && !memberDeleted"
        v-model="closeSession"
        :disabled="saving || locked"
      >
        <span>{{ t("forms.closeSession") }}</span>
      </AppCheckbox>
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
      <p v-if="error" class="field-error" role="alert">{{ translateMessage(error) }}</p>
      <SessionLookup
        v-if="recoverySessionId"
        :key="recoverySessionId"
        :session-id="recoverySessionId"
      />
      <footer class="dialog-actions">
        <AppButton variant="secondary" :disabled="saving" @click="$emit('close')">{{
          t(locked ? "common.close" : "common.cancel")
        }}</AppButton>
        <AppButton
          v-if="!locked"
          class="delete-confirm"
          :loading="saving"
          :loading-label="t('forms.deleting')"
          :disabled="
            !!sessionId && closeSession && (checking || !!checkError || !!blockingBindings.length)
          "
          @click="$emit('confirm', !!sessionId && closeSession)"
        >
          <span>{{
            t(sessionId && closeSession ? "forms.deleteAndClose" : "forms.confirmDelete")
          }}</span>
        </AppButton>
      </footer>
    </div>
  </AppDialog>
</template>

<script setup lang="ts">
  import { translateMessage } from "@/i18n";
  import type { MessageDescriptor } from "@/i18n";
  import { computed, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";

  import AppButton from "@/components/AppButton.vue";
  import AppCheckbox from "@/components/AppCheckbox.vue";
  import AppDialog from "@/components/AppDialog.vue";
  import SessionLookup from "@/domains/room/SessionLookup.vue";
  import { describeApiError } from "@/services/api";
  import type { SessionBinding } from "@/services/api";
  import type { Channel } from "@/services/channelApi";
  import { fetchSessionBindings } from "@/services/roomApi";
  import type { Member, MemberGroup, Room } from "@/services/roomApi";

  export type DeleteTarget =
    | { kind: "room"; node: Room }
    | { kind: "channel"; node: Channel }
    | { kind: "member"; node: Member }
    | { kind: "group"; node: MemberGroup };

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
  }>();
  defineEmits<{ close: []; confirm: [closeSession: boolean] }>();
  const { t } = useI18n();
  const closeSession = ref(true);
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
</script>
