import { afterEach, describe, expect, it, vi } from "vitest";
import { effectScope, ref } from "vue";

import {
  handleMobileBack,
  installMobileBackBridge,
  registerBackHandler,
  useBackHandler,
} from "@/services/mobileBack";

describe("mobileBack", () => {
  const cleanups: Array<() => void> = [];

  function track(unregister: () => void): () => void {
    cleanups.push(unregister);
    return unregister;
  }

  afterEach(() => {
    while (cleanups.length > 0) {
      cleanups.pop()?.();
    }
    vi.unstubAllGlobals();
  });

  it("returns false when no handlers are registered", () => {
    const mockWindow: Partial<Window> = {};
    vi.stubGlobal("window", mockWindow);
    installMobileBackBridge();

    expect(typeof mockWindow.__confluaHandleBack).toBe("function");
    expect(mockWindow.__confluaHandleBack?.()).toBe(false);
    expect(handleMobileBack()).toBe(false);
  });

  it("invokes handlers in LIFO order and stops at the first consumer", () => {
    const mockWindow: Partial<Window> = {};
    vi.stubGlobal("window", mockWindow);
    const calls: string[] = [];

    track(
      registerBackHandler(() => {
        calls.push("first");
        return true;
      }),
    );
    track(
      registerBackHandler(() => {
        calls.push("second");
        return true;
      }),
    );

    expect(mockWindow.__confluaHandleBack?.()).toBe(true);
    expect(calls).toEqual(["second"]);
  });

  it("falls through to earlier handlers when a newer handler returns false", () => {
    const mockWindow: Partial<Window> = {};
    vi.stubGlobal("window", mockWindow);
    const calls: string[] = [];

    track(
      registerBackHandler(() => {
        calls.push("lower");
        return true;
      }),
    );
    track(
      registerBackHandler(() => {
        calls.push("upper");
        return false;
      }),
    );

    expect(mockWindow.__confluaHandleBack?.()).toBe(true);
    expect(calls).toEqual(["upper", "lower"]);
  });

  it("isolates exceptions thrown by a handler and continues down the stack", () => {
    const mockWindow: Partial<Window> = {};
    vi.stubGlobal("window", mockWindow);
    const fallback = vi.fn(() => true);

    track(registerBackHandler(fallback));
    track(
      registerBackHandler(() => {
        throw new Error("handler boom");
      }),
    );

    expect(mockWindow.__confluaHandleBack?.()).toBe(true);
    expect(fallback).toHaveBeenCalledTimes(1);
  });

  it("removes only the unregistered handler and keeps unregister idempotent", () => {
    const mockWindow: Partial<Window> = {};
    vi.stubGlobal("window", mockWindow);
    const calls: string[] = [];

    const shared = () => {
      calls.push("shared");
      return true;
    };
    const unregisterFirst = track(registerBackHandler(shared));
    const unregisterSecond = track(registerBackHandler(shared));

    unregisterSecond();
    unregisterSecond();

    expect(mockWindow.__confluaHandleBack?.()).toBe(true);
    expect(calls).toEqual(["shared"]);

    unregisterFirst();
    expect(mockWindow.__confluaHandleBack?.()).toBe(false);
  });

  it("supports reactive overlay closing in LIFO order and cleans up on scope dispose", () => {
    const mockWindow: Partial<Window> = {};
    vi.stubGlobal("window", mockWindow);

    const searchOpen = ref(false);
    const detailsOpen = ref(false);
    const terminalOpen = ref(false);
    const navOpen = ref(false);

    const scope = effectScope();
    scope.run(() => {
      useBackHandler(
        () => searchOpen.value,
        () => {
          searchOpen.value = false;
        },
      );
      useBackHandler(
        () => detailsOpen.value,
        () => {
          detailsOpen.value = false;
        },
      );
      useBackHandler(
        () => navOpen.value,
        () => {
          navOpen.value = false;
        },
      );
      useBackHandler(
        () => terminalOpen.value,
        () => {
          terminalOpen.value = false;
        },
      );
    });

    searchOpen.value = true;
    detailsOpen.value = true;
    terminalOpen.value = true;

    expect(mockWindow.__confluaHandleBack?.()).toBe(true);
    expect(terminalOpen.value).toBe(false);
    expect(detailsOpen.value).toBe(true);
    expect(searchOpen.value).toBe(true);

    expect(mockWindow.__confluaHandleBack?.()).toBe(true);
    expect(detailsOpen.value).toBe(false);
    expect(searchOpen.value).toBe(true);

    expect(mockWindow.__confluaHandleBack?.()).toBe(true);
    expect(searchOpen.value).toBe(false);

    expect(mockWindow.__confluaHandleBack?.()).toBe(false);

    navOpen.value = true;
    scope.stop();
    expect(mockWindow.__confluaHandleBack?.()).toBe(false);
    expect(navOpen.value).toBe(true);
  });

  it("consumes back on a busy dialog without closing and closes stacked dialog before drawer", () => {
    const mockWindow: Partial<Window> = {};
    vi.stubGlobal("window", mockWindow);

    const drawerOpen = ref(false);
    const dialogOpen = ref(false);
    const dialogBusy = ref(false);

    const scope = effectScope();
    scope.run(() => {
      useBackHandler(
        () => drawerOpen.value,
        () => {
          drawerOpen.value = false;
        },
      );
      useBackHandler(
        () => dialogOpen.value,
        () => {
          if (!dialogBusy.value) {
            dialogOpen.value = false;
          }
        },
      );
    });

    drawerOpen.value = true;
    dialogOpen.value = true;
    dialogBusy.value = true;

    // Busy dialog consumes back without closing or falling through to the drawer
    expect(mockWindow.__confluaHandleBack?.()).toBe(true);
    expect(dialogOpen.value).toBe(true);
    expect(drawerOpen.value).toBe(true);

    // Once idle, dialog closes first, leaving the drawer open for the next back press
    dialogBusy.value = false;
    expect(mockWindow.__confluaHandleBack?.()).toBe(true);
    expect(dialogOpen.value).toBe(false);
    expect(drawerOpen.value).toBe(true);

    expect(mockWindow.__confluaHandleBack?.()).toBe(true);
    expect(drawerOpen.value).toBe(false);
    expect(mockWindow.__confluaHandleBack?.()).toBe(false);

    scope.stop();
  });
});
