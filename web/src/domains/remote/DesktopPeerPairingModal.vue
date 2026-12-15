<template>
  <AppDialog
    open
    :busy="false"
    :title="t('peers.pair', { name: target.label })"
    @close="leave(false)"
  >
    <div class="setup-form">
      <div class="setup-form-content">
        <p v-if="target.status === 'revoked' && !error">{{ t("remote.revokedNotice") }}</p>
        <p v-else-if="!requesting && !ticket && !error">
          {{ t("peers.needsPairing", { name: target.label }) }}
        </p>
        <p v-if="requesting || (ticket && !error)">
          {{ t("peers.codeHint", { name: target.label }) }}
        </p>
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
      </div>
      <footer class="dialog-actions">
        <AppButton variant="secondary" @click="leave(isRevokedActivePeer)">{{
          t(isRevokedActivePeer ? "peers.backLocal" : "common.close")
        }}</AppButton>
        <AppButton v-if="!requesting && (!ticket || error)" @click="start">{{
          t(error ? (ticket ? "remote.requestAgain" : "common.retry") : "remote.requestPairing")
        }}</AppButton>
      </footer>
    </div>
  </AppDialog>
</template>

<script setup lang="ts">
  import { onMounted, toRef } from "vue";
  import { useI18n } from "vue-i18n";
  import AppDialog from "@/components/AppDialog.vue";
  import AppButton from "@/components/AppButton.vue";
  import { useDesktopPeerPairingController } from "@/domains/remote/desktopPeerModals";
  import { translateMessage } from "@/i18n";
  import type { RemotePeerTargetView } from "@/services/remotePeersApi";

  const props = defineProps<{ target: RemotePeerTargetView; autoStart?: boolean }>();
  const emit = defineEmits<{ select: [target: RemotePeerTargetView | undefined]; close: [] }>();
  const { t } = useI18n();
  const { isRevokedActivePeer, ticket, error, requesting, start, leave } =
    useDesktopPeerPairingController({
      target: toRef(props, "target"),
      onSelect: (target) => emit("select", target),
      onClose: () => emit("close"),
    });

  onMounted(() => {
    if (props.autoStart) {
      start();
    }
  });
</script>

<style scoped>
  .peer-ticket {
    display: grid;
    justify-items: center;
    gap: 8px;
    padding: 16px;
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
