import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const checkLanAccessMock = vi.fn();
const probeGateAccessMock = vi.fn();

vi.mock("@/services/pairingApi", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  return {
    ...actual,
    checkLanAccess: (...args: unknown[]) => checkLanAccessMock(...args),
    probeGateAccess: (...args: unknown[]) => probeGateAccessMock(...args),
  };
});

import { ensureRemoteModeDetected } from "@/domains/remote/remoteNavigation";
import { resetRemoteContextForTest, useRemoteContext } from "@/services/remoteContext";

function memoryStorage(): Storage {
  const values = new Map<string, string>();
  return {
    get length() {
      return values.size;
    },
    key: (index) => [...values.keys()][index] ?? null,
    getItem: (key) => values.get(key) ?? null,
    setItem: (key, value) => void values.set(key, value),
    removeItem: (key) => void values.delete(key),
    clear: () => values.clear(),
  };
}

describe("remoteNavigation detectAccessMode race", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    resetRemoteContextForTest();
    checkLanAccessMock.mockReset();
    probeGateAccessMock.mockReset();
    vi.stubGlobal("window", {
      localStorage: memoryStorage(),
      sessionStorage: memoryStorage(),
      location: { pathname: "/", search: "", origin: "https://gate.example.com" },
    });
  });

  afterEach(() => {
    vi.useRealTimers();
    resetRemoteContextForTest();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  it("short-circuits to Gate after LAN grace when /lan/access hangs and aborts the slow LAN probe", async () => {
    let lanSignal: AbortSignal | undefined;
    checkLanAccessMock.mockImplementation((signal?: AbortSignal) => {
      lanSignal = signal;
      return new Promise(() => undefined);
    });
    probeGateAccessMock.mockResolvedValue({
      available: true,
      access: { state: "authorized", serverDeviceId: "dev-gate-01" },
    });

    const detectionPromise = ensureRemoteModeDetected({ path: "/", query: {} });
    await vi.advanceTimersByTimeAsync(450);

    expect(await detectionPromise).toBe(true);
    expect(lanSignal?.aborted).toBe(true);
    const remote = useRemoteContext();
    expect(remote.accessMode.value).toBe("gate");
    expect(remote.serverDeviceId.value).toBe("dev-gate-01");
    expect(remote.authState.value).toBe("authorized");
  });

  it("adopts fast LAN response immediately and aborts the Gate probe", async () => {
    let gateSignal: AbortSignal | undefined;
    checkLanAccessMock.mockResolvedValue({
      mode: "lan",
      state: "authorized",
      serverDeviceId: "dev-lan-01",
      label: "Office LAN",
    });
    probeGateAccessMock.mockImplementation((_deviceId: string, signal?: AbortSignal) => {
      gateSignal = signal;
      return new Promise(() => undefined);
    });

    const detected = await ensureRemoteModeDetected({ path: "/", query: {} });
    expect(detected).toBe(true);
    expect(gateSignal?.aborted).toBe(true);
    const remote = useRemoteContext();
    expect(remote.accessMode.value).toBe("lan");
    expect(remote.serverDeviceId.value).toBe("dev-lan-01");
  });

  it("skips both /gate/access and /lan/access probes when server injects local access-mode meta", async () => {
    vi.stubGlobal("document", {
      querySelector: (selector: string) =>
        selector === 'meta[name="conflua-access-mode"]' ? { getAttribute: () => "local" } : null,
    });

    const detected = await ensureRemoteModeDetected({ path: "/", query: {} });
    expect(detected).toBe(false);
    expect(checkLanAccessMock).not.toHaveBeenCalled();
    expect(probeGateAccessMock).not.toHaveBeenCalled();
    const remote = useRemoteContext();
    expect(remote.accessMode.value).toBe("local");
    expect(remote.gateAvailable.value).toBe(false);
  });

  it("probes only /lan/access when server injects lan access-mode meta", async () => {
    vi.stubGlobal("document", {
      querySelector: (selector: string) =>
        selector === 'meta[name="conflua-access-mode"]' ? { getAttribute: () => "lan" } : null,
    });
    checkLanAccessMock.mockResolvedValue({
      mode: "lan",
      state: "authorized",
      serverDeviceId: "dev-lan-hint",
      label: "Lab LAN",
    });

    const detected = await ensureRemoteModeDetected({ path: "/", query: {} });
    expect(detected).toBe(true);
    expect(checkLanAccessMock).toHaveBeenCalledOnce();
    expect(probeGateAccessMock).not.toHaveBeenCalled();
    const remote = useRemoteContext();
    expect(remote.accessMode.value).toBe("lan");
    expect(remote.serverDeviceId.value).toBe("dev-lan-hint");
  });

  it("probes only /gate/access immediately without LAN grace when server injects gate access-mode meta", async () => {
    vi.stubGlobal("document", {
      querySelector: (selector: string) =>
        selector === 'meta[name="conflua-access-mode"]' ? { getAttribute: () => "gate" } : null,
    });
    probeGateAccessMock.mockResolvedValue({
      available: true,
      access: { state: "authorized", serverDeviceId: "dev-gate-hint" },
    });

    const detected = await ensureRemoteModeDetected({ path: "/", query: {} });
    expect(detected).toBe(true);
    expect(probeGateAccessMock).toHaveBeenCalledOnce();
    expect(checkLanAccessMock).not.toHaveBeenCalled();
    const remote = useRemoteContext();
    expect(remote.accessMode.value).toBe("gate");
    expect(remote.serverDeviceId.value).toBe("dev-gate-hint");
  });
});
