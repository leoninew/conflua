import { afterEach, describe, expect, it, vi } from "vitest";

import { canOpenAndroidServerSwitcher, openAndroidServerSwitcher } from "@/services/capacitorShell";

describe("Android server switcher bridge", () => {
  afterEach(() => vi.unstubAllGlobals());

  it.each([
    ["without window", undefined],
    ["in a browser", {}],
    ["with a non-callable hook", { __confluaAndroidShell: { openServerSwitcher: true } }],
    ["in Capacitor without the hook", { Capacitor: { isNativePlatform: () => true } }],
  ])("is unavailable %s", (_label, browserWindow) => {
    vi.stubGlobal("window", browserWindow);
    expect(canOpenAndroidServerSwitcher()).toBe(false);
    expect(openAndroidServerSwitcher()).toBe(false);
  });

  it("invokes the zero-argument hook with the native shell as its receiver", () => {
    const shell = { openServerSwitcher: vi.fn() };
    vi.stubGlobal("window", { __confluaAndroidShell: shell });
    expect(canOpenAndroidServerSwitcher()).toBe(true);
    expect(openAndroidServerSwitcher()).toBe(true);
    expect(shell.openServerSwitcher.mock.calls).toEqual([[]]);
    expect(shell.openServerSwitcher.mock.contexts).toEqual([shell]);
  });

  it("ignores an Android hook in a desktop WebView", () => {
    const open = vi.fn();
    vi.stubGlobal("window", { pywebview: {}, __confluaAndroidShell: { openServerSwitcher: open } });
    expect(canOpenAndroidServerSwitcher()).toBe(false);
    expect(openAndroidServerSwitcher()).toBe(false);
    expect(open).not.toHaveBeenCalled();
  });

  it("returns false when the native hook throws", () => {
    vi.stubGlobal("window", {
      __confluaAndroidShell: {
        openServerSwitcher() {
          throw new Error("Activity unavailable");
        },
      },
    });
    expect(canOpenAndroidServerSwitcher()).toBe(true);
    expect(openAndroidServerSwitcher()).toBe(false);
  });
});
