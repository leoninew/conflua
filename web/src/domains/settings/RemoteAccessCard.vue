<template>
  <SettingsCard :title="t('remoteAccess.title')" :section-id="sectionId">
    <div v-if="bridge.snapshot.value" class="remote-access">
      <p class="connection-status">
        {{ t(`remoteAccess.status.${bridge.snapshot.value.connectionStatus}`) }}
        <span v-if="bridge.snapshot.value.lastError"> · {{ bridge.snapshot.value.lastError }}</span>
      </p>
      <AppButton :disabled="busy" variant="secondary" @click="toggle">
        {{
          t(bridge.snapshot.value.config.enabled ? "remoteAccess.disable" : "remoteAccess.enable")
        }}
      </AppButton>
      <form class="remote-form" novalidate @submit.prevent="save">
        <label for="remote-config">{{ t("remoteAccess.importConfig") }}</label>
        <AppInput
          id="remote-config"
          v-model="configText"
          multiline
          :clear-label="t('remoteAccess.clear')"
          :invalid="Boolean(errors.config)"
          :aria-describedby="errors.config ? 'remote-config-error' : undefined"
          @update:model-value="delete errors.config"
        />
        <p v-if="errors.config" id="remote-config-error" class="field-error" role="alert">
          {{ errors.config }}
        </p>
        <AppButton variant="secondary" :disabled="busy" @click="importConfig">{{
          t("remoteAccess.import")
        }}</AppButton>
        <label for="remote-gate-url"
          >{{ t("remoteAccess.gateUrl") }} <span class="required">*</span></label
        >
        <AppInput
          id="remote-gate-url"
          v-model="gateUrl"
          :clear-label="t('remoteAccess.clear')"
          :invalid="Boolean(errors.gateUrl)"
          :aria-describedby="errors.gateUrl ? 'remote-gate-error' : undefined"
          @update:model-value="delete errors.gateUrl"
        />
        <p v-if="errors.gateUrl" id="remote-gate-error" class="field-error" role="alert">
          {{ errors.gateUrl }}
        </p>
        <label for="remote-instance-id"
          >{{ t("remoteAccess.instanceId") }} <span class="required">*</span></label
        >
        <AppInput
          id="remote-instance-id"
          v-model="instanceId"
          :clear-label="t('remoteAccess.clear')"
          :invalid="Boolean(errors.instanceId)"
          :aria-describedby="errors.instanceId ? 'remote-instance-error' : undefined"
          @update:model-value="delete errors.instanceId"
        />
        <p v-if="errors.instanceId" id="remote-instance-error" class="field-error" role="alert">
          {{ errors.instanceId }}
        </p>
        <label for="remote-secret"
          >{{ t("remoteAccess.secret") }}
          <span v-if="!canKeepSecret" class="required">*</span></label
        >
        <AppInput
          id="remote-secret"
          v-model="instanceSecret"
          type="password"
          autocomplete="new-password"
          :clear-label="t('remoteAccess.clear')"
          :invalid="Boolean(errors.secret)"
          :aria-describedby="errors.secret ? 'remote-secret-error' : undefined"
          @update:model-value="delete errors.secret"
        />
        <p v-if="errors.secret" id="remote-secret-error" class="field-error" role="alert">
          {{ errors.secret }}
        </p>
        <p v-if="canKeepSecret" class="session-state">
          {{ t("remoteAccess.secretRetained") }}
        </p>
        <AppButton type="submit" :disabled="busy">{{ t("settings.save") }}</AppButton>
      </form>
      <div v-if="bridge.snapshot.value.config.pairingUrl" class="remote-section">
        <h3>{{ t("remoteAccess.pairingLink") }}</h3>
        <p class="pairing-link">{{ bridge.snapshot.value.config.pairingUrl }}</p>
        <svg
          v-if="qrPath"
          :aria-label="t('remoteAccess.qrLabel')"
          role="img"
          class="pairing-qr"
          :viewBox="`-4 -4 ${qrSize + 8} ${qrSize + 8}`"
          xmlns="http://www.w3.org/2000/svg"
        >
          <rect x="-4" y="-4" :width="qrSize + 8" :height="qrSize + 8" fill="white" />
          <path :d="qrPath" fill="black" />
        </svg>
        <p v-else class="field-error">{{ t("remoteAccess.qrTooLong") }}</p>
        <AppButton variant="secondary" @click="copyLink">{{ t("remoteAccess.copy") }}</AppButton>
      </div>
      <div class="remote-section">
        <h3>{{ t("remoteAccess.pending") }}</h3>
        <p v-if="!bridge.snapshot.value.pendingPairings.length">
          {{ t("remoteAccess.noPending") }}
        </p>
        <ul class="remote-list">
          <li v-for="pair in bridge.snapshot.value.pendingPairings" :key="pair.requestId">
            <strong class="confirm-code">{{ pair.confirmCode }}</strong>
            <span>{{ pair.deviceLabel }} · {{ pair.fingerprint }}</span>
            <span>{{
              t("remoteAccess.expiresIn", {
                seconds: Math.max(0, Math.ceil((Date.parse(pair.expiresAt) - now) / 1000)),
              })
            }}</span>
            <div class="actions">
              <AppButton
                :disabled="busy || Date.parse(pair.expiresAt) <= now"
                @click="run(() => bridge.approve(pair.requestId))"
                >{{ t("remoteAccess.approve") }}</AppButton
              >
              <AppButton
                variant="secondary"
                :disabled="busy"
                @click="run(() => bridge.reject(pair.requestId))"
                >{{ t("remoteAccess.reject") }}</AppButton
              >
            </div>
          </li>
        </ul>
      </div>
      <div class="remote-section">
        <h3>{{ t("remoteAccess.devices") }}</h3>
        <p v-if="!bridge.snapshot.value.grants.length">{{ t("remoteAccess.noDevices") }}</p>
        <ul class="remote-list">
          <li v-for="grant in bridge.snapshot.value.grants" :key="grant.grantId">
            <strong>{{ grant.deviceLabel }}</strong>
            <span
              >{{ grant.fingerprint }} · {{ t(`remoteAccess.grantStatus.${grant.status}`) }}</span
            >
            <span>{{ t("remoteAccess.created", { date: grant.createdAt }) }}</span>
            <span>{{ t("remoteAccess.firstUsed", { date: grant.firstUsedAt ?? "—" }) }}</span>
            <span>{{ t("remoteAccess.lastSeen", { date: grant.lastSeenAt ?? "—" }) }}</span>
            <AppButton
              v-if="grant.status === 'active'"
              variant="secondary"
              :disabled="busy"
              @click="run(() => bridge.revoke(grant.grantId))"
              >{{ t("remoteAccess.revoke") }}</AppButton
            >
          </li>
        </ul>
      </div>
    </div>
    <p v-if="bridge.error.value || actionError" class="field-error" role="alert">
      {{ actionError || bridge.error.value }}
    </p>
  </SettingsCard>
