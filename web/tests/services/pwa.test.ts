import { afterEach, describe, expect, it, vi } from "vitest";

import { registerServiceWorker } from "@/services/pwa";

describe("registerServiceWorker", () => {
  afterEach(() => vi.unstubAllGlobals());

  it("registers the root worker in a secure browser", async () => {
    const register = vi.fn().mockResolvedValue(undefined);
    vi.stubGlobal("window", { isSecureContext: true });
    vi.stubGlobal("navigator", { serviceWorker: { register } });

    await registerServiceWorker();

    expect(register.mock.calls).toEqual([["/sw.js", { scope: "/" }]]);
  });

  it.each([
    ["a desktop WebView", { isSecureContext: true, pywebview: {} }],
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
