import { computed, ref } from "vue";

import {
  getDefaultSystemDeviceLabel,
  hasClientDeviceLabelControlCharacters,
  readClientDeviceLabel,
  writeClientDeviceLabel,
} from "@/services/pairingApi";

export type ClientDeviceLabelSaveResult =
  | { ok: true; kind: "saved" | "reset"; value: string | null }
  | { ok: false; kind: "unchanged" | "control_characters" };

export function useClientDeviceLabelForm() {
  const systemDeviceLabel = ref(getDefaultSystemDeviceLabel());
  const savedDeviceLabel = ref(readClientDeviceLabel() ?? "");
  const draft = ref(savedDeviceLabel.value);
  const errorKey = ref<"clientSettings.deviceLabelControlCharacters" | null>(null);

  const dirty = computed(() => draft.value.trim() !== savedDeviceLabel.value);

  function clearError(): void {
    errorKey.value = null;
  }

  function syncFromStorage(): void {
    systemDeviceLabel.value = getDefaultSystemDeviceLabel();
    const stored = readClientDeviceLabel() ?? "";
    if (!dirty.value) {
      savedDeviceLabel.value = stored;
      draft.value = stored;
    } else {
      savedDeviceLabel.value = stored;
    }
  }

  function save(): ClientDeviceLabelSaveResult {
    errorKey.value = null;
    if (hasClientDeviceLabelControlCharacters(draft.value)) {
      errorKey.value = "clientSettings.deviceLabelControlCharacters";
      return { ok: false, kind: "control_characters" };
    }
    if (!dirty.value) {
      return { ok: false, kind: "unchanged" };
    }
    const saved = writeClientDeviceLabel(draft.value);
    savedDeviceLabel.value = saved ?? "";
    draft.value = saved ?? "";
    return {
      ok: true,
      kind: saved ? "saved" : "reset",
      value: saved,
    };
  }

  return {
    systemDeviceLabel,
    savedDeviceLabel,
    draft,
    errorKey,
    dirty,
    clearError,
    syncFromStorage,
    save,
  };
}
