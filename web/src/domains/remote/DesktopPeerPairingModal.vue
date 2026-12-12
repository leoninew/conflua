<template>
  <AppDialog
    open
    :busy="false"
    :title="t('peers.pair', { name: target.label })"
    @close="leave(false)"
  >
    <p v-if="target.status === 'revoked' && !error">{{ t("remote.revokedNotice") }}</p>
    <p v-else-if="!requesting && !ticket && !error">
      {{ t("peers.needsPairing", { name: target.label }) }}
    </p>
    <p v-if="requesting || (ticket && !error)">{{ t("peers.codeHint", { name: target.label }) }}</p>
    <section v-if="requesting || ticket || error" aria-live="polite" class="peer-ticket">
      <template v-if="ticket && !error"
        ><span>{{ t("remote.confirmCodeLabel") }}</span
        ><code>{{ ticket.confirmCode }}</code></template
      >
      <span v-if="!error">{{
        t(
          ticket
            ? ticket.status === "approved"
              ? "remote.claimingAccess"
              : "remote.waitingApproval"
            : "remote.requestingPairing",
        )
      }}</span>
      <p v-else role="alert">{{ translateMessage(error) }}</p>
    </section>
    <div class="dialog-actions">
      <AppButton variant="secondary" @click="leave(Boolean(activePeer))">{{
        t(activePeer ? "peers.backLocal" : "common.close")
      }}</AppButton>
      <AppButton v-if="!requesting && (!ticket || error)" @click="start">{{
        t(error ? (ticket ? "remote.requestAgain" : "common.retry") : "remote.requestPairing")
      }}</AppButton>
    </div>
  </AppDialog>
</template>

<script setup lang="ts">
  import { onMounted, onScopeDispose, ref } from "vue";
  import { useI18n } from "vue-i18n";
  import AppDialog from "@/components/AppDialog.vue";
  import AppButton from "@/components/AppButton.vue";
  import { translateMessage, type MessageDescriptor } from "@/i18n";
  import { describeApiError } from "@/services/api";
  import type { PairingTicket } from "@/services/pairingApi";
  import { activePeer } from "@/services/remoteContext";
  import {
    claimPeerPairing,
    pollPeerPairing,
    requestPeerPairing,
    type RemotePeerTargetView,
  } from "@/services/remotePeersApi";

  const props = defineProps<{ target: RemotePeerTargetView; autoStart?: boolean }>();
  const emit = defineEmits<{ select: [target: RemotePeerTargetView | undefined]; close: [] }>();
  const { t } = useI18n();
  const ticket = ref<PairingTicket>();
  const error = ref<MessageDescriptor>();
  const requesting = ref(false);
  let controller: AbortController | undefined;
  let timer: ReturnType<typeof setTimeout> | undefined;

  function stop() {
    controller?.abort();
    clearTimeout(timer);
    requesting.value = false;
  }
  function leave(local: boolean) {
    stop();
    if (local) {
      emit("select", undefined);
    } else {
      emit("close");
    }
  }
  function start() {
    stop();
    controller = new AbortController();
    ticket.value = undefined;
    error.value = undefined;
    requesting.value = true;
    const { signal } = controller;
    const id = props.target.targetId;
    async function refresh(previous?: PairingTicket) {
      try {
        const next = previous
          ? await pollPeerPairing(id, previous.requestId, signal)
          : await requestPeerPairing(id, signal);
        if (signal.aborted) {
          return;
        }
        ticket.value = next;
        if (next.status === "approved") {
          const target = await claimPeerPairing(id, next.requestId, signal);
          if (!signal.aborted) {
            emit("select", target);
          }
        } else if (next.status === "rejected") {
          error.value = { key: "remote.rejectedNotice" };
        } else if (next.status === "offline") {
          error.value = {
            key: "remote.offlineNotice",
            params: { serverDeviceId: props.target.label },
          };
        } else if (next.status === "expired" || Date.parse(next.expiresAt) <= Date.now()) {
          error.value = { key: "remote.expiredNotice" };
        } else {
          timer = setTimeout(() => void refresh(next), 1500);
        }
      } catch (caught) {
        if (!signal.aborted) {
          error.value = describeApiError(caught, "peers.failed");
        }
      } finally {
        if (!signal.aborted) {
          requesting.value = false;
        }
      }
    }
    void refresh();
  }
  onMounted(() => {
    if (props.autoStart) {
      start();
    }
  });
  onScopeDispose(stop);
</script>

<style scoped>
  .peer-ticket {
    display: grid;
    justify-items: center;
    gap: 8px;
    padding: 16px;
    margin-block: 12px;
    background: hsl(var(--muted));
    border-radius: var(--radius-md);
  }
  code {
    font-size: var(--font-size-code);
    line-height: 1.2;
    font-weight: 700;
    letter-spacing: 0.2em;
    font-variant-numeric: tabular-nums;
  }
</style>
