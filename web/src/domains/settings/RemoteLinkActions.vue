<template>
  <span class="pairing-link-actions">
    <button type="button" class="remote-text-link" @click="emit('copy')">
      {{ t(copied ? "remoteAccess.copied" : "remoteAccess.copy") }}
    </button>
    <AppTooltip v-model:open="qrOpen">
      <button type="button" class="remote-text-link" @click="toggleQr">
        {{ t("remoteAccess.qrCode") }}
      </button>
      <template #content>
        <div class="pairing-qr-tip">
          <svg
            v-if="qr.qrPath"
            :aria-label="t('remoteAccess.qrLabel')"
            role="img"
            class="pairing-qr"
            :viewBox="`-4 -4 ${qr.qrSize + 8} ${qr.qrSize + 8}`"
            xmlns="http://www.w3.org/2000/svg"
          >
            <rect x="-4" y="-4" :width="qr.qrSize + 8" :height="qr.qrSize + 8" fill="white" />
            <path :d="qr.qrPath" fill="black" />
          </svg>
          <p v-else class="field-error">{{ t("remoteAccess.qrTooLong") }}</p>
        </div>
      </template>
    </AppTooltip>
  </span>
</template>

<script setup lang="ts">
  import { computed, ref } from "vue";
  import { useI18n } from "vue-i18n";

  import AppTooltip from "@/components/AppTooltip.vue";
  import { encodePairingQr } from "@/domains/settings/pairingQr";

  const props = defineProps<{ url: string; copied: boolean }>();
  const emit = defineEmits<{ copy: [] }>();
  const { t } = useI18n();
  const qrOpen = ref<boolean | undefined>(undefined);
  const qr = computed(() => encodePairingQr(props.url));

  function toggleQr(): void {
    qrOpen.value = !qrOpen.value;
  }
</script>

<style scoped>
  .pairing-link-actions {
    display: inline-flex;
    align-items: center;
    gap: 12px;
    flex-shrink: 0;
  }
  .pairing-qr-tip {
    padding: 2px;
  }
  .pairing-qr {
    display: block;
    width: 176px;
    height: 176px;
  }
  .field-error {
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
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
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
  @media (hover: none), (pointer: coarse) {
    .remote-text-link {
      min-height: 38px;
      padding: 6px 8px;
      margin-inline: -8px;
    }
  }
</style>
