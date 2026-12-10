<template>
  <AppDialog open :busy="busy" :title="t('peers.add')" @close="emit('close')">
    <form class="peer-form" novalidate @submit.prevent="save">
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
          :invalid="submitted && !parsedAddress"
          :clear-label="t('remoteAccess.clear')"
          :placeholder="
            mode === 'gate'
              ? 'https://gate.example.com/remote/pair?instance=...'
              : 'http://192.168.1.10:9082'
          "
      /></label>
      <p v-if="submitted && !parsedAddress" role="alert">
        {{ t(mode === "gate" ? "peers.invalidGateAddress" : "peers.invalidLanAddress") }}
      </p>
      <label
        >{{ t("peers.optionalName")
        }}<AppInput v-model="label" :disabled="busy" :clear-label="t('remoteAccess.clear')"
      /></label>
      <p v-if="error" role="alert">{{ translateMessage(error) }}</p>
      <div class="dialog-actions">
        <AppButton variant="secondary" :disabled="busy" @click="emit('close')">{{
          t("common.cancel")
        }}</AppButton>
        <AppButton type="submit" :disabled="busy" variant="primary">{{
          t("peers.save")
        }}</AppButton>
      </div>
    </form>
  </AppDialog>
</template>

<script setup lang="ts">
  import { computed, onScopeDispose, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";
  import AppButton from "@/components/AppButton.vue";
  import AppDialog from "@/components/AppDialog.vue";
  import AppInput from "@/components/AppInput.vue";
  import AppSelect from "@/components/AppSelect.vue";
  import { parseRemotePeerAddress } from "@/domains/remote/desktopPeerAddress";
  import {
    gatewayPreflightErrorKey,
    probeGatewayReachability,
  } from "@/domains/settings/gatewayPreflight";
  import { translateMessage, type MessageDescriptor } from "@/i18n";
  import { describeApiError } from "@/services/api";
  import { createPeer, type RemotePeerTargetView } from "@/services/remotePeersApi";

  const emit = defineEmits<{
    close: [];
    pair: [target: RemotePeerTargetView];
  }>();
  const { t } = useI18n();
  const modes = computed(() => [
    { value: "lan", label: t("remoteAccess.lanTitle") },
    { value: "gate", label: t("remoteAccess.gateTitle") },
  ]);
  const mode = ref<RemotePeerTargetView["mode"]>("lan");
  const address = ref("");
  const label = ref("");
  const submitted = ref(false);
  const busy = ref(false);
  const error = ref<MessageDescriptor>();
  const controller = new AbortController();
  const { signal } = controller;
  const parsedAddress = computed(() => parseRemotePeerAddress(mode.value, address.value));
  watch(mode, () => {
    submitted.value = false;
    error.value = undefined;
  });
  onScopeDispose(() => controller.abort());

  async function save() {
    submitted.value = true;
    const parsed = parsedAddress.value;
    if (busy.value || !parsed) {
      return;
    }
    busy.value = true;
    error.value = undefined;
    try {
      const probe = await probeGatewayReachability(parsed.baseUrl);
      if (signal.aborted) {
        return;
      }
      if (!probe.ok) {
        error.value = { key: gatewayPreflightErrorKey(probe.reason) };
        return;
      }
      const peer = await createPeer({
        mode: parsed.mode,
        baseUrl: parsed.baseUrl,
        label: label.value.trim(),
        ...(parsed.mode === "gate" ? { instanceId: parsed.instanceId } : {}),
      });
      if (!signal.aborted) {
        emit("pair", peer);
      }
    } catch (caught) {
      error.value = describeApiError(caught, "peers.failed");
    } finally {
      busy.value = false;
    }
  }
</script>

<style scoped>
  .peer-form,
  label {
    display: grid;
    gap: 8px;
  }
  [role="alert"] {
    color: hsl(var(--destructive));
  }
</style>
