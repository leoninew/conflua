import { afterEach, describe, expect, it, vi } from "vitest";

import { isCapacitorNative, registerServiceWorker } from "@/services/pwa";

describe("isCapacitorNative", () => {
  afterEach(() => vi.unstubAllGlobals());

  it("returns true when Capacitor reports a native platform", () => {
    vi.stubGlobal("window", {
      Capacitor: { isNativePlatform: () => true },
    });

    expect(isCapacitorNative()).toBe(true);
  });

  it("returns false in plain browsers, Capacitor web mode, or when detection throws", () => {
    vi.stubGlobal("window", {});
    expect(isCapacitorNative()).toBe(false);

    vi.stubGlobal("window", {
      Capacitor: { isNativePlatform: () => false },
    });
    expect(isCapacitorNative()).toBe(false);

    vi.stubGlobal("window", {
      Capacitor: {
        isNativePlatform: () => {
          throw new Error("bridge unavailable");
        },
      },
    });
    expect(isCapacitorNative()).toBe(false);
  });
});

describe("registerServiceWorker", () => {
  afterEach(() => vi.unstubAllGlobals());

  it("registers the root worker in a secure browser", async () => {
    const register = vi.fn().mockResolvedValue(undefined);
    vi.stubGlobal("window", { isSecureContext: true });
    vi.stubGlobal("navigator", { serviceWorker: { register } });

    await registerServiceWorker();

    expect(register.mock.calls).toEqual([["/sw.js", { scope: "/" }]]);
  });

  it("still registers when Capacitor is present in non-native web mode", async () => {
    const register = vi.fn().mockResolvedValue(undefined);
    vi.stubGlobal("window", {
      isSecureContext: true,
      Capacitor: { isNativePlatform: () => false },
    });
    vi.stubGlobal("navigator", { serviceWorker: { register } });

    await registerServiceWorker();

    expect(register.mock.calls).toEqual([["/sw.js", { scope: "/" }]]);
  });

  it.each([
    [
      "a desktop WebView",
      { isSecureContext: true, __confluaDesktopShell: { kind: "tauri", apiVersion: 1 } },
    ],
    [
      "a Capacitor native shell",
      { isSecureContext: true, Capacitor: { isNativePlatform: () => true } },
    ],
    ["an insecure origin", { isSecureContext: false }],
  ])("skips registration in %s", async (_label, browserWindow) => {
    const register = vi.fn();
    vi.stubGlobal("window", browserWindow);
    vi.stubGlobal("navigator", { serviceWorker: { register } });

    await registerServiceWorker();

    expect(register).not.toHaveBeenCalled();
  });

  it("allows startup when the service worker API is unavailable", async () => {
    vi.stubGlobal("window", { isSecureContext: true });
    vi.stubGlobal("navigator", {});

    await expect(registerServiceWorker()).resolves.toBeUndefined();
  });

  it("allows startup when registration rejects", async () => {
    const register = vi.fn().mockRejectedValue(new Error("Worker script unavailable"));
    vi.stubGlobal("window", { isSecureContext: true });
    vi.stubGlobal("navigator", { serviceWorker: { register } });

    await expect(registerServiceWorker()).resolves.toBeUndefined();
  });
});
