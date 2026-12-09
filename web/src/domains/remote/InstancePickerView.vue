<template>
  <section class="remote-shell">
    <div class="remote-card">
      <header class="remote-card-header">
        <div class="remote-card-title-row">
          <h1>{{ t("remote.pickerTitle") }}</h1>
          <AppButton
            v-if="canReturnToWorkspace"
            variant="secondary"
            :disabled="busy"
            @click="goBack"
          >
            <template #icon><ArrowLeft :size="14" aria-hidden="true" /></template>
            {{ t("settings.back") }}
          </AppButton>
        </div>
        <p class="remote-subtitle">{{ t("remote.pickerSubtitle") }}</p>
      </header>

      <RemoteInstancePicker mode="page" @busy-change="busy = $event" />

      <footer v-if="canOpenAndroidGatewayManager()">
        <AppButton variant="secondary" @click="openAndroidGatewayManager('list')">
          {{ t("gateways.switchAction") }}
        </AppButton>
      </footer>
    </div>
  </section>
</template>

<script setup lang="ts">
  import { ArrowLeft } from "@lucide/vue";
  import { computed, ref } from "vue";
  import { useI18n } from "vue-i18n";
  import { useRouter } from "vue-router";

  import AppButton from "@/components/AppButton.vue";
  import RemoteInstancePicker from "@/domains/remote/RemoteInstancePicker.vue";
  import {
    canOpenAndroidGatewayManager,
    openAndroidGatewayManager,
  } from "@/services/capacitorShell";
  import { INSTANCE_QUERY_PARAM, useRemoteContext } from "@/services/remoteContext";

  const { t } = useI18n();
  const router = useRouter();
  const remote = useRemoteContext();
  const busy = ref(false);

  const canReturnToWorkspace = computed(
    () => Boolean(remote.instanceId.value) && remote.authState.value === "authorized",
  );

  function goBack(): void {
    const activeId = remote.instanceId.value;
    if (!activeId) {
      return;
    }
    const previous = router.options.history.state.back;
    if (
      typeof previous === "string" &&
      previous.startsWith("/") &&
      !previous.startsWith("/remote")
    ) {
      router.back();
      return;
    }
    void router.replace({
      name: "room",
      query: { [INSTANCE_QUERY_PARAM]: activeId },
    });
  }
</script>

<style scoped>
  .remote-shell {
    display: flex;
    justify-content: center;
    padding: 24px 16px 40px;
  }
  .remote-card {
    display: grid;
    gap: 20px;
    width: min(100%, 480px);
    padding: 24px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius);
    background: hsl(var(--card));
  }
  .remote-card-title-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }
  .remote-card-header h1 {
    margin: 0;
    font-size: var(--font-size-title);
    line-height: var(--line-height-title);
    font-weight: 600;
  }
  .remote-subtitle {
    margin: 6px 0 0;
    color: hsl(var(--muted-foreground));
  }
</style>
