import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { effectScope, ref } from "vue";

const addAndroidDeviceAddressMock = vi.fn();
const getAndroidShellInfoMock = vi.fn();
const onResultHandlers: Array<
  (current: { meta: "add" | "connect" }, detail: Record<string, unknown>, errorKey?: string) => void
> = [];
const startActionMock = vi.fn();

vi.mock("vue-i18n", () => ({
  useI18n: () => ({ t: (key: string) => key }),
}));

vi.mock("@/services/capacitorShell", async () => {
  const actual = await vi.importActual<Record<string, unknown>>("@/services/capacitorShell");
  return {
    ...actual,
    addAndroidDeviceAddress: (...args: unknown[]) => addAndroidDeviceAddressMock(...args),
    getAndroidShellInfo: (...args: unknown[]) => getAndroidShellInfoMock(...args),
  };
});

vi.mock("@/domains/settings/useAndroidDeviceAction", async () => {
  const actual = await vi.importActual<Record<string, unknown>>(
    "@/domains/settings/useAndroidDeviceAction",
  );
  return {
    ...actual,
    useAndroidDeviceAction: (options: {
      onResult: (
        current: { meta: "add" | "connect" },
        detail: Record<string, unknown>,
        errorKey?: string,
      ) => void;
    }) => {
      onResultHandlers.push(options.onResult);
      return {
        pending: ref(null),
        start: startActionMock,
      };
    },
  };
});

import { useAndroidShellDevices } from "@/domains/settings/useAndroidShellDevices";
import { resetRemoteContextForTest } from "@/services/remoteContext";
import { useToastsStore } from "@/stores/toasts";

describe("useAndroidShellDevices", () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    resetRemoteContextForTest();
    addAndroidDeviceAddressMock.mockReset();
    getAndroidShellInfoMock.mockReset();
    getAndroidShellInfoMock.mockReturnValue(null);
    startActionMock.mockReset();
    onResultHandlers.length = 0;
  });

  afterEach(() => {
    resetRemoteContextForTest();
  });

  it("passes connectNow=standalone.value on submitAdd and keeps dialog open on failure", () => {
    const standalone = ref(false);
    const onAddDialogClose = vi.fn();
    const enterSameOriginEndpoint = vi.fn().mockResolvedValue(undefined);

    const scope = effectScope();
    try {
      const devices = scope.run(() =>
        useAndroidShellDevices({
          standalone,
          enterSameOriginEndpoint,
          onAddDialogClose,
        }),
      )!;

      addAndroidDeviceAddressMock.mockReturnValueOnce({
        ok: false,
        error: "device_offline",
        message: "Target unreachable",
        shellInfo: null,
      });
      devices.submitAdd("https://gate.example/remote/pair?device=off-01", "Offline Host");

      expect(addAndroidDeviceAddressMock).toHaveBeenCalledWith(
        "https://gate.example/remote/pair?device=off-01",
        "Offline Host",
        false,
      );
      expect(devices.addError.value).toBe("Target unreachable");
      expect(onAddDialogClose).not.toHaveBeenCalled();

      standalone.value = true;
      addAndroidDeviceAddressMock.mockReturnValueOnce({
        ok: true,
        pending: true,
        requestId: "req-android-1",
        shellInfo: null,
      });
      devices.submitAdd("http://192.168.1.9:9082", "LAN Box");

      expect(addAndroidDeviceAddressMock).toHaveBeenLastCalledWith(
        "http://192.168.1.9:9082",
        "LAN Box",
        true,
      );
      expect(devices.addBusy.value).toBe(true);

      // Async failure from native shell keeps dialog open and sets addError
      onResultHandlers[0](
        { meta: "add" },
        { ok: false, error: "device_offline", message: "Still offline", shellInfo: null },
        "peers.deviceOffline",
      );
      expect(devices.addBusy.value).toBe(false);
      expect(devices.addError.value).toBe("Still offline");
      expect(onAddDialogClose).not.toHaveBeenCalled();

      // Async success closes dialog and shows peers.saved
      const toasts = useToastsStore();
      onResultHandlers[0](
        { meta: "add" },
        { ok: true, sameOrigin: false, shellInfo: null },
        undefined,
      );
      expect(onAddDialogClose).toHaveBeenCalledOnce();
      expect(toasts.items.at(-1)).toMatchObject({
        tone: "success",
        message: { key: "peers.saved" },
      });
    } finally {
      scope.stop();
    }
  });
});
