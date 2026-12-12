import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ref } from "vue";

const pushMock = vi.fn();
const checkGateAccessMock = vi.fn();

vi.mock("vue-router", async () => {
  const actual = await vi.importActual<Record<string, unknown>>("vue-router");
  return {
    ...actual,
    useRouter: () => ({ push: pushMock }),
  };
});

vi.mock("vue-i18n", () => ({
  useI18n: () => ({ t: (key: string) => key }),
}));

vi.mock("@/services/pairingApi", async () => {
  const actual = await vi.importActual<Record<string, unknown>>("@/services/pairingApi");
  return {
    ...actual,
    checkGateAccess: (...args: unknown[]) => checkGateAccessMock(...args),
  };
});

import { useWebClientDevices } from "@/domains/settings/useWebClientDevices";
import { ApiClientError } from "@/services/api";
import {
  enableRemoteMode,
  markAuthorized,
  resetRemoteContextForTest,
  useRemoteContext,
} from "@/services/remoteContext";
import { useToastsStore } from "@/stores/toasts";

describe("useWebClientDevices", () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    resetRemoteContextForTest();
    pushMock.mockReset();
    checkGateAccessMock.mockReset();
  });

  afterEach(() => {
    resetRemoteContextForTest();
  });

  it("stays on connections with a toast and preserves active session when target Gate device is offline", async () => {
    enableRemoteMode("healthy-01");
    markAuthorized("healthy-01");
    const remote = useRemoteContext();
    const toasts = useToastsStore();

    checkGateAccessMock.mockResolvedValue({ state: "offline", serverDeviceId: "offline-02" });

    const client = useWebClientDevices({ standalone: ref(true) });
    await client.switchGateInstance("offline-02", "Office Mac");

    expect(pushMock).not.toHaveBeenCalled();
    expect(remote.serverDeviceId.value).toBe("healthy-01");
    expect(remote.authState.value).toBe("authorized");
    expect(toasts.items).toHaveLength(1);
    expect(toasts.items[0].tone).toBe("error");
    expect(toasts.items[0].message).toEqual({
      key: "remote.unreachableToast",
      params: { device: "Office Mac" },
    });
  });

  it("stays on connections and reports not-found without mutating active session", async () => {
    enableRemoteMode("healthy-01");
    markAuthorized("healthy-01");
    const remote = useRemoteContext();
    const toasts = useToastsStore();

    checkGateAccessMock.mockRejectedValue(
      new ApiClientError("Not found", "http_error", {
        code: "device_not_found",
        status: 404,
      }),
    );

    const client = useWebClientDevices({ standalone: ref(true) });
    await client.switchGateInstance("ghost-99", "Ghost");

    expect(pushMock).not.toHaveBeenCalled();
    expect(remote.serverDeviceId.value).toBe("healthy-01");
    expect(remote.authState.value).toBe("authorized");
    expect(toasts.items[0].message).toEqual({
      key: "remote.unreachableToast",
      params: { device: "Ghost" },
    });
  });

  it("switches to pairing only when target is reachable and unpaired, or directly to room when authorized", async () => {
    enableRemoteMode("healthy-01");
    markAuthorized("healthy-01");
    const remote = useRemoteContext();
    const client = useWebClientDevices({ standalone: ref(true) });

    checkGateAccessMock.mockResolvedValueOnce({ state: "unpaired", serverDeviceId: "new-03" });
    await client.switchGateInstance("new-03", "Lab PC");
    expect(remote.serverDeviceId.value).toBe("new-03");
    expect(remote.authState.value).toBe("unpaired");
    expect(pushMock).toHaveBeenCalledWith({
      name: "remote-pair",
      query: { device: "new-03" },
    });

    pushMock.mockReset();
    checkGateAccessMock.mockResolvedValueOnce({ state: "authorized", serverDeviceId: "ready-04" });
    await client.switchGateInstance("ready-04", "Studio");
    expect(remote.serverDeviceId.value).toBe("ready-04");
    expect(remote.authState.value).toBe("authorized");
    expect(pushMock).toHaveBeenCalledWith({
      name: "room",
      query: { device: "ready-04" },
    });
  });
});
