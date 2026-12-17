<template>
  <div
    v-if="mode"
    class="room-connection-banner"
    :class="`is-${mode}`"
    role="status"
    aria-live="polite"
  >
    <AppIcon v-if="mode === 'offline'" name="wifi-off" class="room-connection-icon" />
    <AppSpinner v-else-if="mode === 'reconnecting'" class="room-connection-icon" />
    <AppIcon v-else name="check" class="room-connection-icon" />
    <span class="room-connection-text">{{ message }}</span>
    <button
      v-if="actionLabel"
      type="button"
      class="room-connection-action"
      :disabled="busy"
      @click="$emit('reconnect')"
    >
      {{ actionLabel }}
    </button>
  </div>
</template>

<script setup lang="ts">
  import { computed } from "vue";
  import { useI18n } from "vue-i18n";

  import AppIcon from "@/components/AppIcon.vue";
  import AppSpinner from "@/components/AppSpinner.vue";

  const props = defineProps<{
    offline: boolean;
    reconnecting: boolean;
    reconnected: boolean;
    busy?: boolean;
  }>();

  defineEmits<{
    reconnect: [];
  }>();

  const { t } = useI18n();

  const mode = computed<"offline" | "reconnecting" | "reconnected" | null>(() => {
    if (props.offline) {
      return "offline";
    }
    if (props.reconnecting) {
      return "reconnecting";
    }
    if (props.reconnected) {
      return "reconnected";
    }
    return null;
  });

  const message = computed(() => {
    if (mode.value === "offline") {
      return t("connection.offlineBanner");
    }
    if (mode.value === "reconnecting") {
      return t("connection.reconnectingBanner");
    }
    if (mode.value === "reconnected") {
      return t("connection.reconnectedBanner");
    }
    return "";
  });

  const actionLabel = computed(() => {
    if (mode.value === "offline") {
      return t("connection.retry");
    }
    if (mode.value === "reconnecting") {
      return t("connection.reconnectNow");
    }
    return "";
  });
</script>

<style scoped>
  .room-connection-banner {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 24px;
    border-bottom: 1px solid hsl(var(--border) / 0.7);
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  .room-connection-banner.is-offline {
    background: hsl(var(--destructive) / 0.06);
    color: hsl(var(--destructive));
  }
  .room-connection-banner.is-reconnecting {
    background: hsl(var(--muted) / 0.75);
    color: hsl(var(--muted-foreground));
  }
  .room-connection-banner.is-reconnected {
    background: hsl(var(--success) / 0.08);
    color: hsl(var(--success));
  }
  .room-connection-icon {
    width: 14px;
    height: 14px;
    flex-shrink: 0;
  }
  .room-connection-text {
    min-width: 0;
    flex: 1 1 auto;
  }
  .room-connection-action {
    margin-left: auto;
    flex-shrink: 0;
    font-weight: 500;
    text-decoration: underline;
    cursor: pointer;
  }
  .room-connection-action:disabled {
    opacity: 0.55;
    cursor: not-allowed;
  }
  @media (max-width: 720px) {
    .room-connection-banner {
      padding: 8px 16px;
    }
  }
</style>