</template>

<script setup lang="ts">
  import { computed, onBeforeUnmount, onMounted, reactive, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";
  import AppButton from "@/components/AppButton.vue";
  import AppInput from "@/components/AppInput.vue";
  import SettingsCard from "@/domains/settings/SettingsCard.vue";
  import { useRemoteAccessBridge } from "@/services/remoteAccessBridge";

  defineProps<{ sectionId: string }>();
  const { t } = useI18n();
  const bridge = useRemoteAccessBridge();
  const gateUrl = ref("");
  const instanceId = ref("");
  const instanceSecret = ref("");
  const configText = ref("");
  const errors = reactive<Partial<Record<"config" | "gateUrl" | "instanceId" | "secret", string>>>(
    {},
  );
  const busy = ref(false);
  const actionError = ref("");
  const now = ref(Date.now());
  const canKeepSecret = computed(() =>
    Boolean(
      bridge.snapshot.value?.config.hasInstanceSecret &&
      bridge.snapshot.value.config.instanceId === instanceId.value,
    ),
  );
  const qrPath = computed(() => encodePairingQr(bridge.snapshot.value?.config.pairingUrl ?? ""));
  const qrSize = computed(() => {
    const length = new TextEncoder().encode(bridge.snapshot.value?.config.pairingUrl ?? "").length;
    return length <= 106 ? 37 : length <= 271 ? 57 : length <= 858 ? 97 : 177;
  });
  let timer: ReturnType<typeof setInterval> | undefined;
  let initialized = false;
  watch(
    bridge.snapshot,
    (state) => {
      if (!initialized && state) {
        gateUrl.value = state.config.gateUrl;
        instanceId.value = state.config.instanceId;
        initialized = true;
      }
    },
    { immediate: true },
  );
  onMounted(() => {
    timer = setInterval(() => {
      now.value = Date.now();
    }, 1000);
  });
  onBeforeUnmount(() => {
    if (timer) {
      clearInterval(timer);
    }
  });

  async function run(action: () => Promise<void>) {
    if (busy.value) {
      return;
    }
    busy.value = true;
    actionError.value = "";
    try {
      await action();
    } catch (caught) {
      actionError.value = caught instanceof Error ? caught.message : String(caught);
    } finally {
      busy.value = false;
    }
  }
  function importConfig() {
    try {
      const data: unknown = JSON.parse(configText.value);
      if (!data || typeof data !== "object" || Array.isArray(data)) {
        throw new Error();
      }
      const record = data as Record<string, unknown>;
      const url = record.gateUrl ?? record.gate_url;
      const id = record.instanceId ?? record.instance_id;
      const secret = record.instanceSecret ?? record.instance_secret;
      if (
        typeof url !== "string" ||
        typeof id !== "string" ||
        (secret !== undefined && typeof secret !== "string")
      ) {
        throw new Error();
      }
      gateUrl.value = url;
      instanceId.value = id;
      instanceSecret.value = secret ?? "";
      configText.value = "";
      delete errors.config;
    } catch {
      errors.config = t("remoteAccess.invalidConfig");
    }
  }
  function save() {
    delete errors.gateUrl;
    delete errors.instanceId;
    delete errors.secret;
    try {
      const url = new URL(gateUrl.value);
      if (
        !["http:", "https:"].includes(url.protocol) ||
        url.username ||
        url.password ||
        url.search ||
        url.hash ||
        (url.protocol === "http:" && !["localhost", "127.0.0.1", "[::1]"].includes(url.hostname))
      ) {
        throw new Error();
      }
    } catch {
      errors.gateUrl = t("remoteAccess.invalidUrl");
    }
    if (!/^[a-zA-Z0-9_-]{4,32}$/.test(instanceId.value)) {
      errors.instanceId = t("remoteAccess.invalidInstance");
    }
    if (!instanceSecret.value && !canKeepSecret.value) {
      errors.secret = t("remoteAccess.secretRequired");
    }
    if (errors.gateUrl || errors.instanceId || errors.secret) {
      return;
    }
    void run(async () => {
      await bridge.saveConfig({
        gateUrl: gateUrl.value.trim(),
        instanceId: instanceId.value,
        ...(instanceSecret.value ? { instanceSecret: instanceSecret.value } : {}),
      });
      instanceSecret.value = "";
    });
  }
  function toggle() {
    void run(() => bridge.setEnabled(!bridge.snapshot.value?.config.enabled));
  }
  function copyLink() {
    const url = bridge.snapshot.value?.config.pairingUrl;
    if (url) {
      void run(() => navigator.clipboard.writeText(url));
    }
  }

  function encodePairingQr(value: string): string {
    const data = [...new TextEncoder().encode(value)];
    if (!data.length || data.length > 2953) {
      return "";
    }
    const version = data.length <= 106 ? 5 : data.length <= 271 ? 10 : data.length <= 858 ? 20 : 40;
    const dataWords = { 5: 108, 10: 274, 20: 861, 40: 2956 }[version]!;
    const eccWords = { 5: 26, 10: 18, 20: 28, 40: 30 }[version]!;
    const bits: number[] = [];
    function append(number: number, count: number) {
      for (let index = count - 1; index >= 0; index--) {
        bits.push((number >>> index) & 1);
      }
    }
    append(4, 4);
    append(data.length, version >= 10 ? 16 : 8);
    for (const byte of data) {
      append(byte, 8);
    }
    append(0, Math.min(4, dataWords * 8 - bits.length));
    while (bits.length % 8) {
      bits.push(0);
    }
    const words: number[] = [];
    for (let index = 0; index < bits.length; index += 8) {
      words.push(bits.slice(index, index + 8).reduce((result, bit) => (result << 1) | bit, 0));
    }
    let paddingIndex = 0;
    while (words.length < dataWords) {
      words.push(paddingIndex++ % 2 === 0 ? 0xec : 0x11);
    }
    function multiply(left: number, right: number) {
      let result = 0;
      for (let index = 7; index >= 0; index--) {
        result = (result << 1) ^ ((result >>> 7) * 0x11d);
        result ^= ((right >>> index) & 1) * left;
      }
      return result;
    }
    let divisor = [1];
    let root = 1;
    for (let index = 0; index < eccWords; index++) {
      const next = Array<number>(divisor.length + 1).fill(0);
      for (let position = 0; position < divisor.length; position++) {
        next[position] ^= divisor[position];
        next[position + 1] ^= multiply(divisor[position], root);
      }
      divisor = next;
      root = multiply(root, 2);
    }
    const blockLengths =
      version === 5
        ? [108]
        : version === 10
          ? [68, 68, 69, 69]
          : version === 20
            ? [...Array<number>(3).fill(107), ...Array<number>(5).fill(108)]
            : [...Array<number>(19).fill(118), ...Array<number>(6).fill(119)];
    const blocks: number[][] = [];
    const checksums: number[][] = [];
    let wordOffset = 0;
    for (const length of blockLengths) {
      const block = words.slice(wordOffset, wordOffset + length);
      wordOffset += length;
      const remainder = Array<number>(eccWords).fill(0);
      for (const word of block) {
        const factor = word ^ remainder.shift()!;
        remainder.push(0);
        for (let index = 0; index < eccWords; index++) {
          remainder[index] ^= multiply(divisor[index + 1], factor);
        }
      }
      blocks.push(block);
      checksums.push(remainder);
    }
    const interleaved: number[] = [];
    for (let index = 0; index < Math.max(...blockLengths); index++) {
      for (const block of blocks) {
        if (index < block.length) {
          interleaved.push(block[index]);
        }
      }
    }
    for (let index = 0; index < eccWords; index++) {
      for (const block of checksums) {
        interleaved.push(block[index]);
      }
    }
    const payload = interleaved.flatMap((word) =>
      Array.from({ length: 8 }, (_, index) => (word >>> (7 - index)) & 1),
    );
    const size = version * 4 + 17;
    const modules = Array.from({ length: size }, () => Array<boolean>(size).fill(false));
    const reserved = Array.from({ length: size }, () => Array<boolean>(size).fill(false));
    function set(x: number, y: number, dark: boolean) {
      if (x >= 0 && x < size && y >= 0 && y < size) {
        modules[y][x] = dark;
        reserved[y][x] = true;
      }
    }
    for (const [centerX, centerY] of [
      [3, 3],
      [size - 4, 3],
      [3, size - 4],
    ]) {
      for (let dy = -4; dy <= 4; dy++) {
        for (let dx = -4; dx <= 4; dx++) {
          const distance = Math.max(Math.abs(dx), Math.abs(dy));
          set(centerX + dx, centerY + dy, distance !== 2 && distance !== 4);
        }
      }
    }
    for (let index = 8; index < size - 8; index++) {
      set(6, index, index % 2 === 0);
      set(index, 6, index % 2 === 0);
    }
    const alignment =
      version === 5
        ? [6, 30]
        : version === 10
          ? [6, 28, 50]
          : version === 20
            ? [6, 34, 62, 90]
            : [6, 30, 58, 86, 114, 142, 170];
    for (const y of alignment) {
      for (const x of alignment) {
        if ((x === 6 && (y === 6 || y === size - 7)) || (x === size - 7 && y === 6)) {
          continue;
        }
        for (let dy = -2; dy <= 2; dy++) {
          for (let dx = -2; dx <= 2; dx++) {
            set(x + dx, y + dy, Math.max(Math.abs(dx), Math.abs(dy)) !== 1);
          }
        }
      }
    }
    if (version >= 7) {
      let versionRemainder = version;
      for (let index = 0; index < 12; index++) {
        versionRemainder = (versionRemainder << 1) ^ (((versionRemainder >>> 11) & 1) * 0x1f25);
      }
      const versionBits = (version << 12) | versionRemainder;
      for (let index = 0; index < 18; index++) {
        const dark = Boolean((versionBits >>> index) & 1);
        const x = size - 11 + (index % 3);
        const y = Math.floor(index / 3);
        set(x, y, dark);
        set(y, x, dark);
      }
    }
    const formatData = 8;
    let remainderBits = formatData;
    for (let index = 0; index < 10; index++) {
      remainderBits = (remainderBits << 1) ^ (((remainderBits >>> 9) & 1) * 0x537);
    }
    const format = ((formatData << 10) | remainderBits) ^ 0x5412;
    const formatBit = (index: number) => Boolean((format >>> index) & 1);
    for (let index = 0; index <= 5; index++) {
      set(8, index, formatBit(index));
    }
    set(8, 7, formatBit(6));
    set(8, 8, formatBit(7));
    set(7, 8, formatBit(8));
    for (let index = 9; index < 15; index++) {
      set(14 - index, 8, formatBit(index));
    }
    for (let index = 0; index < 8; index++) {
      set(size - 1 - index, 8, formatBit(index));
    }
    for (let index = 8; index < 15; index++) {
      set(8, size - 15 + index, formatBit(index));
    }
    set(8, size - 8, true);
    let cursor = 0;
    for (let right = size - 1; right >= 1; right -= 2) {
      if (right === 6) {
        right = 5;
      }
      for (let vertical = 0; vertical < size; vertical++) {
        const y = ((right + 1) & 2) === 0 ? size - 1 - vertical : vertical;
        for (let offset = 0; offset < 2; offset++) {
          const x = right - offset;
          if (!reserved[y][x]) {
            modules[y][x] = Boolean((payload[cursor++] ?? 0) ^ ((x + y) % 2 === 0 ? 1 : 0));
          }
        }
      }
    }
    return modules
      .flatMap((row, y) => row.flatMap((dark, x) => (dark ? [`M${x} ${y}h1v1h-1z`] : [])))
      .join("");
  }
</script>

<style scoped>
  .remote-access,
  .remote-form,
  .remote-section {
    display: grid;
    gap: 8px;
  }
  .remote-access {
    max-width: 42rem;
  }
  .remote-form,
  .remote-section {
    margin-top: 12px;
  }
  .remote-form :deep(button),
  .remote-section :deep(button),
  .remote-access > :deep(button) {
    justify-self: start;
  }
  .remote-section h3 {
    margin: 0;
    font-size: var(--font-size-body);
    font-weight: 600;
  }
  .remote-list {
    display: grid;
    gap: 8px;
    list-style: none;
    padding: 0;
    margin: 0;
  }
  .remote-list li {
    display: grid;
    gap: 4px;
    padding: 12px;
    border: 1px solid hsl(var(--border));
    border-radius: 6px;
    overflow-wrap: anywhere;
  }
  .actions {
    display: flex;
    gap: 8px;
  }
  .confirm-code {
    font-size: 1.3rem;
    letter-spacing: 0.16em;
  }
  .pairing-link {
    overflow-wrap: anywhere;
  }
  .pairing-qr {
    width: min(200px, 100%);
    height: auto;
  }
  .required {
    color: hsl(var(--destructive));
  }
</style>
