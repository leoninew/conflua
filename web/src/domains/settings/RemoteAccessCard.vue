<template>
  <SettingsCard :title="t('remoteAccess.title')" :section-id="sectionId">
    <template #titleSuffix>
      <span v-if="bridge.snapshot.value?.config.instanceId" class="instance-id-meta">
        {{ bridge.snapshot.value.config.instanceId }}
      </span>
    </template>
    <div v-if="bridge.snapshot.value" class="remote-access">
      <section v-for="section in connectionSections" :key="section.mode" class="remote-section">
        <h3>{{ t(`remoteAccess.${section.mode}Title`) }}</h3>
        <template v-if="section.mode === 'lan' && lan">
          <AppCheckbox
            :model-value="lan.enabled"
            :disabled="busy"
            @update:model-value="run(() => bridge.setLanEnabled($event === true))"
          >
            {{ t("remoteAccess.lanEnabled") }}
          </AppCheckbox>
          <p role="status">{{ t(`remoteAccess.status.${lan.status}`) }}</p>
          <p v-if="lan.lastError" class="field-error" role="alert">{{ lan.lastError }}</p>
          <form class="remote-form" novalidate @submit.prevent="savePort">
            <label for="remote-lan-port">{{ t("remoteAccess.lanPort") }}</label>
            <div class="port-row">
              <AppInput
                id="remote-lan-port"
                v-model="lanPort"
                inputmode="numeric"
                :disabled="busy"
                :clear-label="t('remoteAccess.clear')"
                :invalid="Boolean(errors.port)"
                :aria-describedby="errors.port ? 'remote-port-error' : undefined"
                @update:model-value="delete errors.port"
              />
              <AppButton
                type="submit"
                variant="secondary"
                :disabled="busy || String(lan.port) === lanPort"
                >{{ t("remoteAccess.savePort") }}</AppButton
              >
            </div>
            <p v-if="errors.port" id="remote-port-error" class="field-error" role="alert">
              {{ errors.port }}
            </p>
          </form>
          <AppSelect
            id="remote-lan-host"
            :label="t('remoteAccess.lanHost')"
            :placeholder="t('remoteAccess.autoHost')"
            :model-value="lan.selectedHost ?? 'auto'"
            :options="hostOptions"
            :disabled="busy || !lan.addresses.length"
            @update:model-value="chooseHost"
          />
          <p>{{ t("remoteAccess.firewallHint", { port: lan.port }) }}</p>
        </template>
        <form v-else class="remote-form" novalidate @submit.prevent="save">
          <label for="remote-gate-url">{{ t("remoteAccess.gateUrl") }}</label>
          <AppInput
            id="remote-gate-url"
            v-model="gateUrl"
            :placeholder="t('remoteAccess.gateUrlPlaceholder')"
            :clear-label="t('remoteAccess.clear')"
            :invalid="Boolean(errors.gateUrl)"
            :aria-describedby="errors.gateUrl ? 'remote-gate-error' : undefined"
            @update:model-value="scheduleSave"
            @blur="flushSave"
          />
          <p v-if="errors.gateUrl" id="remote-gate-error" class="field-error" role="alert">
            {{ errors.gateUrl }}
          </p>
          <p v-if="bridge.snapshot.value.lastError" class="field-error" role="alert">
            {{ bridge.snapshot.value.lastError }}
          </p>
        </form>
        <div v-if="section.url" class="remote-section">
          <span>{{
            t(section.mode === "lan" ? "remoteAccess.directLink" : "remoteAccess.pairingLink")
          }}</span>
          <div class="pairing-link-row">
            <span class="pairing-link">{{ section.url }}</span>
            <span class="pairing-link-actions">
              <button type="button" class="remote-text-link" @click="copyLink(section.url)">
                {{ t(copied === section.url ? "remoteAccess.copied" : "remoteAccess.copy") }}
              </button>
              <AppTooltip>
                <button type="button" class="remote-text-link">
                  {{ t("remoteAccess.qrCode") }}
                </button>
                <template #content>
                  <div class="pairing-qr-tip">
                    <svg
                      v-if="section.qrPath"
                      :aria-label="t('remoteAccess.qrLabel')"
                      role="img"
                      class="pairing-qr"
                      :viewBox="`-4 -4 ${section.qrSize + 8} ${section.qrSize + 8}`"
                      xmlns="http://www.w3.org/2000/svg"
                    >
                      <rect
                        x="-4"
                        y="-4"
                        :width="section.qrSize + 8"
                        :height="section.qrSize + 8"
                        fill="white"
                      />
                      <path :d="section.qrPath" fill="black" />
                    </svg>
                    <p v-else class="field-error">{{ t("remoteAccess.qrTooLong") }}</p>
                  </div>
                </template>
              </AppTooltip>
            </span>
          </div>
        </div>
      </section>
      <div class="remote-section">
        <h3>{{ t("remoteAccess.pending") }}</h3>
        <p v-if="!bridge.snapshot.value.pendingPairings.length">
          {{ t("remoteAccess.noPending") }}
        </p>
        <ul class="remote-list">
          <li v-for="pair in bridge.snapshot.value.pendingPairings" :key="pair.requestId">
            <strong class="confirm-code">{{ pair.confirmCode }}</strong>
            <span
              ><span class="source-badge">{{ t(`remoteAccess.source.${pair.accessMode}`) }}</span>
              {{ pair.deviceLabel }} · {{ pair.fingerprint }}</span
            >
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
        <table v-else class="remote-devices-table" :aria-label="t('remoteAccess.devices')">
          <thead>
            <tr>
              <th scope="col">{{ t("remoteAccess.deviceColumn") }}</th>
              <th scope="col">{{ t("remoteAccess.sourceColumn") }}</th>
              <th scope="col">{{ t("remoteAccess.authorizedAt") }}</th>
              <th scope="col">{{ t("remoteAccess.lastUsedColumn") }}</th>
              <th scope="col" class="remote-devices-actions">{{ t("remoteAccess.actions") }}</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="grant in bridge.snapshot.value.grants" :key="grant.grantId">
              <td :title="grant.fingerprint">
                <span class="remote-device-label">{{ grant.deviceLabel }}</span>
                <span v-if="grant.status !== 'active'" class="remote-device-revoked">
                  {{ t(`remoteAccess.grantStatus.${grant.status}`) }}
                </span>
              </td>
              <td>
                <span class="source-badge">{{ t(`remoteAccess.source.${grant.accessMode}`) }}</span>
              </td>
              <td>{{ formatTimestamp(grant.createdAt) }}</td>
              <td>{{ formatTimestamp(grant.lastSeenAt ?? grant.firstUsedAt) }}</td>
              <td class="remote-devices-actions">
                <button
                  v-if="grant.status === 'active'"
                  type="button"
                  class="remote-text-link remote-text-link-danger"
                  :disabled="busy"
                  @click="run(() => bridge.revoke(grant.grantId))"
                >
                  {{ t("remoteAccess.revoke") }}
                </button>
                <span v-else class="remote-device-revoked">—</span>
              </td>
            </tr>
          </tbody>
        </table>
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
  import AppCheckbox from "@/components/AppCheckbox.vue";
  import AppInput from "@/components/AppInput.vue";
  import AppSelect from "@/components/AppSelect.vue";
  import AppTooltip from "@/components/AppTooltip.vue";
  import SettingsCard from "@/domains/settings/SettingsCard.vue";
  import { useRemoteAccessBridge } from "@/services/remoteAccessBridge";
  import { formatDateTime } from "@/utils/time";
  import { copyText } from "@/utils/clipboard";

  defineProps<{ sectionId: string }>();
  const { t } = useI18n();
  const bridge = useRemoteAccessBridge();
  const gateUrl = ref("");
  const errors = reactive<Partial<Record<"gateUrl" | "port", string>>>({});
  const busy = ref(false);
  const copied = ref("");
  const actionError = ref("");
  const now = ref(Date.now());
  const lan = computed(() => bridge.snapshot.value?.lan);
  const lanPort = ref("");
  watch(
    () => lan.value?.port,
    (port) => {
      if (port !== undefined) {
        lanPort.value = String(port);
      }
    },
    { immediate: true },
  );
  const hostOptions = computed(() => [
    { value: "auto", label: t("remoteAccess.autoHost") },
    ...(lan.value?.addresses ?? []).map(({ host, label }) => ({
      value: host,
      label: label && label !== host ? `${host} · ${label}` : host,
    })),
  ]);
  function sectionLink(mode: "lan" | "gate", url: string | null | undefined) {
    const length = new TextEncoder().encode(url ?? "").length;
    return {
      mode,
      url,
      qrPath: encodePairingQr(url ?? ""),
      qrSize: length <= 106 ? 37 : length <= 271 ? 57 : length <= 858 ? 97 : 177,
    };
  }
  const lanUrl = computed(() => lan.value?.pairingUrl);
  const gateUrlForPairing = computed(() => bridge.snapshot.value?.config.pairingUrl);
  const connectionSections = computed(() => [
    ...(lanUrl.value !== undefined ? [sectionLink("lan", lanUrl.value)] : []),
    sectionLink("gate", gateUrlForPairing.value),
  ]);
  let timer: ReturnType<typeof setInterval> | undefined;
  let copiedTimer: ReturnType<typeof setTimeout> | undefined;
  let saveTimer: ReturnType<typeof setTimeout> | undefined;
  let savePending = false;
  let initialized = false;
  watch(
    bridge.snapshot,
    (state) => {
      if (!initialized && state) {
        gateUrl.value = state.config.gateUrl;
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
    if (savePending) {
      flushSave();
    }
    clearTimeout(saveTimer);
    if (timer) {
      clearInterval(timer);
    }
    if (copiedTimer) {
      clearTimeout(copiedTimer);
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
      if (savePending) {
        flushSave();
      }
    }
  }
  function scheduleSave() {
    delete errors.gateUrl;
    savePending = true;
    clearTimeout(saveTimer);
    saveTimer = setTimeout(flushSave, 700);
  }
  function flushSave() {
    clearTimeout(saveTimer);
    save();
  }
  function save() {
    if (busy.value) {
      return;
    }
    savePending = false;
    delete errors.gateUrl;
    const trimmed = gateUrl.value.trim();
    const normalized = trimmed.replace(/\/+$/, "");
    if (normalized === (bridge.snapshot.value?.config.gateUrl ?? "")) {
      if (gateUrl.value !== normalized) {
        gateUrl.value = normalized;
      }
      return;
    }
    if (!normalized) {
      void run(async () => {
        await bridge.saveConfig({ gateUrl: "", enabled: false });
        if (gateUrl.value.trim() === trimmed) {
          gateUrl.value = bridge.snapshot.value?.config.gateUrl ?? "";
        }
      });
      return;
    }
    try {
      const url = new URL(normalized);
      if (
        !["http:", "https:"].includes(url.protocol) ||
        !url.hostname ||
        url.username ||
        url.password ||
        url.search ||
        url.hash
      ) {
        throw new Error();
      }
    } catch {
      errors.gateUrl = t("remoteAccess.invalidUrl");
      return;
    }
    void run(async () => {
      await bridge.saveConfig({ gateUrl: normalized, enabled: true });
      if (gateUrl.value.trim() === trimmed) {
        gateUrl.value = bridge.snapshot.value?.config.gateUrl ?? normalized;
      }
    });
  }
  function savePort() {
    const port = Number(lanPort.value);
    if (!/^\d+$/.test(lanPort.value) || port < 1024 || port > 65535) {
      errors.port = t("remoteAccess.invalidPort");
      return;
    }
    void run(async () => {
      await bridge.saveLanConfig({ port });
      lanPort.value = String(lan.value?.port ?? port);
    });
  }
  function chooseHost(host: string) {
    void run(() => bridge.saveLanConfig({ host: host === "auto" ? "" : host }));
  }
  function copyLink(url: string) {
    void run(async () => {
      try {
        await copyText(url);
      } catch {
        throw new Error(t("remoteAccess.copyFailed"));
      }
      copied.value = url;
      if (copiedTimer) {
        clearTimeout(copiedTimer);
      }
      copiedTimer = setTimeout(() => {
        copied.value = "";
      }, 1500);
    });
  }
  function formatTimestamp(value: string | null): string {
    if (!value) {
      return "—";
    }
    const parsed = Date.parse(value);
    return Number.isNaN(parsed) ? value : formatDateTime(value);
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
  .remote-access {
    display: grid;
    gap: 16px;
    max-width: 42rem;
  }
  .remote-form,
  .remote-section {
    display: grid;
    gap: 8px;
  }
  .port-row {
    display: flex;
    gap: 8px;
    align-items: center;
  }
  .source-badge {
    display: inline-block;
    border: 1px solid hsl(var(--border));
    border-radius: 4px;
    padding: 0 5px;
    font-size: var(--font-size-caption);
  }
  .remote-section p.field-error {
    color: hsl(var(--destructive));
  }
  .remote-form label,
  .remote-section h3 {
    margin: 0;
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 500;
  }
  .remote-section p {
    margin: 0;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  .instance-id-meta {
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-variant-numeric: tabular-nums;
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
    gap: 6px;
    padding: 12px;
    border: 1px solid hsl(var(--border));
    border-radius: 6px;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    overflow-wrap: anywhere;
  }
  .actions {
    display: flex;
    gap: 8px;
    padding-top: 2px;
  }
  .confirm-code {
    font-size: var(--font-size-title);
    line-height: var(--line-height-title);
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    letter-spacing: 0.14em;
  }
  .pairing-link-row {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 6px 12px;
  }
  .pairing-link {
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    overflow-wrap: anywhere;
  }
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
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 500;
    text-decoration: none;
    cursor: pointer;
  }
  .remote-text-link:hover:not(:disabled) {
    background: hsl(var(--primary) / 0.1);
  }
  .remote-text-link:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: 1px;
  }
  .remote-text-link:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }
  .remote-text-link-danger {
    color: hsl(var(--destructive));
  }
  .remote-text-link-danger:hover:not(:disabled) {
    background: hsl(var(--destructive) / 0.1);
  }
  .remote-devices-table {
    width: 100%;
    border-collapse: collapse;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  .remote-devices-table th,
  .remote-devices-table td {
    padding: 8px 8px;
    text-align: left;
    font-variant-numeric: tabular-nums;
    vertical-align: middle;
  }
  .remote-devices-table th:first-child,
  .remote-devices-table td:first-child {
    padding-inline-start: 0;
  }
  .remote-devices-table th:last-child,
  .remote-devices-table td:last-child {
    padding-inline-end: 0;
  }
  .remote-devices-table th {
    color: hsl(var(--muted-foreground));
    font-weight: 500;
  }
  .remote-devices-table tbody tr {
    border-top: 1px solid hsl(var(--border));
  }
  .remote-devices-table tbody tr:hover {
    background: hsl(var(--muted) / 0.45);
  }
  .remote-devices-actions {
    width: 64px;
    text-align: right !important;
    white-space: nowrap;
  }
  .remote-device-label {
    font-weight: 500;
  }
  .remote-device-revoked {
    margin-left: 6px;
    color: hsl(var(--muted-foreground));
  }
</style>
