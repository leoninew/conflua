import { afterEach, describe, expect, it, vi } from "vitest";

import { useClientDeviceLabelForm } from "@/domains/remote/clientDeviceLabelForm";
import {
  CLIENT_DEVICE_LABEL_STORAGE_KEY,
  defaultDeviceLabel,
  readClientDeviceLabel,
} from "@/services/pairingApi";

function memoryStorage() {
  const entries = new Map<string, string>();
  return {
    entries,
    storage: {
      getItem: (key: string) => entries.get(key) ?? null,
      setItem: (key: string, value: string) => {
        entries.set(key, value);
      },
      removeItem: (key: string) => {
        entries.delete(key);
      },
    },
  };
}

describe("useClientDeviceLabelForm", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("saves custom device name, validates control characters, and restores system default when cleared", () => {
    const { entries, storage } = memoryStorage();
    vi.stubGlobal("window", {
      localStorage: storage,
      navigator: { language: "zh-CN", languages: ["zh-CN"] },
      __confluaAndroidShell: {
        getShellInfo: () =>
          JSON.stringify({
            apiVersion: 3,
            platform: "android",
            appVersion: "1.6.2",
            deviceLabel: "Conflua Android (Pixel 9)",
          }),
      },
    });

    const form = useClientDeviceLabelForm();
    expect(form.dirty.value).toBe(false);
    expect(form.save()).toEqual({ ok: false, kind: "unchanged" });

    // Rejects control characters without writing storage
    form.draft.value = "Bad\nName";
    expect(form.save()).toEqual({ ok: false, kind: "control_characters" });
    expect(form.errorKey.value).toBe("clientSettings.deviceLabelControlCharacters");
    expect(entries.has(CLIENT_DEVICE_LABEL_STORAGE_KEY)).toBe(false);

    // Saves valid custom name and reflects in defaultDeviceLabel()
    form.draft.value = "  我的工作手机  ";
    expect(form.dirty.value).toBe(true);
    expect(form.save()).toEqual({ ok: true, kind: "saved", value: "我的工作手机" });
    expect(form.errorKey.value).toBeNull();
    expect(form.dirty.value).toBe(false);
    expect(readClientDeviceLabel()).toBe("我的工作手机");
    expect(defaultDeviceLabel()).toBe("我的工作手机");

    // Saving blank clears storage and restores system default device name
    form.draft.value = "   ";
    expect(form.dirty.value).toBe(true);
    expect(form.save()).toEqual({ ok: true, kind: "reset", value: null });
    expect(readClientDeviceLabel()).toBeNull();
    expect(defaultDeviceLabel()).toBe("Conflua Android (Pixel 9)");
  });
});
